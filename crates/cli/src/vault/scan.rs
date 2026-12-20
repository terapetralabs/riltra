// SPDX-License-Identifier: Apache-2.0
//! Walk the zones, resolve links, search. Nothing is written or cached.
// shortcut: full scan per call, store an index when Task 10 shows it matters.

use std::collections::HashMap;
use std::path::Path;

use super::location::Vault;
use super::note::{parse_note, Note, MAX_NOTE_BYTES};
use super::{record, Refusal, Zone};

pub const MAX_NOTES: usize = 10_000;

#[derive(Debug)]
pub struct Entry {
    pub path: String,
    pub zone: Zone,
    pub note: Note,
    pub hash: String,
    /// The parsed part of the file after the property block.
    pub body: String,
}

#[derive(Debug)]
pub struct Scan {
    pub entries: Vec<Entry>,
    pub complete: bool,
    pub omitted: usize,
    pub outside_zones: Vec<String>,
    /// Lowercased title and stem to entry indexes.
    names: HashMap<String, Vec<usize>>,
    /// Lowercased path to entry indexes.
    paths: HashMap<String, Vec<usize>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolution {
    One(String),
    Many(Vec<String>),
    Broken,
}

struct Found {
    notes: Vec<String>,
    outside: Vec<String>,
    skipped: usize,
}

/// Collects `.md` files. Dot entries and symlinks are never followed.
fn walk(root: &Path, folder: &str, found: &mut Found) -> Result<(), Refusal> {
    let items = match std::fs::read_dir(root.join(folder)) {
        Ok(items) => items,
        // A folder that cannot be listed hides notes: say so, unless it is the vault itself.
        Err(e) if folder.is_empty() => {
            return Err(Refusal::new("unreadable", format!("vault folder: {e}")));
        }
        Err(_) => {
            found.skipped += 1;
            return Ok(());
        }
    };
    for item in items {
        let Ok((item, kind)) = item.and_then(|i| i.file_type().map(|k| (i, k))) else {
            found.skipped += 1;
            continue;
        };
        let Ok(name) = item.file_name().into_string() else {
            found.skipped += 1;
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        if kind.is_symlink() {
            // Never followed; a folder or note behind it is left out, so say so.
            if name.to_ascii_lowercase().ends_with(".md") || item.path().is_dir() {
                found.skipped += 1;
            }
            continue;
        }
        let path = if folder.is_empty() {
            name
        } else {
            format!("{folder}/{name}")
        };
        if kind.is_dir() {
            walk(root, &path, found)?;
        } else if kind.is_file() && path.to_ascii_lowercase().ends_with(".md") {
            match zone_of(&path) {
                Some(_) => found.notes.push(path),
                None => found.outside.push(path),
            }
        }
    }
    Ok(())
}

fn zone_of(path: &str) -> Option<Zone> {
    let top = path.split_once('/')?.0;
    Zone::ALL.into_iter().find(|z| z.as_str() == top)
}

fn stem(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

pub fn scan(v: &Vault, max_notes: usize) -> Result<Scan, Refusal> {
    let mut found = Found {
        notes: Vec::new(),
        outside: Vec::new(),
        skipped: 0,
    };
    walk(&v.root, "", &mut found)?;
    found.notes.sort();
    found.outside.sort();
    let mut omitted = found.skipped + found.notes.len().saturating_sub(max_notes);
    found.notes.truncate(max_notes);
    found.outside.truncate(max_notes);

    let mut s = Scan {
        entries: Vec::with_capacity(found.notes.len()),
        complete: true,
        omitted: 0,
        outside_zones: found.outside,
        names: HashMap::new(),
        paths: HashMap::new(),
    };
    let mut unread = false;
    for path in found.notes {
        let (Some(zone), Ok(bytes)) = (zone_of(&path), std::fs::read(v.root.join(&path))) else {
            omitted += 1;
            continue;
        };
        let note = parse_note(stem(&path), &bytes);
        // Links past the size limit, or in bytes that are not text, stay unread.
        unread |= note.truncated || std::str::from_utf8(&bytes).is_err();
        let end = bytes.len().min(MAX_NOTE_BYTES);
        let body = String::from_utf8_lossy(&bytes[note.body_start..end]).into_owned();
        let index = s.entries.len();
        let title = note.title.to_lowercase();
        let file = stem(&path).to_lowercase();
        if file != title {
            s.names.entry(file).or_default().push(index);
        }
        s.names.entry(title).or_default().push(index);
        s.paths.entry(path.to_lowercase()).or_default().push(index);
        s.entries.push(Entry {
            hash: record::sha256_hex(&bytes),
            zone,
            note,
            body,
            path,
        });
    }
    s.omitted = omitted;
    s.complete = omitted == 0 && !unread;
    Ok(s)
}

fn resolution(s: &Scan, indexes: Option<&Vec<usize>>) -> Resolution {
    match indexes.map(Vec::as_slice) {
        Some([one]) => Resolution::One(s.entries[*one].path.clone()),
        Some(many) if !many.is_empty() => {
            Resolution::Many(many.iter().map(|&i| s.entries[i].path.clone()).collect())
        }
        _ => Resolution::Broken,
    }
}

/// Title or file name, case-insensitive. Never picks between two matches.
pub fn resolve_link(s: &Scan, target: &str) -> Resolution {
    let named = |name: &str| s.names.get(&name.trim().to_lowercase());
    // The text as written first: a title may itself hold `#` or `|`. Otherwise
    // drop an Obsidian alias (`|shown`) and heading (`#part`).
    let found = named(target).or_else(|| named(target.split(['|', '#']).next().unwrap_or("")));
    resolution(s, found)
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%')
            .then(|| text.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A Markdown link's path, relative to the note's folder or (leading `/`) the vault.
fn resolve_path(s: &Scan, from: &str, target: &str, moved: Option<(&str, &str)>) -> Resolution {
    let target = percent_decode(target.split('#').next().unwrap_or(""));
    let mut stack: Vec<&str> = match from.rsplit_once('/') {
        Some((folder, _)) if !target.starts_with('/') => folder.split('/').collect(),
        _ => Vec::new(),
    };
    for segment in target.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                if stack.pop().is_none() {
                    return Resolution::Broken;
                }
            }
            other => stack.push(other),
        }
    }
    let path = stack.join("/");
    if let Some((old, new)) = moved {
        if path.eq_ignore_ascii_case(new) {
            return Resolution::One(new.to_string());
        }
        if path.eq_ignore_ascii_case(old) {
            return Resolution::Broken;
        }
    }
    let matches = s.paths.get(&path.to_lowercase());
    match matches.and_then(|m| m.iter().find(|&&i| s.entries[i].path == path)) {
        Some(&exact) => Resolution::One(s.entries[exact].path.clone()),
        None => resolution(s, matches),
    }
}

/// Every link of one note as (target as written, where it leads).
pub fn outgoing(s: &Scan, entry: &Entry) -> Vec<(String, Resolution)> {
    links_from(s, entry, None)
}

/// `outgoing` as it would read after the note `old` is moved to `new`.
pub fn outgoing_after(s: &Scan, entry: &Entry, old: &str, new: &str) -> Vec<(String, Resolution)> {
    links_from(s, entry, Some((old, new)))
}

fn links_from(s: &Scan, entry: &Entry, moved: Option<(&str, &str)>) -> Vec<(String, Resolution)> {
    let renamed = |path: String| match moved {
        Some((old, new)) if path == old => new.to_string(),
        _ => path,
    };
    let base = renamed(entry.path.clone());
    // A `[[name]]` link follows the note wherever it goes.
    let wiki = entry.note.wikilinks.iter().map(|t| {
        let found = match resolve_link(s, t) {
            Resolution::One(path) => Resolution::One(renamed(path)),
            Resolution::Many(paths) => Resolution::Many(paths.into_iter().map(renamed).collect()),
            Resolution::Broken => Resolution::Broken,
        };
        (t.clone(), found)
    });
    let markdown = entry
        .note
        .md_links
        .iter()
        .map(|t| (t.clone(), resolve_path(s, &base, t, moved)));
    wiki.chain(markdown).collect()
}

/// Notes with a link that resolves to `path` and to nothing else.
pub fn backlinks(s: &Scan, path: &str) -> Vec<String> {
    let target = Resolution::One(path.to_string());
    s.entries
        .iter()
        .filter(|e| e.path != path && outgoing(s, e).iter().any(|(_, r)| *r == target))
        .map(|e| e.path.clone())
        .collect()
}

/// Title matches first, then body matches; case-insensitive, each in path order.
pub fn search<'a>(s: &'a Scan, query: &str) -> Vec<&'a Entry> {
    let query = query.to_lowercase();
    let (mut titles, mut bodies) = (Vec::new(), Vec::new());
    for entry in &s.entries {
        if entry.note.title.to_lowercase().contains(&query) {
            titles.push(entry);
        } else if entry.body.to_lowercase().contains(&query) {
            bodies.push(entry);
        }
    }
    titles.append(&mut bodies);
    titles
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::tmpdir;
    use crate::vault::location;
    use crate::vault::record::sha256_hex;
    use std::path::PathBuf;

    fn vault(tag: &str, files: &[(&str, &[u8])]) -> (PathBuf, Vault) {
        let base = tmpdir(tag);
        std::fs::create_dir_all(base.join("notes")).unwrap();
        let v = location::init(&base.join("home"), &base.join("notes")).unwrap();
        for (path, content) in files {
            let target = base.join("notes").join(path);
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            std::fs::write(target, content).unwrap();
        }
        (base, v)
    }

    fn paths(s: &Scan) -> Vec<&str> {
        s.entries.iter().map(|e| e.path.as_str()).collect()
    }

    #[test]
    fn ambiguous_title_lists_both() {
        let (base, v) = vault(
            "vault-ambiguous",
            &[
                ("Scratch/a.md", b"# Same\n"),
                ("Wiki/b.md", b"---\ntitle: same\n---\n"),
                ("Workspace/c.md", b"[[SAME]] [[b]]\n"),
            ],
        );
        let s = scan(&v, MAX_NOTES).unwrap();
        let both = Resolution::Many(vec!["Scratch/a.md".into(), "Wiki/b.md".into()]);
        assert_eq!(resolve_link(&s, "Same"), both);
        assert_eq!(resolve_link(&s, "B"), Resolution::One("Wiki/b.md".into()));
        assert!(backlinks(&s, "Scratch/a.md").is_empty());
        assert_eq!(backlinks(&s, "Wiki/b.md"), ["Workspace/c.md"]);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn broken_link() {
        let (base, v) = vault(
            "vault-broken",
            &[(
                "Wiki/a.md",
                b"[[nowhere]] [x](missing.md) [y](../../out.md)\n",
            )],
        );
        let s = scan(&v, MAX_NOTES).unwrap();
        let links = outgoing(&s, &s.entries[0]);
        assert_eq!(links.len(), 3);
        assert!(links.iter().all(|(_, r)| *r == Resolution::Broken));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn markdown_links_resolve_from_the_note_folder() {
        let (base, v) = vault(
            "vault-mdlinks",
            &[
                (
                    "Wiki/sub/a.md",
                    b"[r](../My%20Note.md#top) [root](/Scratch/s.md)\n",
                ),
                ("Wiki/My Note.md", b"x\n"),
                ("Scratch/s.md", b"x\n"),
            ],
        );
        let s = scan(&v, MAX_NOTES).unwrap();
        assert_eq!(backlinks(&s, "Wiki/My Note.md"), ["Wiki/sub/a.md"]);
        assert_eq!(backlinks(&s, "Scratch/s.md"), ["Wiki/sub/a.md"]);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn limit_marks_incomplete() {
        let (base, v) = vault(
            "vault-limit",
            &[
                ("Wiki/a.md", b"a"),
                ("Wiki/b.md", b"b"),
                ("Wiki/c.md", b"c"),
            ],
        );
        let s = scan(&v, 2).unwrap();
        assert!(!s.complete);
        assert_eq!((s.omitted, s.entries.len()), (1, 2));
        let all = scan(&v, 3).unwrap();
        assert!(all.complete && all.omitted == 0);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn non_utf8_listed_unreadable() {
        let (base, v) = vault("vault-binary", &[("Scratch/bin.md", &[0xff, 0x00, 0xfe])]);
        let s = scan(&v, MAX_NOTES).unwrap();
        assert_eq!(paths(&s), ["Scratch/bin.md"]);
        // Its links cannot be read, so link answers are partial.
        assert!(!s.entries[0].note.props_readable && !s.complete && s.omitted == 0);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn oversize_truncated_hash_of_whole_file() {
        let big = vec![b'a'; super::super::note::MAX_NOTE_BYTES + 10];
        let (base, v) = vault("vault-oversize", &[("Scratch/big.md", &big)]);
        let s = scan(&v, MAX_NOTES).unwrap();
        assert!(s.entries[0].note.truncated && !s.complete && s.omitted == 0);
        assert_eq!(s.entries[0].hash, sha256_hex(&big));
        assert!(s.entries[0].body.len() <= super::super::note::MAX_NOTE_BYTES);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn trash_and_temp_ignored() {
        let (base, v) = vault(
            "vault-hidden",
            &[
                (".trash/1-a.md", b"a"),
                ("Scratch/.riltra-tmp-1", b"a"),
                ("Scratch/.hidden.md", b"a"),
                ("Scratch/image.png", b"a"),
                ("Scratch/deep/er/n.md", b"a"),
                ("Scratch/Upper.MD", b"a"),
            ],
        );
        let s = scan(&v, MAX_NOTES).unwrap();
        assert_eq!(paths(&s), ["Scratch/Upper.MD", "Scratch/deep/er/n.md"]);
        assert!(s.outside_zones.is_empty());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn root_note_is_outside_zones() {
        let (base, v) = vault(
            "vault-outside",
            &[("root.md", b"a"), ("Other/x.md", b"a"), ("Wiki/w.md", b"a")],
        );
        let s = scan(&v, MAX_NOTES).unwrap();
        assert_eq!(paths(&s), ["Wiki/w.md"]);
        assert_eq!(s.outside_zones, ["Other/x.md", "root.md"]);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn search_puts_titles_before_bodies() {
        let (base, v) = vault(
            "vault-search",
            &[
                ("Scratch/a.md", b"mentions Needle here\n"),
                ("Wiki/needle.md", b"nothing\n"),
                ("Wiki/c.md", b"---\nprojects: needle\n---\nnothing\n"),
            ],
        );
        let s = scan(&v, MAX_NOTES).unwrap();
        let hits: Vec<&str> = search(&s, "NEEDLE")
            .iter()
            .map(|e| e.path.as_str())
            .collect();
        assert_eq!(hits, ["Wiki/needle.md", "Scratch/a.md"]);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn linked_folders_are_counted_as_omitted() {
        let (base, v) = vault("vault-scan-linked", &[("Wiki/a.md", b"a")]);
        let outside = base.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        assert!(crate::testutil::link_dir(
            &outside,
            &v.root.join("Wiki/linked")
        ));
        let s = scan(&v, MAX_NOTES).unwrap();
        assert_eq!(paths(&s), ["Wiki/a.md"]);
        assert!(!s.complete);
        assert_eq!(s.omitted, 1);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn alias_and_heading_links_resolve_to_the_note() {
        let (base, v) = vault(
            "vault-alias",
            &[
                (
                    "Wiki/a.md",
                    b"[[Note|shown]] [[note#Part]] [[C# tips]] [[#only]]\n",
                ),
                ("Wiki/Note.md", b"x\n"),
                ("Wiki/C# tips.md", b"x\n"),
            ],
        );
        let s = scan(&v, MAX_NOTES).unwrap();
        let entry = s.entries.iter().find(|e| e.path == "Wiki/a.md").unwrap();
        let found: Vec<Resolution> = outgoing(&s, entry).into_iter().map(|l| l.1).collect();
        let one = |path: &str| Resolution::One(path.to_string());
        assert_eq!(
            found,
            [
                one("Wiki/Note.md"),
                one("Wiki/Note.md"),
                one("Wiki/C# tips.md"),
                Resolution::Broken,
            ]
        );
        std::fs::remove_dir_all(base).unwrap();
    }
}
