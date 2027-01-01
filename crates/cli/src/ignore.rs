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

fn absent() -> (Vec<String>, IgnoreInfo) {
    (
        Vec::new(),
        IgnoreInfo {
            file_present: false,
            rules: 0,
            problem: None,
        },
    )
}

/// The file is there but cannot be applied.
fn refused(why: &str) -> (Vec<String>, IgnoreInfo) {
    let info = IgnoreInfo {
        file_present: true,
        rules: 0,
        problem: Some(format!("{PROBLEM_PREFIX}{why}")),
    };
    (Vec::new(), info)
}

/// Names the error kind only, never a path.
fn cannot_be_read(e: &std::io::Error) -> String {
    format!(
        "it cannot be read ({}). Fix its permissions and run the command again",
        e.kind()
    )
}

pub(crate) fn load_rules_bound(root: &Path, bound: &BoundRoot) -> (Vec<String>, IgnoreInfo) {
    // Never follow the ignore file outside the root it belongs to: resolve it
    // once and require containment (symlink/junction retarget). An escaped
    // ignore file reads as absent — conservative, no ignores applied.
    let canon_root = match root.canonicalize() {
        Ok(c) => c,
        Err(_) => return absent(),
    };
    let canon_file = match root.join(".riltraignore").canonicalize() {
        Ok(c) if contains(&canon_root, &c) => c,
        Ok(_) => return absent(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return absent(),
        // Denied access fails here too; it must not pass for "no file".
        Err(e) => return refused(&cannot_be_read(&e)),
    };
    let relative = match canon_file.strip_prefix(&canon_root) {
        Ok(path) => path,
        Err(_) => return absent(),
    };
    // A file that is there but cannot be applied must refuse, never be dropped:
    // its rules keep paths out of the index.
    let text = match read_text(bound, relative) {
        Ok(text) => text,
        Err(why) => return refused(&why),
    };
    let mut rules = Vec::new();
    for line in text.lines() {
        let rule = line.trim();
        if rule.is_empty() || rule.starts_with('#') || rule.starts_with('!') {
            continue;
        }
        rules.push(rule.strip_prefix("./").unwrap_or(rule).to_string());
    }
    let count = rules.len() as u32;
    (
        rules,
        IgnoreInfo {
            file_present: true,
            rules: count,
            problem: None,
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
        "it is not UTF-8 or UTF-16 text. Save it as UTF-8 and run the command again".to_string()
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
// shortcut: unit-tested; production consumer is M2 file-scoped queries
// (M1 only reports rule counts).
#[allow(dead_code)]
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

pub fn ignore_json(info: &IgnoreInfo) -> String {
    let problem = info
        .problem
        .as_ref()
        .map(|p| format!(",\"problem\":\"{}\"", json::escape(p)))
        .unwrap_or_default();
    format!(
        "{{\"file\":{},\"rules\":{}{problem}}}",
        info.file_present, info.rules
    )
}

#[cfg(test)]
mod tests {
    use super::{ignore_json, is_ignored, load_rules};
    use crate::testutil::tmpdir;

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
            "Save it as UTF-8",
        );
        // UTF-16 without a byte-order mark is valid UTF-8 full of NULs.
        assert_problem("ignore-nul", b"v\0/\0\n\0", "Save it as UTF-8");
    }

    #[test]
    fn odd_length_utf16_is_a_problem() {
        assert_problem("ignore-odd", b"\xff\xfev\0x", "Save it as UTF-8");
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
    fn dangling_ignore_link_reads_as_absent() {
        let dir = tmpdir("ignore-dangling");
        let link = dir.join(".riltraignore");
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(dir.join("gone"), &link).is_ok();
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_file(dir.join("gone"), &link).is_ok();
        if !made {
            return; // Privilege skip on Windows; unix runs unprivileged (see CI).
        }
        let (_, info) = load_rules(&dir);
        assert!(!info.file_present);
        assert_eq!(info.problem, None);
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
    fn ignore_symlink_outside_root_is_not_followed() {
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
        let (rules, info) = load_rules(&dir);
        assert!(
            !info.file_present,
            "escaped ignore file must read as absent"
        );
        assert!(rules.is_empty());
    }

    #[test]
    fn ignore_symlink_retarget_outside_is_not_followed() {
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
        let (rules, info) = load_rules(&dir);
        assert!(!info.file_present, "retargeted escape must read as absent");
        assert!(rules.is_empty());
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
