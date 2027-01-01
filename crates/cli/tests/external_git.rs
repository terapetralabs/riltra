// SPDX-License-Identifier: Apache-2.0
//! Git data outside the registered root is read only after one explicit approval.
//! Layouts that the outside Git data itself confirms (linked worktrees, submodules)
//! need none. Every refusal is paired with the same call after approval, so a case
//! that could never show the outside definition cannot pass.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Not a word of the output format: `hunks_outside_definitions` is a key of `changes`.
const OUTSIDE_DEF: &str = "canary_zq7";

/// One temp folder with `home` (RILTRA_HOME), `root` (registered) and `outside` (a repository).
struct Layout {
    base: PathBuf,
}

impl Layout {
    /// `None` when git is missing; the test is skipped then.
    fn new(tag: &str) -> Option<Layout> {
        let git = Command::new("git").arg("--version").output();
        if !git.is_ok_and(|o| o.status.success()) {
            return None;
        }
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let base =
            std::env::temp_dir().join(format!("riltra-extgit-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for dir in ["home", "root"] {
            std::fs::create_dir_all(base.join(dir)).unwrap();
        }
        let layout = Layout { base };
        layout.repo("outside");
        std::fs::write(
            layout.root().join("own.py"),
            "def own_definition():\n    pass\n",
        )
        .unwrap();
        Some(layout)
    }

    fn root(&self) -> PathBuf {
        self.base.join("root")
    }

    fn outside(&self) -> PathBuf {
        self.base.join("outside")
    }

    /// A repository with one commit that defines `OUTSIDE_DEF`.
    fn repo(&self, name: &str) -> PathBuf {
        let dir = self.base.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q", "-b", "main", "."]);
        git(&dir, &["config", "user.email", "t@t"]);
        git(&dir, &["config", "user.name", "t"]);
        git(&dir, &["config", "maintenance.auto", "false"]);
        std::fs::write(
            dir.join("secret.py"),
            format!("def {OUTSIDE_DEF}():\n    return 1\n"),
        )
        .unwrap();
        git(&dir, &["add", "secret.py"]);
        git(&dir, &["commit", "-q", "-m", "init"]);
        dir
    }

    fn head(&self) -> String {
        git(&self.outside(), &["rev-parse", "HEAD"])
    }

    fn riltra(&self, args: &[&str]) -> (i32, String, String) {
        let out = Command::new(env!("CARGO_BIN_EXE_riltra"))
            .args(args)
            .env("RILTRA_HOME", self.base.join("home"))
            .output()
            .expect("spawn riltra");
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }

    /// The response line of one MCP tool call, in a server of its own.
    fn mcp(&self, tool: &str) -> String {
        let mut server = Command::new(env!("CARGO_BIN_EXE_riltra"))
            .args(["mcp", "--all-tools"])
            .env("RILTRA_HOME", self.base.join("home"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("spawn riltra mcp");
        let mut input = server.stdin.take().unwrap();
        for message in [
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"0"}}}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            &format!(
                r#"{{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{{"name":"{tool}","arguments":{{"repo":"r"}}}}}}"#
            ),
        ] {
            writeln!(input, "{message}").unwrap();
        }
        let answer = BufReader::new(server.stdout.take().unwrap())
            .lines()
            .map(|line| line.unwrap())
            .find(|line| line.contains(r#""id":2"#))
            .expect("an answer to the tool call");
        drop(input);
        server.wait().unwrap();
        answer
    }

    /// A refused MCP call says so without naming any location: the CLI does that.
    fn assert_mcp_names_no_location(&self, case: &str) {
        let base = self.base.file_name().unwrap().to_str().unwrap();
        for tool in ["riltra_code_changes", "riltra_change_checks"] {
            let answer = self.mcp(tool);
            assert!(answer.contains(r#""isError":true"#), "{case}: {answer}");
            assert!(answer.contains("riltra doctor"), "{case}: {answer}");
            assert!(!answer.contains(base), "{case} {tool}: {answer}");
        }
        let (_, _, err) = self.riltra(&["changes", "--repo", "r"]);
        assert!(err.contains(base), "{case}: the CLI names it: {err}");
    }

    fn init(&self, extra: &[&str]) -> (i32, String, String) {
        let root = self.root();
        let mut args = vec!["init", "--repo", root.to_str().unwrap(), "--name", "r"];
        args.extend(extra);
        self.riltra(&args)
    }

    fn allow(&self) {
        let (code, _, err) = self.init(&["--allow-external-git"]);
        assert_eq!(code, 0, "{err}");
    }

    /// No command shows the outside repository, and each refusal says how to approve it.
    fn assert_refused(&self, case: &str) {
        let head = self.head();
        for args in [
            &["changes", "--repo", "r"][..],
            &["checks", "--repo", "r"],
            &["repo", "status", "--repo", "r"],
            &["doctor", "--repo", "r"],
        ] {
            let (code, out, err) = self.riltra(args);
            assert_eq!(code, 3, "{case} {args:?}: {out}{err}");
            let all = out + &err;
            assert!(!all.contains(OUTSIDE_DEF), "{case} {args:?}: {all}");
            assert!(!all.contains(&head), "{case} {args:?}: {all}");
            assert!(
                all.contains("--allow-external-git"),
                "{case} {args:?}: {all}"
            );
        }
        self.assert_mcp_names_no_location(case);
    }

    /// Git features work, and `changes` shows the definition that only the Git data holds.
    fn assert_works(&self, case: &str) {
        let (code, out, err) = self.riltra(&["changes", "--repo", "r"]);
        assert_eq!(code, 0, "{case}: {err}");
        assert!(out.contains(OUTSIDE_DEF), "{case}: {out}");
        let answer = self.mcp("riltra_code_changes");
        assert!(answer.contains(OUTSIDE_DEF), "{case}: {answer}");
        let (code, out, err) = self.riltra(&["repo", "status", "--repo", "r"]);
        assert_eq!(code, 0, "{case}: {out}{err}");
    }

    /// Refused before the approval, working after it.
    fn assert_needs_approval(&self, case: &str) {
        let (code, out, err) = self.init(&[]);
        assert_eq!(code, 0, "{case}: {err}");
        assert!(out.contains("\"registered\":true"), "{case}: {out}");
        assert!(err.contains("--allow-external-git"), "{case}: {err}");
        self.assert_refused(case);
        self.allow();
        self.assert_works(case);
    }

    fn assert_needs_none(&self, case: &str) {
        let (code, _, err) = self.init(&[]);
        assert_eq!((code, err.as_str()), (0, ""), "{case}");
        self.assert_works(case);
    }

    fn gitfile(&self, to: &str) {
        std::fs::write(self.root().join(".git"), format!("gitdir: {to}\n")).unwrap();
    }

    /// A real `.git` directory in the root, holding `files`.
    fn git_dir(&self, files: &[(&str, String)]) -> PathBuf {
        let dir = self.root().join(".git");
        std::fs::create_dir_all(&dir).unwrap();
        for (name, text) in files {
            std::fs::write(dir.join(name), text).unwrap();
        }
        dir
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A path as git writes it.
fn slashed(path: &Path) -> String {
    path.to_str().unwrap().replace('\\', "/")
}

/// A folder link without extra privilege: a symlink, or a junction on Windows.
fn link_dir(target: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    // `cmd` reads a forward slash as the start of an option.
    #[cfg(windows)]
    assert!(Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .args([link, target].map(|p| p.components().collect::<PathBuf>()))
        .output()
        .is_ok_and(|o| o.status.success()));
}

/// Takes away or gives back the right to list `dir`.
fn set_listable(dir: &Path, listable: bool) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if listable { 0o755 } else { 0o000 };
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode)).unwrap();
    }
    // S-1-1-0 is Everyone, whatever the language of Windows.
    #[cfg(windows)]
    assert!(Command::new("icacls")
        .arg(dir)
        .args(if listable {
            ["/remove:d", "*S-1-1-0"]
        } else {
            ["/deny", "*S-1-1-0:(RD)"]
        })
        .output()
        .is_ok_and(|o| o.status.success()));
}

#[test]
fn a_gitfile_to_outside_needs_approval() {
    let Some(l) = Layout::new("gitfile") else {
        return;
    };
    l.gitfile(&slashed(&l.outside().join(".git")));
    l.assert_needs_approval("gitfile");
}

#[test]
fn a_linked_git_dir_needs_approval() {
    let Some(l) = Layout::new("link") else {
        return;
    };
    link_dir(&l.outside().join(".git"), &l.root().join(".git"));
    l.assert_needs_approval("link");
}

#[test]
fn a_common_dir_outside_needs_approval_even_with_a_back_pointer_in_the_root() {
    let Some(l) = Layout::new("commondir") else {
        return;
    };
    let own = slashed(&l.root().join(".git"));
    l.git_dir(&[
        ("HEAD", "ref: refs/heads/main\n".into()),
        ("commondir", slashed(&l.outside().join(".git")) + "\n"),
        ("gitdir", own + "\n"),
    ]);
    l.assert_needs_approval("commondir");
}

#[test]
fn a_git_dir_cannot_vouch_for_a_common_dir_that_does_not_hold_it() {
    let Some(l) = Layout::new("vouch") else {
        return;
    };
    let store = l.base.join("store");
    std::fs::create_dir(&store).unwrap();
    std::fs::write(store.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    std::fs::write(store.join("gitdir"), "../root/.git\n").unwrap();
    std::fs::write(
        store.join("commondir"),
        slashed(&l.outside().join(".git")) + "\n",
    )
    .unwrap();
    l.gitfile("../store");
    l.assert_needs_approval("vouch");
}

/// A repository of the root's own whose only commit comes from `alternates`.
fn borrowing_repo(l: &Layout, objects: &str) {
    let root = l.root();
    git(&root, &["init", "-q", "-b", "main", "."]);
    std::fs::write(
        root.join(".git/objects/info/alternates"),
        format!("{objects}\n"),
    )
    .unwrap();
    git(&root, &["update-ref", "refs/heads/main", &l.head()]);
}

#[test]
fn outside_alternates_need_approval() {
    let Some(l) = Layout::new("alternates") else {
        return;
    };
    borrowing_repo(&l, &slashed(&l.outside().join(".git/objects")));
    l.assert_needs_approval("alternates");
}

#[test]
fn outside_alternates_with_a_relative_path_need_approval() {
    let Some(l) = Layout::new("relative-alternates") else {
        return;
    };
    borrowing_repo(&l, "../../../outside/.git/objects");
    l.assert_needs_approval("relative alternates");
}

#[test]
fn alternates_of_alternates_need_approval() {
    let Some(l) = Layout::new("nested-alternates") else {
        return;
    };
    let inner = l.root().join("objects-inside");
    std::fs::create_dir_all(inner.join("info")).unwrap();
    std::fs::write(
        inner.join("info/alternates"),
        slashed(&l.outside().join(".git/objects")) + "\n",
    )
    .unwrap();
    borrowing_repo(&l, &slashed(&inner));
    l.assert_needs_approval("nested alternates");
}

#[test]
fn linked_objects_and_refs_need_approval() {
    let Some(l) = Layout::new("linked-parts") else {
        return;
    };
    let dir = l.git_dir(&[("HEAD", "ref: refs/heads/main\n".into())]);
    for part in ["objects", "refs"] {
        link_dir(&l.outside().join(".git").join(part), &dir.join(part));
    }
    l.assert_needs_approval("linked parts");
}

#[test]
fn a_link_deep_inside_the_object_store_needs_approval() {
    let Some(l) = Layout::new("linked-pack") else {
        return;
    };
    git(&l.outside(), &["repack", "-q", "-a", "-d"]);
    git(&l.root(), &["init", "-q", "-b", "main", "."]);
    let pack = l.root().join(".git/objects/pack");
    std::fs::remove_dir(&pack).unwrap();
    link_dir(&l.outside().join(".git/objects/pack"), &pack);
    git(&l.root(), &["update-ref", "refs/heads/main", &l.head()]);
    l.assert_needs_approval("linked pack");
}

#[test]
fn a_link_behind_a_linked_folder_is_named_too() {
    let Some(l) = Layout::new("chained") else {
        return;
    };
    git(&l.root(), &["init", "-q", "-b", "main", "."]);
    let middle = l.base.join("middle");
    std::fs::create_dir(&middle).unwrap();
    link_dir(&l.outside(), &middle.join("next"));
    // The same folder linked twice, or a link to the root, must not hide what follows.
    link_dir(&middle, &l.root().join(".git/extra"));
    link_dir(&middle, &l.root().join(".git/objects/ab"));
    let third = l.repo("third");
    link_dir(&third, &l.root().join("next"));
    link_dir(&l.root(), &l.root().join(".git/objects/cd"));
    let (code, _, err) = l.init(&[]);
    assert_eq!(code, 0, "{err}");
    for name in ["middle", "outside", "third"] {
        let path = std::fs::canonicalize(l.base.join(name)).unwrap();
        assert!(err.contains(path.to_str().unwrap()), "{name}: {err}");
    }
}

#[test]
fn an_unreadable_folder_stops_only_what_git_reads_and_is_named() {
    let Some(l) = Layout::new("unreadable") else {
        return;
    };
    git(&l.root(), &["init", "-q", "-b", "main", "."]);
    let private = l.base.join("linked").join("private");
    std::fs::create_dir_all(&private).unwrap();
    set_listable(&private, false);
    if std::fs::read_dir(&private).is_ok() {
        return; // root on Unix lists it anyway
    }
    let status = || l.riltra(&["repo", "status", "--repo", "r"]);

    // Git never looks behind this link, so its content does not matter.
    link_dir(&l.base.join("linked"), &l.root().join(".git/extra"));
    let allowed = l.init(&["--allow-external-git"]);
    let readable = status();

    // Git reads the object store, so here the folder must be listed first.
    link_dir(
        &l.base.join("linked"),
        &l.root().join(".git/objects").join("ab"),
    );
    let (code, _, note) = l.init(&[]);
    let refused = status();
    l.assert_mcp_names_no_location("unreadable");
    set_listable(&private, true);

    assert_eq!(allowed.0, 0, "{}", allowed.2);
    assert_eq!(readable.0, 0, "{}", readable.2);
    assert_eq!(code, 0, "{note}");
    assert!(note.contains("private"), "{note}");
    assert_eq!(refused.0, 3, "{}", refused.1);
    assert!(refused.2.contains("private"), "{}", refused.2);
    l.allow();
    assert_eq!(status().0, 0);
}

#[test]
fn a_shared_hooks_folder_needs_no_approval() {
    let Some(l) = Layout::new("hooks") else {
        return;
    };
    git(&l.root(), &["init", "-q", "-b", "main", "."]);
    let hooks = l.root().join(".git/hooks");
    let _ = std::fs::remove_dir_all(&hooks);
    link_dir(&l.outside(), &hooks);
    let (code, _, err) = l.init(&[]);
    assert_eq!((code, err.as_str()), (0, ""));
}

/// `root` becomes a linked worktree of `outside`, with the file deleted so `changes` lists it.
fn worktree(l: &Layout) {
    std::fs::remove_dir_all(l.root()).unwrap();
    let root = slashed(&l.root());
    git(
        &l.outside(),
        &["worktree", "add", "-q", "--detach", root.as_str()],
    );
    std::fs::remove_file(l.root().join("secret.py")).unwrap();
}

#[test]
fn a_linked_worktree_needs_no_approval() {
    let Some(l) = Layout::new("worktree") else {
        return;
    };
    worktree(&l);
    l.assert_needs_none("worktree");
}

#[test]
fn a_linked_worktree_with_relative_pointers_needs_no_approval() {
    let Some(l) = Layout::new("worktree-rel") else {
        return;
    };
    worktree(&l);
    l.gitfile("../outside/.git/worktrees/root");
    std::fs::write(
        l.outside().join(".git/worktrees/root/gitdir"),
        "../../../../root/.git\n",
    )
    .unwrap();
    l.assert_needs_none("relative worktree");
}

#[test]
fn a_linked_worktree_does_not_vouch_for_its_repositorys_alternates() {
    let Some(l) = Layout::new("worktree-alternates") else {
        return;
    };
    worktree(&l);
    let other = l.repo("other");
    std::fs::write(
        l.outside().join(".git/objects/info/alternates"),
        slashed(&other.join(".git/objects")) + "\n",
    )
    .unwrap();
    l.assert_needs_approval("worktree alternates");
}

#[test]
fn a_submodule_needs_no_approval() {
    let Some(l) = Layout::new("submodule") else {
        return;
    };
    std::fs::remove_dir_all(l.root()).unwrap();
    let from = slashed(&l.outside());
    git(&l.base, &["init", "-q", "-b", "main", "."]);
    git(
        &l.base,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "--quiet",
            "add",
            from.as_str(),
            "root",
        ],
    );
    std::fs::remove_file(l.root().join("secret.py")).unwrap();
    l.assert_needs_none("submodule");
}

#[test]
fn git_data_inside_the_root_needs_no_approval() {
    let Some(l) = Layout::new("inside") else {
        return;
    };
    // `--separate-git-dir` and alternates, both below the root.
    std::fs::rename(l.outside().join(".git"), l.root().join("store")).unwrap();
    l.gitfile("store");
    l.assert_needs_none("inside");
}

#[test]
fn an_approval_covers_only_the_locations_it_named() {
    let Some(l) = Layout::new("retarget") else {
        return;
    };
    let other = l.repo("other");
    l.gitfile(&slashed(&other.join(".git")));
    l.allow();
    l.assert_works("approved");
    // A plain `init` neither grants nor drops an approval.
    assert_eq!(l.init(&[]).0, 0);
    l.assert_works("after a plain init");
    l.gitfile(&slashed(&l.outside().join(".git")));
    l.assert_refused("retargeted");
    assert_eq!(l.init(&[]).0, 0);
    l.assert_refused("retargeted, after a plain init");
}

#[test]
fn features_without_git_work_before_the_approval() {
    let Some(l) = Layout::new("no-git-features") else {
        return;
    };
    l.gitfile(&slashed(&l.outside().join(".git")));
    assert_eq!(l.init(&[]).0, 0);
    for args in [
        &["scan", "--repo", "r"][..],
        &["grep", "--repo", "r", "--pattern", "own_definition"],
        &["index", "--repo", "r"],
        &["search", "--repo", "r", "--symbol", "own_definition"],
    ] {
        let (code, out, err) = l.riltra(args);
        assert_eq!(code, 0, "{args:?}: {err}");
        assert!(!out.contains(&l.head()), "{args:?}: {out}");
        if args[0] == "search" {
            assert!(out.contains("\"total\":1"), "{out}");
            assert!(out.contains("\"freshness\":\"unknown\""), "{out}");
        }
    }
}

#[test]
fn a_broken_git_dir_never_offers_the_repository_above_it() {
    let Some(l) = Layout::new("nested") else {
        return;
    };
    git(&l.base, &["init", "-q", "-b", "main", "."]);
    std::fs::create_dir(l.root().join(".git")).unwrap();
    let (code, _, err) = l.init(&[]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("git metadata unreadable"), "{err}");
    assert!(!err.contains("--allow-external-git"), "{err}");
    let (code, out, _) = l.riltra(&["repo", "status", "--repo", "r"]);
    assert_eq!(code, 3);
    assert!(out.contains("\"valid\":false"), "{out}");
}
