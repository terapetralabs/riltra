// SPDX-License-Identifier: Apache-2.0
//! `.riltraignore`: line-based exact/prefix matching. `#` comments and blanks
//! skipped; `!` negations unsupported by design (reported, never matched).

use std::path::Path;

use crate::json;
use crate::paths::{contains, BoundRoot};
use crate::scan::MAX_FILE_BYTES;

/// Every `IgnoreInfo::problem` starts with this.
pub(crate) const PROBLEM_PREFIX: &str = "'.riltraignore' cannot be applied: ";

#[derive(Debug, Clone, PartialEq)]
pub struct IgnoreInfo {
    pub file_present: bool,
    pub rules: u32,
    pub problem: Option<String>,
    pub unmatched: Vec<usize>,
}

pub fn load_rules(root: &Path) -> (Vec<String>, IgnoreInfo) {
    let canonical_root = match root.canonicalize() {
        Ok(root) => root,
        Err(_) => return absent(),
    };
    match BoundRoot::open_checked(&canonical_root) {
        Ok(bound) => load_rules_bound(&canonical_root, &bound),
        Err(_) => absent(),
    }
}

fn absent<T>() -> (Vec<T>, IgnoreInfo) {
    (
        Vec::new(),
        IgnoreInfo {
            file_present: false,
            rules: 0,
            problem: None,
            unmatched: Vec::new(),
        },
    )
}

/// One text for "outside" and "missing", so it does not tell whether an outside
/// file exists.
const LINK_OUT: &str = "it is a link that leads outside the repository or to a missing file. Replace it with a regular file and run the command again";

/// The file is there but cannot be applied.
fn refused<T>(why: &str) -> (Vec<T>, IgnoreInfo) {
    let info = IgnoreInfo {
        file_present: true,
        rules: 0,
        problem: Some(format!("{PROBLEM_PREFIX}{why}")),
        unmatched: Vec::new(),
    };
    (Vec::new(), info)
}

/// Names the error kind only, never a path.
fn cannot_be_read(e: &std::io::Error) -> String {
    format!(
        "it cannot be read ({}). Make it a regular file that you can read and run the command again",
        e.kind()
    )
}

pub(crate) fn load_rules_bound(root: &Path, bound: &BoundRoot) -> (Vec<String>, IgnoreInfo) {
    let (lines, info) = load_lines_bound(root, bound);
    (lines.into_iter().map(|(_, rule)| rule).collect(), info)
}

fn load_lines_bound(root: &Path, bound: &BoundRoot) -> (Vec<(usize, String)>, IgnoreInfo) {
    // No `absent()` below may stand for a file that is there: its rules would be
    // dropped without a word. Without a root there is also no walk.
    let canon_root = match root.canonicalize() {
        Ok(c) => c,
        Err(_) => return absent(),
    };
    // Never follow the ignore file outside the root it belongs to (symlink or
    // junction): resolve it once and require containment.
    let path = root.join(".riltraignore");
    let canon_file = match path.canonicalize() {
        Ok(c) if contains(&canon_root, &c) => c,
        Ok(_) => return refused(LINK_OUT),
        // Nothing by that name, or a link whose target is missing.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return match path.symlink_metadata() {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => absent(),
                Err(e) => refused(&cannot_be_read(&e)),
                Ok(_) => refused(LINK_OUT),
            }
        }
        // Denied access fails here too; it must not pass for "no file".
        Err(e) => return refused(&cannot_be_read(&e)),
    };
    let relative = match canon_file.strip_prefix(&canon_root) {
        Ok(path) => path,
        Err(_) => return refused(LINK_OUT),
    };
    // A file that is there but cannot be applied must refuse, never be dropped:
    // its rules keep paths out of the index.
    let text = match read_text(bound, relative) {
        Ok(text) => text,
        Err(why) => return refused(&why),
    };
    let mut rules = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let rule = line.trim();
        if rule.is_empty() || rule.starts_with('#') || rule.starts_with('!') {
            continue;
        }
        let rule = rule.strip_prefix("./").unwrap_or(rule);
        // A walked path never starts with '/' and never holds a backslash,
        // because the walk writes it as '/'.
        if rule.starts_with('/') {
            return refused(&format!(
                "line {} starts with '/'. Write the path from the repository root without it, for example 'gen/', and run the command again",
                index + 1
            ));
        }
        if rule.contains('\\') {
            return refused(&format!(
                "line {} contains a backslash. Write '/' between folder names and no escape characters, for example 'src/gen/' or 'my dir/', and run the command again",
                index + 1
            ));
        }
        if rule.contains(['*', '?']) {
            return refused(&format!(
                "line {} contains '*' or '?', and wildcards are not supported. List each file or folder by its path from the repository root, for example 'src/gen/', and run the command again",
                index + 1
            ));
        }
        let path = rule.strip_suffix('/').unwrap_or(rule);
        if path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
        {
            return refused(&format!(
                "line {} contains an empty, '.' or '..' part. Write the plain path from the repository root, for example 'src/gen/', and run the command again",
                index + 1
            ));
        }
        rules.push((index + 1, rule.to_string()));
    }
    let count = rules.len() as u32;
    (
        rules,
        IgnoreInfo {
            file_present: true,
            rules: count,
            problem: None,
            unmatched: Vec::new(),
        },
    )
}

/// The file's text, or why it cannot be applied. No path in the reason.
fn read_text(bound: &BoundRoot, relative: &Path) -> Result<String, String> {
    use std::io::Read;

    let mut bytes = Vec::new();
    bound
        .open_file(relative)
        .and_then(|file| file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|e| cannot_be_read(&e))?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(format!(
            "it is larger than {MAX_FILE_BYTES} bytes. Shorten it, for example with directory rules such as 'gen/', and run the command again"
        ));
    }
    // NUL is never part of a path: it means UTF-32, or UTF-16 without its mark.
    decode(&bytes).filter(|t| !t.contains('\0')).ok_or_else(|| {
        "it is not UTF-8 or UTF-16 text, or it contains a NUL character. Save it as plain UTF-8 text and run the command again"
            .to_string()
    })
}

/// UTF-8 with or without a byte-order mark, or UTF-16 with one.
fn decode(bytes: &[u8]) -> Option<String> {
    match bytes {
        [0xff, 0xfe, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => utf16(rest, u16::from_be_bytes),
        _ => {
            let rest = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
            String::from_utf8(rest.to_vec()).ok()
        }
    }
}

fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> Option<String> {
    let (pairs, odd) = bytes.as_chunks::<2>();
    if !odd.is_empty() {
        return None;
    }
    let units: Vec<u16> = pairs.iter().map(|&pair| unit(pair)).collect();
    String::from_utf16(&units).ok()
}

/// Exact match, or dir-prefix match for rules ending in `/`.
/// Matching is path-component aware via the required `/` boundary.
pub fn is_ignored(rules: &[String], rel: &str) -> bool {
    let rel = rel.strip_prefix("./").unwrap_or(rel);
    rules.iter().any(|rule| {
        if let Some(dir) = rule.strip_suffix('/') {
            *rel == *dir || rel.starts_with(&format!("{dir}/"))
        } else {
            rel == *rule
        }
    })
}

/// Inspect a canonical root already resolved by the caller.
pub fn inspect(root: &Path) -> IgnoreInfo {
    let Ok(bound) = BoundRoot::open_checked(root) else {
        return absent::<String>().1;
    };
    let (mut rules, mut info) = load_lines_bound(root, &bound);
    rules.sort_by(|a, b| a.1.cmp(&b.1));
    let mut cache = std::collections::HashMap::new();
    let mut ancestors = Vec::new();
    for (line, rule) in rules {
        if !possibly_matches(
            &bound,
            rule.trim_end_matches('/'),
            &mut cache,
            &mut ancestors,
        ) {
            info.unmatched.push(line);
        }
    }
    info.unmatched.sort_unstable();
    info
}

// A failed listing or entry classification is not proof of absence.
type Listing = Option<(
    std::collections::HashMap<String, Option<(std::ffi::OsString, bool, bool)>>,
    Vec<String>,
)>;

#[cfg(test)]
thread_local! { static DIAGNOSTIC_OPENS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

fn possibly_matches(
    root: &BoundRoot,
    rule: &str,
    cache: &mut std::collections::HashMap<std::path::PathBuf, Listing>,
    ancestors: &mut Vec<(std::ffi::OsString, BoundRoot)>,
) -> bool {
    let mut path = std::path::PathBuf::new();
    let mut remaining = rule;
    loop {
        let (part, rest) = remaining
            .split_once('/')
            .map_or((remaining, None), |(a, b)| (a, Some(b)));
        let listing = cache.entry(path.clone()).or_insert_with(|| {
            let components: Vec<_> = path.components().map(|part| part.as_os_str()).collect();
            let shared = ancestors
                .iter()
                .zip(&components)
                .take_while(|((name, _), component)| name == **component)
                .count();
            ancestors.truncate(shared);
            for component in &components[shared..] {
                #[cfg(test)]
                DIAGNOSTIC_OPENS.with(|count| count.set(count.get() + 1));
                let dir = ancestors.last().map_or(root, |(_, dir)| dir);
                let next = dir.open_child_dir(component).ok()?;
                ancestors.push((component.to_os_string(), next));
            }
            let dir = ancestors.last().map_or(root, |(_, dir)| dir);
            let mut names = std::collections::HashMap::new();
            let mut ambiguous = Vec::new();
            for entry in dir.entries().ok()? {
                let entry = entry.ok()?;
                let name = entry.file_name();
                let normalized = name.to_string_lossy().replace('\\', "/");
                if normalized.contains('/') {
                    ambiguous.push(normalized);
                    continue;
                }
                let kind = entry.file_type().ok()?;
                let item = Some((name, kind.is_dir(), kind.is_symlink()));
                names
                    .entry(normalized)
                    .and_modify(|old| *old = None)
                    .or_insert(item);
            }
            Some((names, ambiguous))
        });
        let Some((names, ambiguous)) = listing else {
            return true;
        };
        if ambiguous.iter().any(|name| {
            name == remaining
                || name.starts_with(&format!("{remaining}/"))
                || remaining.starts_with(&format!("{name}/"))
        }) {
            return true;
        }
        let Some(entry) = names.get(part) else {
            return false;
        };
        let Some((name, is_dir, is_link)) = entry else {
            return true;
        };
        let Some(rest) = rest else { return true };
        if *is_link {
            return true;
        }
        if !is_dir {
            return false;
        }
        path.push(name);
        remaining = rest;
    }
}

pub fn unmatched_note(info: &IgnoreInfo) -> Option<String> {
    if info.unmatched.is_empty() {
        return None;
    }
    let mut lines = info
        .unmatched
        .iter()
        .take(20)
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    if info.unmatched.len() > 20 {
        lines.push_str(", ...");
    }
    Some(format!("{} rule(s) in '.riltraignore' match no file or folder (line {}). Check the spelling and the upper and lower case", info.unmatched.len(), lines))
}

pub fn ignore_json(info: &IgnoreInfo) -> String {
    let problem = info
        .problem
        .as_ref()
        .map(|p| format!(",\"problem\":\"{}\"", json::escape(p)))
        .unwrap_or_default();
    let unmatched = if info.unmatched.is_empty() {
        String::new()
    } else {
        let lines = info
            .unmatched
            .iter()
            .take(20)
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(",");
        format!(
            ",\"unmatched\":{},\"unmatched_lines\":[{lines}]",
            info.unmatched.len()
        )
    };
    format!(
        "{{\"file\":{},\"rules\":{}{unmatched}{problem}}}",
        info.file_present, info.rules
    )
}

#[cfg(test)]
mod tests {
    use super::{ignore_json, is_ignored, load_rules};
    use crate::testutil::tmpdir;

    #[test]
    fn inspect_reuses_directory_listings_for_rules_with_shared_parent() {
        let dir = tmpdir("ignore-shared-parent");
        std::fs::create_dir(dir.join("parent")).unwrap();
        let rules = (0..100)
            .map(|n| format!("parent/missing{n}/\n"))
            .collect::<String>();
        std::fs::write(dir.join(".riltraignore"), rules).unwrap();
        super::DIAGNOSTIC_OPENS.with(|count| count.set(0));
        let result = super::inspect(&dir.canonicalize().unwrap());
        assert_eq!(result.unmatched.len(), 100);
        super::DIAGNOSTIC_OPENS.with(|count| assert_eq!(count.get(), 1));
    }

    #[test]
    fn inspect_reuses_ancestors_for_distinct_sibling_parents() {
        let dir = tmpdir("ignore-sibling-parents");
        let mut rules = String::new();
        for n in (0..20).rev() {
            std::fs::create_dir_all(dir.join(format!("parent/child{n:02}"))).unwrap();
            rules.push_str(&format!("parent/child{n:02}/missing/\n"));
        }
        std::fs::write(dir.join(".riltraignore"), rules).unwrap();
        super::DIAGNOSTIC_OPENS.with(|count| count.set(0));
        let result = super::inspect(&dir.canonicalize().unwrap());
        assert_eq!(result.unmatched, (1..=20).collect::<Vec<_>>());
        super::DIAGNOSTIC_OPENS.with(|count| assert_eq!(count.get(), 21));
    }

    #[test]
    fn inspect_lists_only_rules_that_name_nothing() {
        let dir = tmpdir("ignore-inspect");
        for path in ["private", "gen/a", ".git", "app/[id]"] {
            std::fs::create_dir_all(dir.join(path)).unwrap();
        }
        std::fs::write(dir.join(".riltraignore"), "# c\nprivate/\nPrivate/\nnode_modules/\ngen/\ngen/a/\n.git/\napp/[id]/\nprivate/ # note\n").unwrap();
        assert_eq!(
            super::inspect(&dir.canonicalize().unwrap()).unmatched,
            vec![3, 4, 9]
        );
    }

    #[test]
    fn inspect_reports_at_most_twenty_lines() {
        let dir = tmpdir("ignore-many");
        let rules = (1..=25)
            .map(|n| format!("missing{n}/\n"))
            .collect::<String>();
        std::fs::write(dir.join(".riltraignore"), rules).unwrap();
        let info = super::inspect(&dir.canonicalize().unwrap());
        assert_eq!(info.unmatched.len(), 25);
        assert_eq!(ignore_json(&info), "{\"file\":true,\"rules\":25,\"unmatched\":25,\"unmatched_lines\":[1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20]}");
        assert!(super::unmatched_note(&info)
            .unwrap()
            .contains("20, ...). Check the spelling"));
        std::fs::write(dir.join(".riltraignore"), "present/\n").unwrap();
        std::fs::write(dir.join("present"), "").unwrap();
        let info = super::inspect(&dir.canonicalize().unwrap());
        assert_eq!(ignore_json(&info), "{\"file\":true,\"rules\":1}");
        assert_eq!(super::unmatched_note(&info), None);
    }

    #[test]
    fn inspect_treats_link_in_rule_as_unknown() {
        let dir = tmpdir("ignore-inspect-link");
        let target = dir.join("target");
        std::fs::create_dir(&target).unwrap();
        link_dir(&target, &dir.join("link"));
        std::fs::write(dir.join(".riltraignore"), "link/missing/\n").unwrap();
        assert!(super::inspect(&dir.canonicalize().unwrap())
            .unmatched
            .is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn inspect_does_not_claim_absence_for_normalized_or_lossy_names() {
        use std::os::unix::ffi::OsStringExt;
        let dir = tmpdir("ignore-ambiguous");
        std::fs::write(dir.join("a\\b"), "").unwrap();
        std::fs::write(dir.join(".riltraignore"), "a/b\nmissing\n").unwrap();
        assert_eq!(
            super::inspect(&dir.canonicalize().unwrap()).unmatched,
            vec![2]
        );
        let other = tmpdir("ignore-lossy");
        std::fs::write(other.join(std::ffi::OsString::from_vec(vec![0xff])), "").unwrap();
        std::fs::write(other.join(".riltraignore"), "missing\n").unwrap();
        assert_eq!(
            super::inspect(&other.canonicalize().unwrap()).unmatched,
            vec![1]
        );
    }

    #[test]
    fn matches_exact_and_dir_prefix_only() {
        let rules = vec!["target".to_string(), "build/".to_string()];
        assert!(is_ignored(&rules, "target"));
        assert!(is_ignored(&rules, "build/out.o"));
        assert!(!is_ignored(&rules, "targets"));
        assert!(!is_ignored(&rules, "src/build/x"));
        assert!(!is_ignored(&rules, "other"));
    }

    #[test]
    fn loads_file_skipping_comments_and_blanks() {
        let dir = tmpdir("ignore-load");
        std::fs::write(dir.join(".riltraignore"), "# c\n\ntarget\n./gen/\n").unwrap();
        let (rules, info) = load_rules(&dir);
        assert!(info.file_present);
        assert_eq!(info.rules, 2);
        assert!(is_ignored(&rules, "gen/a"));
    }

    fn load_bytes(tag: &str, bytes: &[u8]) -> (Vec<String>, super::IgnoreInfo) {
        let dir = tmpdir(tag);
        std::fs::write(dir.join(".riltraignore"), bytes).unwrap();
        load_rules(&dir)
    }

    #[test]
    fn bom_and_utf16_files_apply_their_rules() {
        let text = "vaultdir/\n";
        let utf8 = [b"\xef\xbb\xbf".as_slice(), text.as_bytes()].concat();
        let mut le = vec![0xff, 0xfe];
        le.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        let mut be = vec![0xfe, 0xff];
        be.extend(text.encode_utf16().flat_map(u16::to_be_bytes));
        for (tag, bytes) in [("ignore-bom8", utf8), ("ignore-le", le), ("ignore-be", be)] {
            let (rules, info) = load_bytes(tag, &bytes);
            assert!(is_ignored(&rules, "vaultdir/s.py"), "{tag}: {rules:?}");
            assert_eq!(info.rules, 1, "{tag}");
            assert_eq!(info.problem, None, "{tag}");
        }
    }

    fn assert_problem(tag: &str, bytes: &[u8], words: &str) {
        let (rules, info) = load_bytes(tag, bytes);
        assert!(info.file_present, "{tag}: not absent");
        assert_eq!(info.rules, 0, "{tag}");
        assert!(rules.is_empty(), "{tag}");
        let problem = info.problem.clone().unwrap_or_default();
        assert!(problem.contains(words), "{tag}: {problem:?}");
        assert!(
            ignore_json(&info).starts_with("{\"file\":true,\"rules\":0,\"problem\":\""),
            "{tag}: {}",
            ignore_json(&info)
        );
    }

    #[test]
    fn undecodable_file_is_a_problem_not_absent() {
        assert_problem(
            "ignore-latin1",
            b"# caf\xe9\nvaultdir/\n",
            "or it contains a NUL character. Save it as plain UTF-8 text",
        );
        // UTF-16 without a byte-order mark is valid UTF-8 full of NULs.
        assert_problem(
            "ignore-nul",
            b"v\0/\0\n\0",
            "or it contains a NUL character. Save it as plain UTF-8 text",
        );
    }

    #[test]
    fn odd_length_utf16_is_a_problem() {
        assert_problem(
            "ignore-odd",
            b"\xff\xfev\0x",
            "or it contains a NUL character. Save it as plain UTF-8 text",
        );
    }

    #[test]
    fn oversized_file_is_a_problem() {
        let big = vec![b'a'; crate::scan::MAX_FILE_BYTES as usize + 1];
        assert_problem("ignore-big", &big, "larger than 1048576 bytes");
    }

    #[test]
    fn unreadable_ignore_path_is_a_problem() {
        // A directory under that name exists but cannot be read, on every OS.
        let dir = tmpdir("ignore-dir");
        std::fs::create_dir(dir.join(".riltraignore")).unwrap();
        let (_, info) = load_rules(&dir);
        let problem = info.problem.unwrap_or_default();
        assert!(info.file_present);
        assert!(problem.contains("cannot be read ("), "{problem:?}");
        assert!(
            problem.contains("Make it a regular file that you can read"),
            "{problem:?}"
        );
        assert!(!problem.contains("ignore-dir"), "no path: {problem}");
    }

    #[test]
    fn a_file_that_cannot_be_resolved_for_lack_of_access_is_a_problem() {
        let dir = tmpdir("ignore-denied");
        let file = dir.join(".riltraignore");
        #[cfg(windows)]
        let icacls = |args: &[&str]| {
            let done = std::process::Command::new("icacls")
                .arg(&file)
                .args(args)
                .output()
                .expect("run icacls");
            assert!(done.status.success(), "icacls {args:?}");
        };
        #[cfg(windows)]
        {
            std::fs::write(&file, "vaultdir/\n").unwrap();
            icacls(&["/deny", "*S-1-1-0:(R)"]);
        }
        // A link into a directory without search permission.
        #[cfg(unix)]
        let locked = {
            use std::os::unix::fs::PermissionsExt;
            let locked = dir.join("locked");
            std::fs::create_dir(&locked).unwrap();
            std::fs::write(locked.join("rules"), "vaultdir/\n").unwrap();
            std::os::unix::fs::symlink(locked.join("rules"), &file).unwrap();
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
            locked
        };
        let denied = std::fs::File::open(&file).is_err();
        let (_, info) = load_rules(&dir);
        // Restore before asserting, so the directory can be removed.
        #[cfg(windows)]
        icacls(&["/reset"]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        if !denied {
            return; // A privileged user (root) is not refused.
        }
        assert!(info.file_present, "not absent");
        let problem = info.problem.unwrap_or_default();
        assert!(problem.contains("cannot be read ("), "{problem:?}");
        assert!(!problem.contains("ignore-denied"), "no path: {problem}");
    }

    #[test]
    fn a_rule_that_starts_with_a_slash_is_a_problem() {
        for (tag, text, line) in [
            ("ignore-slash", "# c\n\n/vaultdir/\n", 3),
            ("ignore-dot-slash", ".//vaultdir/\n", 1),
            ("ignore-lone-slash", "/\n", 1),
            ("ignore-first-bad", "gen/\n/a\n/b\n", 2),
        ] {
            let words = format!("'.riltraignore' cannot be applied: line {line} starts with '/'. Write the path from the repository root without it, for example 'gen/', and run the command again");
            assert_problem(tag, text.as_bytes(), &words);
        }
    }

    #[test]
    fn a_backslash_rule_is_a_problem() {
        assert_problem(
            "ignore-backslash",
            b"vaultdir\\\n",
            "'.riltraignore' cannot be applied: line 1 contains a backslash. Write '/' between folder names and no escape characters, for example 'src/gen/' or 'my dir/', and run the command again",
        );
    }

    #[test]
    fn comments_and_negations_may_hold_any_text() {
        let (rules, info) = load_bytes(
            "ignore-comment-text",
            b"# /x\n!/y\n# a\\ b\n# *.env\n!*.env\ngen/\n",
        );
        assert_eq!(rules, vec!["gen/".to_string()]);
        assert_eq!(info.problem, None);
    }

    #[test]
    fn a_wildcard_rule_is_a_problem() {
        for text in ["*.env\n", "priv*/\n", "**/secret.env\n", "sec?et.env\n"] {
            assert_problem(
                "ignore-wildcard",
                text.as_bytes(),
                "line 1 contains '*' or '?', and wildcards are not supported",
            );
        }
    }

    #[test]
    fn a_rule_with_an_empty_or_dot_part_is_a_problem() {
        for text in [
            "gen//\n",
            "a/../gen/\n",
            "gen/./a.py\n",
            "./\n",
            ".\n",
            "..\n",
        ] {
            assert_problem(
                "ignore-dot-part",
                text.as_bytes(),
                "line 1 contains an empty, '.' or '..' part",
            );
        }
    }

    #[test]
    fn brackets_spaces_and_dotted_names_stay_valid_rules() {
        let (rules, info) = load_bytes("ignore-valid", b"app/[id]/\nmy dir/\n.env\n..a/\na...b\n");
        assert_eq!(info.problem, None);
        assert_eq!(rules, ["app/[id]/", "my dir/", ".env", "..a/", "a...b"]);
    }

    #[test]
    fn missing_file_reports_absent_with_zero_rules() {
        let dir = tmpdir("ignore-missing");
        let (rules, info) = load_rules(&dir);
        assert!(!info.file_present);
        assert_eq!(info.rules, 0);
        assert!(rules.is_empty());
        assert_eq!(ignore_json(&info), "{\"file\":false,\"rules\":0}");
    }

    #[test]
    fn ignore_symlink_outside_root_is_refused_not_followed() {
        let dir = tmpdir("ignore-outside");
        let outside = tmpdir("ignore-outside-target");
        std::fs::write(outside.join("rules.txt"), "secret-rule\n").unwrap();
        let link = dir.join(".riltraignore");
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(outside.join("rules.txt"), &link).is_ok();
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_file(outside.join("rules.txt"), &link).is_ok();
        if !made {
            return; // Privilege skip on Windows; unix runs unprivileged (see CI).
        }
        assert_link_refused(&dir);
    }

    #[test]
    fn ignore_symlink_retarget_outside_is_refused_not_followed() {
        let dir = tmpdir("ignore-retarget");
        let outside = tmpdir("ignore-retarget-target");
        let inside = dir.join("real-rules");
        std::fs::write(&inside, "aaa\n").unwrap();
        std::fs::write(outside.join("evil-rules"), "e1\ne2\ne3\ne4\ne5\n").unwrap();
        let link = dir.join(".riltraignore");
        #[cfg(unix)]
        let mut made = std::os::unix::fs::symlink(&inside, &link).is_ok();
        #[cfg(windows)]
        let mut made = std::os::windows::fs::symlink_file(&inside, &link).is_ok();
        if !made {
            return; // Privilege skip on Windows; unix runs unprivileged (see CI).
        }
        let (rules, info) = load_rules(&dir);
        assert!(
            info.file_present && info.rules == 1,
            "inside target must be honored"
        );
        assert_eq!(rules, vec!["aaa".to_string()]);
        std::fs::remove_file(&link).unwrap();
        #[cfg(unix)]
        {
            made = std::os::unix::fs::symlink(outside.join("evil-rules"), &link).is_ok();
        }
        #[cfg(windows)]
        {
            made = std::os::windows::fs::symlink_file(outside.join("evil-rules"), &link).is_ok();
        }
        assert!(
            made,
            "retarget link creation must succeed where the first one did"
        );
        assert_link_refused(&dir);
    }

    const LINK_PROBLEM: &str = "'.riltraignore' cannot be applied: it is a link that leads outside the repository or to a missing file. Replace it with a regular file and run the command again";

    /// The exact text, and no rule: nothing behind the link was read or named.
    fn assert_link_refused(dir: &std::path::Path) {
        let (rules, info) = load_rules(dir);
        assert!(info.file_present, "not absent");
        assert!(rules.is_empty(), "{rules:?}");
        assert_eq!(info.rules, 0);
        assert_eq!(info.problem.as_deref(), Some(LINK_PROBLEM));
    }

    /// A directory link: a junction on Windows (no elevation, so a failure is a
    /// real failure), a symlink elsewhere.
    fn link_dir(target: &std::path::Path, link: &std::path::Path) {
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, link).expect("symlink");
        #[cfg(windows)]
        {
            let made = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(link)
                .arg(target)
                .output()
                .expect("run mklink");
            assert!(made.status.success(), "mklink /J: {made:?}");
        }
    }

    #[test]
    fn ignore_directory_link_outside_root_is_refused() {
        let dir = tmpdir("ignore-junction");
        let outside = tmpdir("ignore-junction-target");
        std::fs::write(outside.join("rules.txt"), "secret-rule\n").unwrap();
        link_dir(&outside, &dir.join(".riltraignore"));
        assert_link_refused(&dir);
    }

    #[test]
    fn dangling_ignore_link_is_refused() {
        let dir = tmpdir("ignore-dangling");
        let target = dir.join("gone");
        std::fs::create_dir(&target).unwrap();
        link_dir(&target, &dir.join(".riltraignore"));
        std::fs::remove_dir(&target).unwrap();
        assert_link_refused(&dir);
    }

    #[test]
    fn ignore_hardlink_inside_is_read_not_falsely_rejected() {
        // A hardlink is the same file under an inside name: contained, so its
        // rules apply. Needs no privilege on any OS (fails loudly otherwise).
        let dir = tmpdir("ignore-hardlink");
        let outside = tmpdir("ignore-hardlink-target");
        std::fs::write(outside.join("rules.txt"), "hh\n").unwrap();
        std::fs::hard_link(outside.join("rules.txt"), dir.join(".riltraignore"))
            .expect("hardlink creation");
        let (rules, info) = load_rules(&dir);
        assert!(info.file_present);
        assert!(is_ignored(&rules, "hh"));
    }
}
