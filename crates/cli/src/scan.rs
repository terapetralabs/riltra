// SPDX-License-Identifier: Apache-2.0
//! M2 repository scan: deterministic walk plus per-file syntax facts.
//!
//! Policy (explicit, stable): sorted entries, symlinks never followed,
//! `.git` never entered, `.riltraignore` honored, per-file size cap,
//! binary/non-UTF8 refused, unknown extensions and CUDA reported as
//! unsupported — never parsed. The envelope is byte-deterministic for
//! identical input (no timings inside); durations are measured externally.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::ignore::{is_ignored, load_rules_bound};
use crate::json::escape;
use crate::paths::{contains, BoundRoot};
use crate::syntax::{classify, file_facts_json, language_name, parse_source, FileKind, Language};

pub const MAX_FILE_BYTES: u64 = 1024 * 1024;
pub const MAX_UNSUPPORTED_EXAMPLES: usize = 50;

pub struct ScanOptions {
    /// Explicit relative paths; empty means a full walk of the root.
    pub paths: Vec<String>,
    /// Case-sensitive substring filter on definition names (ok entries only).
    pub symbol: Option<String>,
}

/// One scanned file: its JSON plus its definition names (for `--symbol`).
struct Entry {
    json: String,
    def_names: Vec<String>,
}

/// Walk decision per file, shared by JSON scanning and index building so both
/// enforce identical policy (sorted walk, no symlink following, `.git` and
/// ignore skips, containment). Content checks (size, binary) stay with the
/// reader as a TOCTOU guard.
#[derive(Debug, Clone, PartialEq)]
pub enum PlanAction {
    Parse(Language),
    Skip(&'static str),
    Unsupported(&'static str),
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlannedFile {
    pub rel: String,
    pub full: PathBuf,
    pub action: PlanAction,
}

/// Full deterministic walk of `root`, returning one plan entry per file.
/// Directory-level skips (escapes, unreadable dirs) ride along separately
/// since directories produce no file entries.
pub fn plan_walk(root: &Path) -> Result<(Vec<PlannedFile>, DirSkips), String> {
    let canon_root = root
        .canonicalize()
        .map_err(|e| format!("cannot resolve root: {e}"))?;
    let bound =
        BoundRoot::open_checked(&canon_root).map_err(|e| format!("cannot open root: {e}"))?;
    plan_walk_bound(&canon_root, &bound)
}

pub(crate) fn plan_walk_bound(
    canon_root: &Path,
    bound: &BoundRoot,
) -> Result<(Vec<PlannedFile>, DirSkips), String> {
    let (rules, info) = load_rules_bound(canon_root, bound);
    if let Some(problem) = info.problem {
        return Err(problem);
    }
    let mut plan = Vec::new();
    let mut skips = DirSkips::default();
    walk_plan(bound, canon_root, "", &rules, &mut plan, &mut skips);
    Ok((plan, skips))
}

#[derive(Debug, Default)]
pub struct DirSkips {
    pub escape: usize,
    pub unreadable: usize,
}

impl DirSkips {
    pub(crate) fn ensure_complete(&self) -> Result<(), String> {
        if self.escape == 0 && self.unreadable == 0 {
            Ok(())
        } else {
            Err("repository walk incomplete".to_string())
        }
    }
}

#[derive(Default)]
struct Counters {
    discovered: usize,
    processed: usize,
    definitions: usize,
    imports: usize,
    calls: usize,
    errors: u32,
    skipped_ignored: usize,
    skipped_large: usize,
    skipped_binary: usize,
    skipped_symlink: usize,
    skipped_escape: usize,
    skipped_unreadable: usize,
    unsupported_total: usize,
}

fn skipped_json(rel: &str, reason: &str) -> String {
    format!(
        "{{\"path\":\"{}\",\"status\":\"skipped\",\"reason\":\"{}\"}}",
        escape(rel),
        reason
    )
}

fn unsupported_json(rel: &str, reason: &str) -> String {
    format!(
        "{{\"path\":\"{}\",\"status\":\"unsupported\",\"reason\":\"{}\"}}",
        escape(rel),
        reason
    )
}

pub(crate) fn unsupported_reason(kind: &FileKind) -> &'static str {
    match kind {
        FileKind::Supported(_) => "supported",
        FileKind::CudaExperimental => "cuda-experimental",
        FileKind::UnsupportedExtension => "unsupported-extension",
    }
}

/// Render one planned file into JSON, enforcing content checks at read time
/// (size cap, binary refusal) as a TOCTOU guard behind the walk decision.
fn render_planned(
    source: (&BoundRoot, &Path),
    rel: &str,
    action: &PlanAction,
    entries: &mut Vec<Entry>,
    counters: &mut Counters,
    unsupported: &mut Vec<(String, String)>,
    languages: &mut BTreeMap<String, u32>,
) {
    let (bound, read_path) = source;
    counters.discovered += 1;
    if let PlanAction::Skip(reason) = action {
        match *reason {
            "ignored" => counters.skipped_ignored += 1,
            "symlink-not-followed" => counters.skipped_symlink += 1,
            _ => counters.skipped_unreadable += 1,
        }
        entries.push(Entry {
            json: skipped_json(rel, reason),
            def_names: Vec::new(),
        });
        return;
    }
    // Content gates run before the extension verdict, exactly like the
    // original scan order: a huge or binary `.xyz` reports skipped, not
    // unsupported.
    let mut file = match bound.open_walk_file(read_path) {
        Ok(file) => file,
        Err(_) => {
            counters.skipped_unreadable += 1;
            entries.push(Entry {
                json: skipped_json(rel, "unreadable"),
                def_names: Vec::new(),
            });
            return;
        }
    };
    let too_large = file
        .metadata()
        .map(|m| m.len() > MAX_FILE_BYTES)
        .unwrap_or(false);
    if too_large {
        counters.skipped_large += 1;
        entries.push(Entry {
            json: skipped_json(rel, "too-large"),
            def_names: Vec::new(),
        });
        return;
    }
    let mut bytes = Vec::new();
    use std::io::Read;
    if file
        .by_ref()
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .is_err()
    {
        counters.skipped_unreadable += 1;
        entries.push(Entry {
            json: skipped_json(rel, "unreadable"),
            def_names: Vec::new(),
        });
        return;
    }
    if bytes.len() as u64 > MAX_FILE_BYTES {
        counters.skipped_large += 1;
        entries.push(Entry {
            json: skipped_json(rel, "too-large"),
            def_names: Vec::new(),
        });
        return;
    }
    if bytes.contains(&0) || std::str::from_utf8(&bytes).is_err() {
        counters.skipped_binary += 1;
        entries.push(Entry {
            json: skipped_json(rel, "binary-or-non-utf8"),
            def_names: Vec::new(),
        });
        return;
    }
    match action {
        // Skips returned early above; listed for exhaustiveness only.
        PlanAction::Skip(_) => {}
        PlanAction::Unsupported(reason) => {
            counters.unsupported_total += 1;
            unsupported.push((rel.to_string(), reason.to_string()));
            entries.push(Entry {
                json: unsupported_json(rel, reason),
                def_names: Vec::new(),
            });
        }
        PlanAction::Parse(lang) => {
            let facts = parse_source(*lang, &bytes);
            crate::progress::tick();
            counters.processed += 1;
            counters.definitions += facts.definitions.len();
            counters.imports += facts.imports.len();
            counters.calls += facts.calls.len();
            counters.errors += facts.errors;
            *languages
                .entry(language_name(*lang).to_string())
                .or_insert(0) += 1;
            let def_names: Vec<String> = facts
                .definitions
                .iter()
                .filter_map(|f| f.name.clone())
                .collect();
            entries.push(Entry {
                json: file_facts_json(rel, &facts),
                def_names,
            });
        }
    }
}

fn sorted_entries(
    rd: cap_std::fs::ReadDir,
    skips: &mut DirSkips,
) -> Vec<(OsString, cap_std::fs::FileType)> {
    let mut entries = Vec::new();
    for entry in rd {
        match entry.and_then(|entry| entry.file_type().map(|kind| (entry.file_name(), kind))) {
            Ok(entry) => entries.push(entry),
            Err(_) => skips.unreadable += 1,
        }
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    entries
}

fn walk_plan(
    bound: &BoundRoot,
    dir: &Path,
    prefix: &str,
    rules: &[String],
    plan: &mut Vec<PlannedFile>,
    skips: &mut DirSkips,
) {
    let dir_entries = match bound.entries() {
        Ok(rd) => sorted_entries(rd, skips),
        Err(_) => {
            skips.unreadable += 1;
            return;
        }
    };
    for (raw, file_type) in dir_entries {
        // `raw` opens and joins the real entry; the lossy form only labels it.
        let name = raw.to_string_lossy().replace('\\', "/");
        let rel = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        let full = dir.join(&raw);
        if file_type.is_symlink() {
            plan.push(PlannedFile {
                rel,
                full,
                action: PlanAction::Skip("symlink-not-followed"),
            });
            continue;
        }
        if file_type.is_dir() {
            if name == ".git" || is_ignored(rules, &rel) {
                continue; // default + rule skips: subtrees never entered, uncounted
            }
            match bound.open_child_dir(&raw) {
                Ok(child) => walk_plan(&child, &full, &rel, rules, plan, skips),
                Err(_) => skips.unreadable += 1,
            }
            continue;
        }
        if !file_type.is_file() {
            continue;
        }
        if is_ignored(rules, &rel) {
            plan.push(PlannedFile {
                rel,
                full,
                action: PlanAction::Skip("ignored"),
            });
            continue;
        }
        let action = match classify(Path::new(&rel)) {
            FileKind::Supported(lang) => PlanAction::Parse(lang),
            kind => PlanAction::Unsupported(unsupported_reason(&kind)),
        };
        plan.push(PlannedFile { rel, full, action });
    }
}

fn normalize_rel(raw: &str) -> Result<String, String> {
    if raw.is_empty() {
        return Err("empty --path".to_string());
    }
    let rel = raw.replace('\\', "/");
    let rel = rel.strip_prefix("./").unwrap_or(&rel).to_string();
    if rel.is_empty() || rel == "." || Path::new(&rel).is_absolute() {
        return Err(format!("--path must be a relative file path, got '{raw}'"));
    }
    Ok(rel)
}

/// Scan `root` (already canonical). `name` labels the envelope. Errors only
/// for unusable explicit `--path` values; per-file problems are data.
#[cfg(test)]
fn scan_repo(name: &str, root: &Path, opts: &ScanOptions) -> Result<String, String> {
    let canonical = root
        .canonicalize()
        .map_err(|e| format!("cannot resolve root: {e}"))?;
    scan_registered_repo(name, &canonical, opts)
}

pub(crate) fn scan_registered_repo(
    name: &str,
    root: &Path,
    opts: &ScanOptions,
) -> Result<String, String> {
    let canon_root = root
        .canonicalize()
        .map_err(|e| format!("cannot resolve root: {e}"))?;
    if canon_root != root {
        return Err("registered root moved or retargeted".to_string());
    }
    let bound =
        BoundRoot::open_checked(&canon_root).map_err(|e| format!("cannot open root: {e}"))?;
    let mut entries: Vec<Entry> = Vec::new();
    let mut counters = Counters::default();
    let mut unsupported: Vec<(String, String)> = Vec::new();
    let mut languages: BTreeMap<String, u32> = BTreeMap::new();

    if opts.paths.is_empty() {
        let (plan, skips) = plan_walk_bound(&canon_root, &bound)?;
        counters.skipped_escape += skips.escape;
        counters.skipped_unreadable += skips.unreadable;
        for item in &plan {
            render_planned(
                (&bound, Path::new(&item.rel)),
                &item.rel,
                &item.action,
                &mut entries,
                &mut counters,
                &mut unsupported,
                &mut languages,
            );
        }
    } else {
        for raw in &opts.paths {
            let rel = normalize_rel(raw)?;
            let full = canon_root.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
            let canon = full
                .canonicalize()
                .map_err(|_| format!("--path not found: '{raw}'"))?;
            if !contains(&canon_root, &canon) {
                return Err(format!("--path escapes repository root: '{raw}'"));
            }
            if !canon.is_file() {
                return Err(format!("--path must be a file: '{raw}'"));
            }
            let read_path = canon
                .strip_prefix(&canon_root)
                .map_err(|_| format!("--path escapes repository root: '{raw}'"))?;
            let action = match classify(Path::new(&rel)) {
                FileKind::Supported(lang) => PlanAction::Parse(lang),
                kind => PlanAction::Unsupported(unsupported_reason(&kind)),
            };
            render_planned(
                (&bound, read_path),
                &rel,
                &action,
                &mut entries,
                &mut counters,
                &mut unsupported,
                &mut languages,
            );
        }
    }

    if let Some(substr) = &opts.symbol {
        entries.retain(|entry| {
            entry.json.contains("\"status\":\"skipped\"")
                || entry.json.contains("\"status\":\"unsupported\"")
                || entry.def_names.iter().any(|n| n.contains(substr.as_str()))
        });
    }

    unsupported.sort();
    unsupported.truncate(MAX_UNSUPPORTED_EXAMPLES);
    let unsupported_json: Vec<String> = unsupported
        .iter()
        .map(|(p, r)| format!("{{\"path\":\"{}\",\"reason\":\"{}\"}}", escape(p), r))
        .collect();
    let languages_json: Vec<String> = languages
        .iter()
        .map(|(l, n)| format!("\"{l}\":{n}"))
        .collect();
    let root_s = canon_root.to_string_lossy().to_string();
    let files_json: Vec<String> = entries.into_iter().map(|e| e.json).collect();
    Ok(format!(
        "{{\"repo\":\"{}\",\"root\":\"{}\",\"filter\":{{\"symbol\":{}}},\"policy\":{{\"max_file_bytes\":{},\"follow_symlinks\":false,\"default_skips\":[\".git\"]}},\"files_discovered\":{},\"files\":[{}],\"summary\":{{\"processed\":{},\"definitions\":{},\"imports\":{},\"calls\":{},\"errors\":{},\"skipped_ignored\":{},\"skipped_large\":{},\"skipped_binary\":{},\"skipped_symlink\":{},\"skipped_escape\":{},\"skipped_unreadable\":{},\"unsupported_count\":{},\"unsupported_examples\":[{}],\"languages\":{{{}}}}}}}",
        escape(name),
        escape(&root_s),
        match &opts.symbol {
            Some(s) => format!("\"{}\"", escape(s)),
            None => "null".to_string(),
        },
        MAX_FILE_BYTES,
        counters.discovered,
        files_json.join(","),
        counters.processed,
        counters.definitions,
        counters.imports,
        counters.calls,
        counters.errors,
        counters.skipped_ignored,
        counters.skipped_large,
        counters.skipped_binary,
        counters.skipped_symlink,
        counters.skipped_escape,
        counters.skipped_unreadable,
        counters.unsupported_total,
        unsupported_json.join(","),
        languages_json.join(",")
    ))
}

#[cfg(test)]
mod tests {
    use super::{scan_registered_repo, scan_repo, ScanOptions};

    #[test]
    fn incomplete_walk_is_not_complete_evidence() {
        let complete = super::DirSkips::default();
        assert!(complete.ensure_complete().is_ok());
        let unreadable = super::DirSkips {
            escape: 0,
            unreadable: 1,
        };
        assert!(unreadable.ensure_complete().is_err());
        let escaped = super::DirSkips {
            escape: 1,
            unreadable: 0,
        };
        assert!(escaped.ensure_complete().is_err());
    }
    use crate::testutil::tmpdir;

    /// Why a backslash rule is refused: the walk writes such a name with '/'.
    #[cfg(unix)]
    #[test]
    fn a_directory_named_with_a_backslash_is_excluded_by_its_slash_rule() {
        let dir = tmpdir("scan-backslash-name");
        std::fs::create_dir_all(dir.join("vault\\x")).unwrap();
        std::fs::write(dir.join("vault\\x/s.py"), "x = 1\n").unwrap();
        assert!(!dir.join("vault").exists(), "control: one directory");
        let walked = || {
            let (plan, _) = super::plan_walk(&dir).unwrap();
            plan.iter().any(|file| file.rel == "vault/x/s.py")
        };
        assert!(walked(), "control: in the walk without the rule");
        std::fs::write(dir.join(".riltraignore"), "vault/x/\n").unwrap();
        assert!(!walked());
    }

    fn no_filter() -> ScanOptions {
        ScanOptions {
            paths: Vec::new(),
            symbol: None,
        }
    }

    #[test]
    fn registered_scan_requires_the_recorded_canonical_root() {
        let parent = tmpdir("scan-registered-root");
        let root = parent.join("real");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("file.py"), b"def example(): pass\n").unwrap();
        let alias = parent.join("alias");
        assert!(
            crate::testutil::link_dir(&root, &alias),
            "directory link fixture unavailable"
        );
        let canonical = root.canonicalize().unwrap();
        assert!(scan_registered_repo("r", &canonical, &no_filter())
            .unwrap()
            .contains("\"processed\":1"));
        assert!(scan_registered_repo("r", &alias, &no_filter()).is_err());
        #[cfg(windows)]
        std::fs::remove_dir(&alias).unwrap();
        #[cfg(unix)]
        std::fs::remove_file(&alias).unwrap();
        assert!(parent
            .canonicalize()
            .unwrap()
            .starts_with(std::env::temp_dir().canonicalize().unwrap()));
        std::fs::remove_dir_all(parent).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn scan_handles_existing_reserved_windows_names() {
        let dir = tmpdir("scan-reserved").canonicalize().unwrap();
        std::fs::create_dir(dir.join("con")).unwrap();
        std::fs::write(dir.join("con/nul.py"), b"def example(): pass\n").unwrap();
        let result = scan_repo("t", &dir, &no_filter()).unwrap();
        assert!(result.contains("\"path\":\"con/nul.py\""), "{result}");
        assert!(result.contains("\"processed\":1"), "{result}");
        assert!(dir.starts_with(std::env::temp_dir().canonicalize().unwrap()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn walk_skips_internal_directory_link() {
        let dir = tmpdir("scan-internal-dir-link");
        let target = dir.join("actual");
        std::fs::create_dir(&target).unwrap();
        std::fs::write(target.join("entry.py"), b"def example(): pass\n").unwrap();
        let link = dir.join("linked");
        assert!(
            crate::testutil::link_dir(&target, &link),
            "directory link fixture unavailable"
        );
        let (plan, _) = super::plan_walk(&dir).unwrap();
        assert!(plan.iter().any(|item| item.rel == "actual/entry.py"
            && matches!(item.action, super::PlanAction::Parse(_))));
        assert!(plan.iter().any(|item| item.rel == "linked"
            && item.action == super::PlanAction::Skip("symlink-not-followed")));
        assert!(!plan.iter().any(|item| item.rel.starts_with("linked/")));
        assert!(dir
            .canonicalize()
            .unwrap()
            .starts_with(std::env::temp_dir().canonicalize().unwrap()));
        #[cfg(windows)]
        std::fs::remove_dir(&link).unwrap();
        #[cfg(unix)]
        std::fs::remove_file(&link).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A directory whose real name holds a backslash must still be opened by
    /// that real name; only its label is normalized. Otherwise the walk counts
    /// it unreadable and freshness is stuck at `content-unverifiable`.
    #[cfg(unix)]
    #[test]
    fn walk_opens_directory_names_with_backslash() {
        let dir = tmpdir("scan-backslash-dir");
        let odd = dir.join("a\\b");
        std::fs::create_dir(&odd).unwrap();
        std::fs::write(odd.join("x.py"), b"def example(): pass\n").unwrap();
        let (plan, skips) = super::plan_walk(&dir).unwrap();
        assert!(skips.ensure_complete().is_ok(), "walk counted a skip");
        // The walk canonicalizes the root (macOS `/var` is a symlink), so compare
        // only the tail: the real directory name must survive in the full path.
        let real_tail = std::path::Path::new("a\\b").join("x.py");
        assert!(plan
            .iter()
            .any(|item| item.rel == "a/b/x.py" && item.full.ends_with(&real_tail)));
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn write_tree() -> std::path::PathBuf {
        let dir = tmpdir("scan-tree");
        std::fs::create_dir_all(dir.join(".git").join("objects")).unwrap();
        std::fs::write(dir.join(".git").join("HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(dir.join("a.py"), b"def f():\n    return g()\n").unwrap();
        std::fs::write(dir.join("b.xyz"), b"nope").unwrap();
        std::fs::write(dir.join("big.py"), vec![b'x'; 1024 * 1024 + 1]).unwrap();
        std::fs::write(dir.join("bin.py"), b"\x00\x01\x02").unwrap();
        dir
    }

    #[test]
    fn applies_policy_skips_and_counts() {
        let dir = write_tree();
        let json = scan_repo("t", &dir, &no_filter()).unwrap();
        assert!(json.contains("\"files_discovered\":4"), "got: {json}");
        assert!(json.contains("\"processed\":1"));
        assert!(json.contains("\"skipped_large\":1"));
        assert!(json.contains("\"skipped_binary\":1"));
        assert!(json.contains("\"unsupported_count\":1"));
        assert!(json.contains("\"languages\":{\"python\":1}"));
        assert!(!json.contains(".git/"), ".git must never be entered");
    }

    #[test]
    fn skips_symlinks_without_following() {
        let dir = tmpdir("scan-link");
        let outside = tmpdir("scan-link-out");
        std::fs::write(outside.join("s.py"), b"def h():\n    pass\n").unwrap();
        std::fs::write(dir.join("a.py"), b"def f():\n    pass\n").unwrap();
        let link = dir.join("evil.py");
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(outside.join("s.py"), &link).is_ok();
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_file(outside.join("s.py"), &link).is_ok();
        if !made {
            return;
        }
        let json = scan_repo("t", &dir, &no_filter()).unwrap();
        assert!(json.contains("\"skipped_symlink\":1"), "got: {json}");
        assert!(!json.contains("def h"), "linked content must not leak in");
    }

    #[test]
    fn rejects_escaping_and_missing_paths() {
        let dir = tmpdir("scan-paths");
        std::fs::write(dir.join("a.py"), b"x = 1\n").unwrap();
        let opts = ScanOptions {
            paths: vec!["../evil.py".to_string()],
            symbol: None,
        };
        assert!(scan_repo("t", &dir, &opts).is_err());
        let opts = ScanOptions {
            paths: vec!["missing.py".to_string()],
            symbol: None,
        };
        assert!(scan_repo("t", &dir, &opts).is_err());
        let opts = ScanOptions {
            paths: vec![".".to_string()],
            symbol: None,
        };
        assert!(scan_repo("t", &dir, &opts).is_err());
    }

    #[test]
    fn symbol_filter_keeps_matching_definitions() {
        let dir = tmpdir("scan-symbol");
        std::fs::write(dir.join("a.py"), b"def alpha():\n    pass\n").unwrap();
        std::fs::write(dir.join("b.py"), b"def beta():\n    pass\n").unwrap();
        let opts = ScanOptions {
            paths: Vec::new(),
            symbol: Some("alpha".to_string()),
        };
        let json = scan_repo("t", &dir, &opts).unwrap();
        assert!(json.contains("\"name\":\"alpha\""), "got: {json}");
        assert!(!json.contains("\"name\":\"beta\""), "got: {json}");
    }

    #[test]
    fn full_output_is_byte_deterministic() {
        let dir = write_tree();
        let a = scan_repo("t", &dir, &no_filter()).unwrap();
        let b = scan_repo("t", &dir, &no_filter()).unwrap();
        assert_eq!(a, b);
    }
}
