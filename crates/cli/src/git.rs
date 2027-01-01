// SPDX-License-Identifier: Apache-2.0
//! Git fingerprint via read-only plumbing (`rev-parse`, `status --porcelain`).
//! Never executes repository code; `GIT_TERMINAL_PROMPT=0` blocks auth prompts
//! and `--no-optional-locks` keeps status read-only.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::changes::{Failure, TempDir};
use crate::json::escape;
use crate::{paths, registry};

#[derive(Debug, Clone, PartialEq)]
pub struct GitInfo {
    pub present: bool,
    pub valid: bool,
    pub head: Option<String>,
    pub branch: Option<String>,
    pub dirty: bool,
    pub untracked: u32,
    pub toplevel: Option<String>,
    pub worktree: bool,
}

pub fn git_available() -> bool {
    offline_command()
        .arg("--version")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

pub(crate) fn offline_command() -> Command {
    let mut command = Command::new("git");
    // Object reads in a partial clone can otherwise fetch missing objects.
    // A colon-separated allowlist with no protocol names also denies transports
    // on older Git. A nonempty value survives Windows subprocess environments.
    command
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_ALLOW_PROTOCOL", ":");
    command
}

/// Command-scope config that stops git from running configured helpers: fsmonitor,
/// and every filter driver listed for `root` (reading config runs nothing).
fn inert_overrides(root: &Path) -> Result<Vec<(String, String)>, String> {
    let listed = offline_command()
        .arg("-C")
        .arg(root)
        .args([
            "--no-optional-locks",
            "config",
            "--name-only",
            "--get-regexp",
            r"^filter\..*\.(clean|smudge|process|required)$",
        ])
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|e| format!("git unavailable: {e}"))?;
    // Exit 1 is git's answer for "no key matches": no drivers configured.
    let text = match listed.status.code() {
        Some(0) => String::from_utf8_lossy(&listed.stdout).into_owned(),
        Some(1) => String::new(),
        _ => {
            return Err(format!(
                "git config failed: {}",
                String::from_utf8_lossy(&listed.stderr).trim()
            ))
        }
    };
    let mut drivers = std::collections::BTreeSet::new();
    for key in text.lines() {
        let key = key.strip_prefix("filter.").unwrap_or(key);
        if let Some((name, _)) = key.rsplit_once('.') {
            drivers.insert(name.to_string());
        }
    }
    let mut overrides = vec![("core.fsmonitor".to_string(), String::new())];
    for driver in drivers {
        // An empty clean/smudge/process command means no filter; required=false
        // keeps a missing helper from failing the call.
        for key in ["clean", "smudge", "process"] {
            overrides.push((format!("filter.{driver}.{key}"), String::new()));
        }
        overrides.push((format!("filter.{driver}.required"), "false".to_string()));
    }
    Ok(overrides)
}

/// Passes `overrides` to git through the environment, for this subprocess only.
fn set_overrides(cmd: &mut std::process::Command, overrides: &[(String, String)]) {
    cmd.env("GIT_CONFIG_COUNT", overrides.len().to_string());
    for (i, (key, value)) in overrides.iter().enumerate() {
        cmd.env(format!("GIT_CONFIG_KEY_{i}"), key)
            .env(format!("GIT_CONFIG_VALUE_{i}"), value);
    }
}

fn git_out(root: &Path, args: &[&str]) -> Option<String> {
    // `status` runs core.fsmonitor and, for a file whose stat data changed, the clean
    // or process filter its attributes name, so both are emptied. Without the driver
    // list status does not run at all. `rev-parse` and `branch` read no file content.
    // Re-audit when adding a command.
    let overrides = if args.first() == Some(&"status") {
        inert_overrides(root).ok()?
    } else {
        vec![("core.fsmonitor".to_string(), String::new())]
    };
    let mut cmd = offline_command();
    cmd.arg("--no-optional-locks")
        .arg("-C")
        .arg(root)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0");
    set_overrides(&mut cmd, &overrides);
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim_end().to_string())
}

/// Git data of `root` that lies outside it: the git directory, the common directory,
/// alternate object stores, a work tree that is not `root`, and the targets of links in
/// any of them. Sorted, without a location that another listed one contains. Left out is
/// what the outside git directory itself ties to `root` (see `tied_to_root`).
/// An error means the locations could not be established.
pub fn external_locations(root: &Path) -> Result<Vec<String>, String> {
    let Ok(claim) = std::fs::symlink_metadata(root.join(".git")) else {
        return Ok(Vec::new());
    };
    let unreadable = || "git metadata unreadable (corrupt .git, or git not installed?)".to_string();
    let real = |path: &Path| std::fs::canonicalize(path).map_err(|_| unreadable());
    let root = real(root)?;
    let printed = git_out(
        &root,
        &[
            "rev-parse",
            "--show-toplevel",
            "--absolute-git-dir",
            "--git-common-dir",
        ],
    )
    .ok_or_else(unreadable)?;
    let lines: Vec<&str> = printed.lines().collect();
    let [top, git_dir, common] = lines[..] else {
        return Err(unreadable());
    };
    // `--git-common-dir` may be relative to the root.
    let (top, git_dir, common) = (
        real(Path::new(top))?,
        real(Path::new(git_dir))?,
        real(&root.join(common))?,
    );
    if claim.is_dir() && top != root {
        // Git found the repository above a broken `.git`; `identity_using` refuses it.
        return Err(unreadable());
    }
    let mut found = std::collections::BTreeSet::new();
    let objects = common.join("objects");
    // Usually one and the same directory.
    let dirs = std::collections::BTreeSet::from([&git_dir, &common]);
    for dir in &dirs {
        for refs in ["refs", "reftable"] {
            link_targets(&dir.join(refs), true, &mut found)?;
        }
    }
    link_targets(&objects, true, &mut found)?;
    if objects.join("info").join("alternates").exists() {
        // Git lists the alternates of alternates too.
        let listed = git_out(
            &root,
            &["-c", "core.quotePath=false", "count-objects", "-v"],
        )
        .ok_or_else(unreadable)?;
        for line in listed.lines() {
            if let Some(path) = line.strip_prefix("alternate: ") {
                // A path git had to quote does not resolve, and is refused.
                let store = real(&root.join(path))?;
                link_targets(&store, true, &mut found)?;
                found.insert(store);
            }
        }
    }
    // Added after the deep walks: `link_targets` takes a listed path for one it has walked.
    for dir in dirs {
        link_targets(dir, false, &mut found)?;
    }
    found.extend([top, git_dir.clone(), common.clone()]);
    let tied = tied_to_root(&root, &git_dir, &common);
    found.retain(|path| !path.starts_with(&root) && !(tied && path.starts_with(&common)));
    // Sorted by component, so a directory comes right before what it contains.
    let mut found: Vec<PathBuf> = found.into_iter().collect();
    found.dedup_by(|path, before| path.starts_with(before));
    found
        .into_iter()
        .map(|path| {
            path.into_os_string()
                .into_string()
                .map_err(|_| unreadable())
        })
        .collect()
}

/// Whether an outside git directory names `root` as its own work tree: a linked worktree
/// (`<common>/worktrees/<id>` whose `gitdir` file leads back to `root`) or a submodule
/// (`core.worktree` is `root`). A back pointer inside `root` proves nothing.
fn tied_to_root(root: &Path, git_dir: &Path, common: &Path) -> bool {
    if git_dir.starts_with(root) {
        return false;
    }
    let leads_to = |back: &str, to: &Path| {
        std::fs::canonicalize(git_dir.join(back)).is_ok_and(|found| found == to)
    };
    if git_dir == common {
        return git_out(root, &["config", "--local", "--get", "core.worktree"])
            .is_some_and(|back| leads_to(&back, root));
    }
    git_dir.parent() == Some(common.join("worktrees").as_path())
        && std::fs::read_to_string(git_dir.join("gitdir"))
            .is_ok_and(|back| leads_to(back.trim_end(), &root.join(".git")))
}

/// Adds the target of every link in `dir`, and when `deep` also below it and below the
/// folders it links to. An error names the path that could not be read. Links that lead
/// nowhere are skipped, and so are hooks and LFS data, which Riltra never reads.
fn link_targets(
    dir: &Path,
    deep: bool,
    found: &mut std::collections::BTreeSet<PathBuf>,
) -> Result<(), String> {
    use std::io::ErrorKind::NotFound;
    let fail = |path: &Path, e| format!("git metadata unreadable: {}: {e}", path.display());
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == NotFound => return Ok(()),
        Err(e) => return Err(fail(dir, e)),
    };
    for entry in entries {
        let entry = entry.map_err(|e| fail(dir, e))?;
        let kind = entry.file_type().map_err(|e| fail(&entry.path(), e))?;
        if kind.is_symlink() {
            if !deep && (entry.file_name() == "hooks" || entry.file_name() == "lfs") {
                continue;
            }
            match std::fs::canonicalize(entry.path()) {
                Ok(target) => {
                    let linked_dir = deep && target.is_dir();
                    // A target seen before was walked before, so a cycle ends here.
                    if found.insert(target.clone()) && linked_dir {
                        link_targets(&target, true, found)?;
                    }
                }
                Err(e) if e.kind() == NotFound => {}
                Err(e) => return Err(fail(&entry.path(), e)),
            }
        } else if deep && kind.is_dir() {
            link_targets(&entry.path(), true, found)?;
        }
    }
    Ok(())
}

/// The one gate before git reads `root`: every outside location must be approved in the
/// registry. Only a root that has one reads the registry. The error says what to do.
pub fn check_locations(root: &Path) -> Result<(), String> {
    let found = external_locations(root)?;
    if found.is_empty() {
        return Ok(());
    }
    let allowed = registry::load(&paths::registry_path())
        .ok()
        .and_then(|reg| {
            let root = canonical_str(root)?;
            reg.external_git.get(&root).cloned()
        });
    if allowed.is_some_and(|allowed| found.iter().all(|path| allowed.contains(path))) {
        return Ok(());
    }
    Err(format!(
        "git data outside the repository root is not approved: {}. To let Riltra read it, run \
         'riltra init' for this repository again with --allow-external-git",
        found.join(", ")
    ))
}

fn absent() -> GitInfo {
    GitInfo {
        present: false,
        valid: false,
        head: None,
        branch: None,
        dirty: false,
        untracked: 0,
        toplevel: None,
        worktree: false,
    }
}

/// How this root claims (or not) to be a repository.
#[derive(Debug, Clone, Copy, PartialEq)]
enum DotGit {
    /// Real directory: this root IS the worktree top, nothing else qualifies.
    Dir,
    /// File gitlink (worktree/submodule) or symlink/junction: follow git.
    Link,
}

fn canonical_str(p: &Path) -> Option<String> {
    std::fs::canonicalize(p)
        .ok()
        .map(|c| c.to_string_lossy().to_string())
}

/// Identity of the repository claimed at `root`, read through one gate shared by
/// `fingerprint` and `head_branch`. HEAD and branch are read only after the gate
/// passes; every gate failure leaves `toplevel`, `head` and `branch` empty.
struct Identity {
    present: bool,
    toplevel: Option<String>,
    head: Option<String>,
    branch: Option<String>,
}

fn identity_using(root: &Path, run: &dyn Fn(&Path, &[&str]) -> Option<String>) -> Identity {
    let unclaimed = |present| Identity {
        present,
        toplevel: None,
        head: None,
        branch: None,
    };
    let claim = match std::fs::symlink_metadata(root.join(".git")) {
        Err(_) => return unclaimed(false),
        Ok(m) if m.file_type().is_dir() => DotGit::Dir,
        Ok(_) => DotGit::Link,
    };
    let canon_root = match canonical_str(root) {
        Some(c) => c,
        None => return unclaimed(true),
    };
    let discovered =
        run(root, &["rev-parse", "--show-toplevel"]).and_then(|s| canonical_str(Path::new(&s)));
    let toplevel = match (claim, discovered) {
        (DotGit::Dir, Some(t)) if t == canon_root => Some(t),
        (DotGit::Link, Some(t)) => Some(t),
        _ => None,
    };
    let Some(toplevel) = toplevel else {
        return unclaimed(true);
    };
    let head = run(root, &["rev-parse", "HEAD"])
        .filter(|s| s.len() == 40 && s.chars().all(|c| c.is_ascii_hexdigit()));
    let branch = run(root, &["branch", "--show-current"]).filter(|s| !s.is_empty());
    Identity {
        present: true,
        toplevel: Some(toplevel),
        head,
        branch,
    }
}

/// HEAD commit and branch of the repository at `root`, through the same gate as
/// `fingerprint`: `(None, None)` unless `root` is its own work tree.
pub fn head_branch_using(
    root: &Path,
    run: &dyn Fn(&Path, &[&str]) -> Option<String>,
) -> (Option<String>, Option<String>) {
    let id = identity_using(root, run);
    (id.head, id.branch)
}

/// The HEAD commit and branch read through the posture of `git_out`, as `fingerprint` reads them.
pub fn head_branch(root: &Path) -> (Option<String>, Option<String>) {
    if check_locations(root).is_err() {
        return (None, None);
    }
    head_branch_using(root, &git_out)
}

/// Fingerprint the repository claimed at `root`. Never borrows a parent
/// repository: without a `.git` entry the answer is absent even inside a
/// larger work tree, and a directory `.git` only validates when the discovered
/// toplevel is this root itself (corrupt metadata or parent bleed → invalid).
pub fn fingerprint_using(root: &Path, run: &dyn Fn(&Path, &[&str]) -> Option<String>) -> GitInfo {
    let id = identity_using(root, run);
    let Some(toplevel) = id.toplevel else {
        return GitInfo {
            present: id.present,
            ..absent()
        };
    };
    let (head, branch) = (id.head, id.branch);
    let status = run(
        root,
        &["status", "--porcelain=v1", "--untracked-files=normal"],
    );
    // No status output without a successful run: an unverifiable work tree is
    // never reported clean, and the fingerprint is not valid (a failed status
    // used to fall through as clean + valid).
    let (dirty, untracked, status_ok) = match status {
        None => (false, 0, false),
        Some(text) => {
            let mut dirty = false;
            let mut untracked = 0u32;
            for line in text.lines() {
                if line.starts_with("??") {
                    untracked += 1;
                } else if !line.is_empty() {
                    dirty = true;
                }
            }
            (dirty, untracked, true)
        }
    };
    let git_dir =
        run(root, &["rev-parse", "--absolute-git-dir"]).and_then(|s| canonical_str(Path::new(&s)));
    // `--git-common-dir` may print relative (main repo) or absolute
    // (linked worktree); resolve against the root either way.
    let common_dir =
        run(root, &["rev-parse", "--git-common-dir"]).and_then(|s| canonical_str(&root.join(&s)));
    let worktree = match (git_dir, common_dir) {
        (Some(a), Some(b)) => a != b,
        _ => false,
    };
    GitInfo {
        present: true,
        valid: status_ok,
        head,
        branch,
        dirty,
        untracked,
        toplevel: Some(toplevel),
        worktree,
    }
}
/// The fingerprint through the posture of `git_out`: what every command except `changes` uses.
/// Git data that `check_locations` refuses is present and not valid.
pub fn fingerprint(root: &Path) -> GitInfo {
    if check_locations(root).is_err() {
        return GitInfo {
            present: true,
            ..absent()
        };
    }
    fingerprint_using(root, &git_out)
}

fn opt_json(value: &Option<String>) -> String {
    match value {
        Some(s) => format!("\"{}\"", escape(s)),
        None => "null".to_string(),
    }
}

/// Fixed key order: present, valid, head, branch, dirty, untracked, toplevel, worktree.
pub fn git_json(g: &GitInfo) -> String {
    format!(
        "{{\"present\":{},\"valid\":{},\"head\":{},\"branch\":{},\"dirty\":{},\"untracked\":{},\"toplevel\":{},\"worktree\":{}}}",
        g.present,
        g.valid,
        opt_json(&g.head),
        opt_json(&g.branch),
        g.dirty,
        g.untracked,
        opt_json(&g.toplevel),
        g.worktree
    )
}

/// What one git call returned. `code` is None when git was killed by a signal.
pub struct GitRun {
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: String,
}

/// Hardened git for `changes` and its freshness check. Every call carries the
/// same overrides: filter drivers (clean, smudge, process) emptied and marked not
/// required, the external diff and fsmonitor emptied, no pager, no optional locks,
/// literal pathspecs. Built-in conversions (`core.autocrlf`, `text`/`eol`) are not
/// drivers and keep working. Other commands use `git_out`, which empties the same
/// drivers for `status` but sets none of the diff, pager or pathspec options.
///
/// `git diff` refreshes the index it reads, whatever the optional-lock settings say, so
/// every call reads a private copy: the user's index is never written or locked.
pub struct DiffGit {
    overrides: Vec<(String, String)>,
    /// Holds the index copy and an empty hooks directory for as long as the runner lives.
    private: TempDir,
}

impl DiffGit {
    /// Reads the configured filter drivers (reading config runs nothing).
    pub fn new(root: &Path) -> Result<DiffGit, Failure> {
        check_locations(root).map_err(Failure::refused_git)?;
        let failed = |e| Failure::new(3, e);
        let mut overrides = inert_overrides(root).map_err(failed)?;
        let private = TempDir::create()?;
        copy_index(root, &private.path().join("index")).map_err(failed)?;
        // Writing even the private copy would run the repository's `post-index-change` hook.
        let hooks = private.path().join("hooks");
        std::fs::create_dir(&hooks)
            .map_err(|e| failed(format!("cannot create a temp directory: {e}")))?;
        overrides.extend([
            ("diff.external".to_string(), String::new()),
            ("core.hooksPath".to_string(), hooks.display().to_string()),
            // A file that was only touched is not a change, whatever the repository says.
            ("diff.autoRefreshIndex".to_string(), "true".to_string()),
            // A split index shares a file in the git directory with the original. Writing a
            // new shared file there expires old ones, so the copy is written whole.
            ("core.splitIndex".to_string(), "false".to_string()),
            (
                "splitIndex.sharedIndexExpire".to_string(),
                "never".to_string(),
            ),
        ]);
        Ok(DiffGit { overrides, private })
    }

    /// Runs a hardened call in the repository at `root`.
    pub fn run(&self, root: &Path, args: &[String]) -> Result<GitRun, String> {
        let mut cmd = offline_command();
        cmd.arg("-C")
            .arg(root)
            .args(["--no-optional-locks", "--no-pager"]);
        self.collect(cmd, args, &[], None)
    }

    /// Runs a hardened call with `cwd` as the working directory and no repository
    /// argument, with `extra` command-scope overrides on top of the hardened ones:
    /// `diff --no-index` on files outside any repository.
    pub fn run_in_with(
        &self,
        cwd: &Path,
        args: &[String],
        extra: &[(&str, &str)],
    ) -> Result<GitRun, String> {
        let mut cmd = offline_command();
        cmd.current_dir(cwd)
            .args(["--no-optional-locks", "--no-pager"]);
        self.collect(cmd, args, extra, None)
    }

    /// Runs a hardened call in `root` with `input` on its standard input.
    pub fn run_stdin(&self, root: &Path, args: &[String], input: &[u8]) -> Result<GitRun, String> {
        let mut cmd = offline_command();
        cmd.arg("-C")
            .arg(root)
            .args(["--no-optional-locks", "--no-pager"]);
        self.collect(cmd, args, &[], Some(input))
    }

    /// Trimmed stdout of a hardened call in `root`; `None` when git fails.
    pub fn text(&self, root: &Path, args: &[&str]) -> Option<String> {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let run = self.run(root, &args).ok()?;
        (run.code == Some(0)).then(|| String::from_utf8_lossy(&run.stdout).trim_end().to_string())
    }

    /// The value of a repository config key read through the hardened posture: `None`
    /// when the key is unset (git exits 1), an error when git cannot read the config.
    pub fn config_value(&self, root: &Path, key: &str) -> Result<Option<String>, String> {
        let args: Vec<String> = ["config", "--get", key]
            .iter()
            .map(|a| a.to_string())
            .collect();
        let run = self.run(root, &args)?;
        match run.code {
            Some(0) => Ok(Some(
                String::from_utf8_lossy(&run.stdout).trim().to_string(),
            )),
            Some(1) => Ok(None),
            _ => Err(format!("git config failed: {}", run.stderr)),
        }
    }

    /// The fingerprint of `root`, read through this hardened posture.
    pub fn fingerprint(&self, root: &Path) -> GitInfo {
        fingerprint_using(root, &|dir, args| self.text(dir, args))
    }

    fn collect(
        &self,
        mut cmd: std::process::Command,
        args: &[String],
        extra: &[(&str, &str)],
        input: Option<&[u8]>,
    ) -> Result<GitRun, String> {
        cmd.args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_PAGER", "cat")
            .env("PAGER", "cat")
            // Paths reach git as literal names: a `[`, `*` or `?` in a file name is not a pattern.
            .env("GIT_LITERAL_PATHSPECS", "1")
            .env("GIT_INDEX_FILE", self.private.path().join("index"))
            .env_remove("GIT_EXTERNAL_DIFF");
        let mut overrides = self.overrides.clone();
        overrides.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        set_overrides(&mut cmd, &overrides);
        match input {
            None => {
                let out = cmd.output().map_err(|e| format!("git unavailable: {e}"))?;
                Ok(GitRun {
                    code: out.status.code(),
                    stdout: out.stdout,
                    stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
                })
            }
            Some(input) => run_with_input(cmd, input),
        }
    }
}

/// Copies the index git would use at `root` (`GIT_INDEX_FILE` and linked worktrees included)
/// with its modification time: git compares content for an entry that is not older than the
/// index file. A repository without an index file leaves the copy absent, which git reads
/// as an empty index.
fn copy_index(root: &Path, to: &Path) -> Result<(), String> {
    let out = offline_command()
        .arg("-C")
        .arg(root)
        .args(["--no-optional-locks", "rev-parse", "--git-path", "index"])
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|e| format!("git unavailable: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git rev-parse failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let mut bytes = out.stdout;
    while matches!(bytes.last(), Some(b'\n' | b'\r')) {
        bytes.pop();
    }
    #[cfg(unix)]
    let printed =
        PathBuf::from(<std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(bytes));
    #[cfg(not(unix))]
    let printed = PathBuf::from(String::from_utf8_lossy(&bytes).into_owned());
    let fail = |e: std::io::Error| format!("cannot copy the git index: {e}");
    let mut from = match std::fs::File::open(root.join(printed)) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(fail(e)),
    };
    // Content and time come from one open handle, so a concurrent `git add` cannot mix them.
    let modified = from.metadata().and_then(|m| m.modified()).map_err(fail)?;
    let mut copy = std::fs::File::create(to).map_err(fail)?;
    std::io::copy(&mut from, &mut copy).map_err(fail)?;
    copy.set_modified(modified).map_err(fail)
}

/// Runs `cmd` with `input` on its standard input. The input is written on a helper thread
/// while stdout and stderr are drained, so neither side can block the other. If git exits
/// without reading all of its input, its own exit status and stderr are the answer.
fn run_with_input(mut cmd: std::process::Command, input: &[u8]) -> Result<GitRun, String> {
    use std::io::Write;
    cmd.stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("git unavailable: {e}"))?;
    let stdin = child.stdin.take();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let payload = input.to_vec();
    let writer = std::thread::spawn(move || -> std::io::Result<()> {
        match stdin {
            Some(mut stdin) => stdin.write_all(&payload),
            None => Ok(()),
        }
    });
    let out_reader = std::thread::spawn(move || drain(stdout));
    let err_reader = std::thread::spawn(move || drain(stderr));
    let status = match child.wait() {
        Ok(status) => status,
        Err(e) => {
            kill_and_reap(&mut child);
            let _ = writer.join();
            let _ = out_reader.join();
            let _ = err_reader.join();
            return Err(format!("git failed: {e}"));
        }
    };
    let stdout = out_reader
        .join()
        .map_err(|_| "git output thread panicked".to_string())?
        .map_err(|e| format!("git output failed: {e}"))?;
    let stderr = err_reader
        .join()
        .map_err(|_| "git error thread panicked".to_string())?
        .map_err(|e| format!("git output failed: {e}"))?;
    let written = writer
        .join()
        .map_err(|_| "git input thread panicked".to_string())?;
    let run = GitRun {
        code: status.code(),
        stdout,
        stderr: String::from_utf8_lossy(&stderr).trim().to_string(),
    };
    match written {
        Ok(()) => Ok(run),
        // git exited without reading all of its input: its own failure is the answer.
        Err(_) if !status.success() => Ok(run),
        Err(e) => Err(format!("git input failed: {e}")),
    }
}

/// Reads a child's pipe to its end (an absent pipe reads as empty).
fn drain<R: std::io::Read>(pipe: Option<R>) -> std::io::Result<Vec<u8>> {
    let mut buf = Vec::new();
    if let Some(mut pipe) = pipe {
        pipe.read_to_end(&mut buf)?;
    }
    Ok(buf)
}

/// Kills a child that could not be waited for, and reaps it. Errors are ignored: the child is
/// gone or out of reach either way.
fn kill_and_reap(child: &mut std::process::Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// Whether git finds `root` itself as its work-tree top. A `.git` that is not a
/// repository of its own would otherwise borrow a parent's. The call reads
/// repository discovery only and runs no repository code.
pub fn is_worktree_top(root: &Path) -> bool {
    let found = offline_command()
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "--show-toplevel"])
        .env("GIT_TERMINAL_PROMPT", "0")
        .output();
    match found {
        Ok(out) if out.status.success() => {
            let top = String::from_utf8_lossy(&out.stdout).trim_end().to_string();
            let top = canonical_str(Path::new(&top));
            top.is_some() && top == canonical_str(root)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{fingerprint, git_available, git_json, kill_and_reap};
    use crate::testutil::{git_repo, tmpdir};

    #[test]
    fn fingerprints_clean_repo_with_branch() {
        let Some(dir) = git_repo("git-clean", "main") else {
            return;
        };
        let g = fingerprint(&dir);
        assert!(g.present && g.valid);
        assert_eq!(g.head.as_ref().map(String::len), Some(40));
        assert_eq!(g.branch.as_deref(), Some("main"));
        assert!(!g.dirty);
        assert_eq!(g.untracked, 0);
        assert!(!g.worktree);
        assert!(g.toplevel.is_some());
    }

    #[test]
    fn detects_dirty_and_untracked() {
        let Some(dir) = git_repo("git-dirty", "main") else {
            return;
        };
        std::fs::write(dir.join("a.txt"), "changed\n").unwrap();
        std::fs::write(dir.join("new.txt"), "new\n").unwrap();
        let g = fingerprint(&dir);
        assert!(g.valid && g.dirty);
        assert_eq!(g.untracked, 1);
    }

    #[test]
    fn detects_linked_worktree() {
        if !git_available() {
            return;
        }
        let Some(dir) = git_repo("git-wt", "main") else {
            return;
        };
        let wt = dir.join("wt");
        let st = std::process::Command::new("git")
            .args(["worktree", "add", "--detach"])
            .arg(&wt)
            .current_dir(&dir)
            .env("GIT_TERMINAL_PROMPT", "0")
            .status()
            .expect("run git worktree");
        if !st.success() {
            return;
        }
        let g = fingerprint(&wt);
        assert!(g.present && g.valid && g.worktree);
        assert!(git_json(&g).contains("\"worktree\":true"));
    }

    #[test]
    fn non_git_dir_is_not_present_and_corrupt_is_invalid() {
        let dir = tmpdir("git-plain");
        let g = fingerprint(&dir);
        assert!(!g.present && !g.valid);
        assert!(g.head.is_none() && g.branch.is_none());

        let corrupt = tmpdir("git-corrupt");
        std::fs::create_dir_all(corrupt.join(".git")).unwrap();
        std::fs::write(corrupt.join(".git").join("HEAD"), "garbage-no-newline").unwrap();
        let c = fingerprint(&corrupt);
        assert!(c.present && !c.valid);

        // Broken worktree pointer: git refuses the gitfile and (unlike the
        // directory case) never walks up into a parent repository.
        let corrupt_file = tmpdir("git-corrupt-file");
        std::fs::write(corrupt_file.join(".git"), "garbage").unwrap();
        let f = fingerprint(&corrupt_file);
        assert!(f.present && !f.valid);
    }

    #[test]
    fn status_failure_is_never_clean_nor_valid() {
        let Some(dir) = git_repo("git-status-fail", "main") else {
            return;
        };
        // Real modification that status must report...
        std::fs::write(dir.join("a.txt"), "changed\n").unwrap();
        // ...then destroy the evidence channel: rev-parse still works,
        // but status cannot verify anything.
        let index = std::fs::File::options()
            .write(true)
            .open(dir.join(".git").join("index"))
            .unwrap();
        index.set_len(20).unwrap();
        let g = fingerprint(&dir);
        assert!(g.present);
        assert!(
            !g.valid,
            "unverifiable status must not be reported valid (and its clean/dirty flags are meaningless)"
        );
    }

    fn set_config(dir: &std::path::Path, key: &str, value: &str) {
        assert!(std::process::Command::new("git")
            .args(["config", key, value])
            .current_dir(dir)
            .env("GIT_TERMINAL_PROMPT", "0")
            .status()
            .expect("git config")
            .success());
    }

    #[test]
    fn status_never_runs_repo_configured_fsmonitor() {
        let Some(dir) = git_repo("git-fsmonitor", "main") else {
            return;
        };
        let marker = dir.join("fsmonitor-marker");
        let _ = std::fs::remove_file(&marker);
        // Payload that provably executes pre-fix (verified by probe: marker
        // created by plain `git status` without mitigation).
        #[cfg(windows)]
        {
            std::fs::write(
                dir.join("w.ps1"),
                "New-Item -Path $args[0] -ItemType File -Force | Out-Null\n",
            )
            .unwrap();
            let script = dir.join("w.ps1").to_string_lossy().replace('\\', "/");
            let target = marker.to_string_lossy().replace('\\', "/");
            set_config(
                &dir,
                "core.fsmonitor",
                &format!("powershell -NoProfile -File {script} {target}"),
            );
        }
        #[cfg(unix)]
        {
            set_config(
                &dir,
                "core.fsmonitor",
                &format!("sh -c 'touch \"$1\"' sh {}", marker.to_string_lossy()),
            );
        }
        let g = fingerprint(&dir);
        assert!(
            g.present && g.valid,
            "mitigation must not break working repos"
        );
        assert!(
            !marker.exists(),
            "repo-configured fsmonitor must not execute during fingerprint"
        );
    }

    #[test]
    fn status_never_runs_repo_configured_filters() {
        let Some(dir) = git_repo("git-filter", "main") else {
            return;
        };
        // Inside `.git`, so neither file counts as untracked.
        let marker = dir.join(".git").join("filter-marker");
        let info = dir.join(".git").join("info");
        std::fs::create_dir_all(&info).unwrap();
        std::fs::write(info.join("attributes"), "a.txt filter=x\n").unwrap();
        // Git runs a filter command through its shell on every platform. The filter
        // passes the bytes through, so the file stays clean either way.
        let target = marker.to_string_lossy().replace('\\', "/");
        set_config(
            &dir,
            "filter.x.clean",
            &format!("echo ran >> '{target}'; cat"),
        );
        set_config(&dir, "filter.x.required", "true");
        // A new modification time makes status compare the content, which is when the
        // filter would run. The index is never refreshed, so this holds for both calls.
        std::fs::File::options()
            .write(true)
            .open(dir.join("a.txt"))
            .unwrap()
            .set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(60))
            .unwrap();
        // Positive control: an unhardened status does run it.
        assert!(std::process::Command::new("git")
            .args(["--no-optional-locks", "status", "--porcelain=v1"])
            .current_dir(&dir)
            .env("GIT_TERMINAL_PROMPT", "0")
            .output()
            .expect("git status")
            .status
            .success());
        assert!(marker.exists(), "the filter must be able to run at all");
        std::fs::remove_file(&marker).unwrap();

        let index = dir.join(".git").join("index");
        let state = || {
            let modified = std::fs::metadata(&index).unwrap().modified().unwrap();
            (std::fs::read(&index).unwrap(), modified)
        };
        let before = state();
        let g = fingerprint(&dir);
        assert!(
            !marker.exists(),
            "a repo-configured filter must not execute during fingerprint"
        );
        assert!(g.present && g.valid && !g.dirty);
        assert_eq!(g.untracked, 0);
        assert!(before == state(), "the index must not be written");
    }

    #[test]
    fn git_json_has_fixed_key_order_with_nulls() {
        let dir = tmpdir("git-json");
        let g = fingerprint(&dir);
        assert_eq!(
            git_json(&g),
            "{\"present\":false,\"valid\":false,\"head\":null,\"branch\":null,\"dirty\":false,\"untracked\":0,\"toplevel\":null,\"worktree\":false}"
        );
    }

    #[test]
    fn stdin_larger_than_a_pipe_is_drained_while_it_is_written() {
        let Some(dir) = crate::testutil::git_repo("git-stdin", "main") else {
            return;
        };
        let diff = super::DiffGit::new(&dir).expect("driver listing");
        // About 1 MB of path input; check-attr answers one record per path, so the output
        // is larger than a pipe buffer and a write-first helper would block forever.
        let mut input = Vec::new();
        for i in 0..25000 {
            input.extend_from_slice(
                format!("dir{:03}/a-fairly-long-file-name-{i:06}.txt", i % 50).as_bytes(),
            );
            input.push(0);
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let args: Vec<String> = ["check-attr", "-z", "--stdin", "filter"]
                .iter()
                .map(|s| s.to_string())
                .collect();
            let result = diff
                .run_stdin(&dir, &args, &input)
                .map(|run| (run.code, run.stdout.len()));
            tx.send(result).ok();
        });
        match rx.recv_timeout(std::time::Duration::from_secs(180)) {
            Ok(result) => {
                let (code, len) = result.expect("check-attr run");
                assert_eq!(code, Some(0));
                assert!(
                    len > 1_000_000,
                    "the output must exceed a pipe buffer: {len}"
                );
            }
            Err(_) => {
                panic!("no result within 180 s: the stdin write and the stdout read deadlocked")
            }
        }
    }

    #[test]
    fn a_failed_git_exit_keeps_its_stderr_when_the_input_write_fails() {
        let Some(dir) = crate::testutil::git_repo("git-stderr", "main") else {
            return;
        };
        let diff = super::DiffGit::new(&dir).expect("driver listing");
        // The command does not exist and exits before it reads its input, so the write of
        // a large input fails; git's own error is the answer.
        let input = vec![b'a'; 4 * 1024 * 1024];
        let args = vec!["no-such-git-command".to_string()];
        let run = diff
            .run_stdin(&dir, &args, &input)
            .expect("the run reports git's own failure");
        assert_ne!(run.code, Some(0));
        assert!(run.stderr.contains("not a git command"), "{}", run.stderr);
    }

    #[test]
    fn kill_and_reap_leaves_no_running_child() {
        let mut child = std::process::Command::new("git")
            .args(["hash-object", "--stdin"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("spawn git");
        kill_and_reap(&mut child);
        let status = child
            .try_wait()
            .expect("poll the child")
            .expect("the child was reaped");
        assert!(!status.success());
    }
}
