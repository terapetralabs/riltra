// SPDX-License-Identifier: Apache-2.0
//! One note: a flat property block, a title, links and name rules. Pure.

use super::{Origin, Refusal};
use crate::docs;

const BOM: &[u8] = b"\xef\xbb\xbf";

pub const MAX_NOTE_BYTES: usize = 262_144;
pub const MAX_PROJECTS: usize = 64;
pub const MAX_TITLE_CHARS: usize = 200;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Props {
    pub title: Option<String>,
    pub projects: Vec<String>,
    pub origin: Option<String>,
    pub created: Option<String>,
    pub updated: Option<String>,
    pub anchors: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub props: Props,
    pub title: String,
    pub explicit_title: bool,
    pub body_start: usize,
    pub props_readable: bool,
    pub duplicate_keys: Vec<String>,
    pub wikilinks: Vec<String>,
    pub md_links: Vec<String>,
    pub truncated: bool,
}

/// A closed property block: byte ranges of its lines (without line ends) and
/// where the body starts.
struct Block {
    lines: Vec<(usize, usize)>,
    close_start: usize,
    body_start: usize,
}

enum Head {
    None,
    Unreadable,
    Closed(Block),
}

fn bom_len(bytes: &[u8]) -> usize {
    if bytes.starts_with(BOM) {
        BOM.len()
    } else {
        0
    }
}

/// The next line at `at`: (end without the line end, start of the line after).
fn line_at(bytes: &[u8], at: usize) -> (usize, usize) {
    let next = bytes[at..]
        .iter()
        .position(|&b| b == b'\n')
        .map_or(bytes.len(), |p| at + p + 1);
    let mut end = next;
    while end > at && matches!(bytes[end - 1], b'\n' | b'\r') {
        end -= 1;
    }
    (end, next)
}

fn key_value(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.split_once(':')?;
    let key = key.trim_end();
    (!key.is_empty() && !key.contains(char::is_whitespace)).then(|| (key, value.trim()))
}

fn head(bytes: &[u8]) -> Head {
    let first = bom_len(bytes);
    let (end, mut at) = line_at(bytes, first);
    if &bytes[first..end] != b"---" {
        return Head::None;
    }
    let mut lines = Vec::new();
    while at < bytes.len() {
        let (end, next) = line_at(bytes, at);
        if &bytes[at..end] == b"---" {
            return Head::Closed(Block {
                lines,
                close_start: at,
                body_start: next,
            });
        }
        match std::str::from_utf8(&bytes[at..end]) {
            Ok(text) if text.trim().is_empty() || key_value(text).is_some() => {
                lines.push((at, end));
            }
            _ => return Head::Unreadable,
        }
        at = next;
    }
    Head::Unreadable
}

fn list(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

pub fn parse_note(stem: &str, bytes: &[u8]) -> Note {
    let truncated = bytes.len() > MAX_NOTE_BYTES;
    let mut cut = &bytes[..bytes.len().min(MAX_NOTE_BYTES)];
    let text = match std::str::from_utf8(cut) {
        Ok(text) => Some(text),
        // The cut may split the last character; that is not an encoding error.
        Err(e) if truncated && e.error_len().is_none() => {
            cut = &cut[..e.valid_up_to()];
            std::str::from_utf8(cut).ok()
        }
        Err(_) => None,
    };
    let mut note = Note {
        props: Props::default(),
        title: stem.to_string(),
        explicit_title: false,
        body_start: 0,
        props_readable: text.is_some(),
        duplicate_keys: Vec::new(),
        wikilinks: Vec::new(),
        md_links: Vec::new(),
        truncated,
    };
    let Some(text) = text else {
        return note;
    };
    match head(cut) {
        Head::None => note.body_start = bom_len(cut),
        Head::Unreadable => note.props_readable = false,
        Head::Closed(block) => {
            note.body_start = block.body_start;
            let mut seen: Vec<&str> = Vec::new();
            for &(start, end) in &block.lines {
                let Some((key, value)) = key_value(&text[start..end]) else {
                    continue;
                };
                if seen.contains(&key) {
                    if !note.duplicate_keys.iter().any(|k| k == key) {
                        note.duplicate_keys.push(key.to_string());
                    }
                    continue;
                }
                seen.push(key);
                let scalar = (!value.is_empty()).then(|| value.to_string());
                match key {
                    "title" => note.props.title = scalar,
                    "projects" => note.props.projects = list(value),
                    "origin" => note.props.origin = scalar,
                    "created" => note.props.created = scalar,
                    "updated" => note.props.updated = scalar,
                    "anchors" => note.props.anchors = list(value),
                    _ => {}
                }
            }
        }
    }
    let body = &text[note.body_start..];
    let sections = docs::parse_document(stem, body);
    let heading = sections
        .iter()
        .find_map(|s| s.heading.as_deref().filter(|h| !h.is_empty()));
    if let Some(title) = note.props.title.as_deref().or(heading) {
        note.title = title.to_string();
        note.explicit_title = true;
    }
    note.wikilinks = docs::wikilinks(body);
    note.md_links = sections
        .iter()
        .flat_map(|s| &s.links)
        .filter(|l| {
            matches!(
                l.kind,
                docs::LinkKind::Path { .. } | docs::LinkKind::OutsideRepo
            )
        })
        .filter(|l| {
            let path = l.target.split('#').next().unwrap_or("");
            path.to_ascii_lowercase().ends_with(".md")
        })
        .map(|l| l.target.clone())
        .collect();
    note
}

/// Sets the `origin` property, adding a block when there is none.
pub fn set_origin(bytes: &[u8], origin: Origin) -> Vec<u8> {
    let first = bom_len(bytes);
    let (_, after_first) = line_at(bytes, first);
    let eol: &[u8] = if bytes[first..after_first].ends_with(b"\r\n") {
        b"\r\n"
    } else {
        b"\n"
    };
    let value = format!("origin: {}", origin.as_str()).into_bytes();
    let mut out = bytes.to_vec();
    match head(bytes) {
        Head::Closed(block) => {
            let existing = block.lines.iter().find(|&&(start, end)| {
                std::str::from_utf8(&bytes[start..end])
                    .ok()
                    .and_then(key_value)
                    .is_some_and(|(key, _)| key == "origin")
            });
            match existing {
                Some(&(start, end)) => {
                    out.splice(start..end, value);
                }
                None => {
                    let line = [value.as_slice(), eol].concat();
                    out.splice(block.close_start..block.close_start, line);
                }
            }
        }
        Head::None | Head::Unreadable => {
            let block = [b"---".as_slice(), eol, &value, eol, b"---", eol].concat();
            out.splice(first..first, block);
        }
    }
    out
}

/// `name` is the file name without ".md".
pub fn validate_note_name(name: &str) -> Result<(), Refusal> {
    let refuse = |why: &str| Err(Refusal::new("invalid_name", format!("note name {why}")));
    if name.is_empty() {
        return refuse("is empty");
    }
    if name.chars().count() > MAX_TITLE_CHARS {
        return refuse("is longer than 200 characters");
    }
    // A leading dot also covers "." and "..": the scan skips dot files.
    if name.starts_with('.') || name.ends_with('.') || name.ends_with(' ') {
        return refuse("starts with a dot or ends with a dot or space");
    }
    if name
        .chars()
        .any(|c| c.is_control() || "/\\:*?\"<>|".contains(c))
    {
        return refuse("holds a character that a file name cannot");
    }
    let device = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    let numbered = device.len() == 4
        && (device.starts_with("COM") || device.starts_with("LPT"))
        && matches!(device.as_bytes()[3], b'1'..=b'9');
    if numbered || matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return refuse("is a reserved device name");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = "---\ntitle: Batas baca lokal\nprojects: pilot, semantic\norigin: human\ncreated: 2026-12-16\nupdated: 2026-12-18\nanchors: pilot:src/lib.rs:1\n---\nPembacaan data tetap lokal. Lihat [[Indeks pilot]].\n";

    fn parse(text: &str) -> Note {
        parse_note("stem", text.as_bytes())
    }

    #[test]
    fn block_is_read() {
        let n = parse(EXAMPLE);
        assert_eq!(n.title, "Batas baca lokal");
        assert_eq!(n.props.projects, ["pilot", "semantic"]);
        assert_eq!(n.props.anchors, ["pilot:src/lib.rs:1"]);
        assert_eq!(n.props.origin.as_deref(), Some("human"));
        assert_eq!(n.props.created.as_deref(), Some("2026-12-16"));
        assert_eq!(n.props.updated.as_deref(), Some("2026-12-18"));
        assert_eq!(n.wikilinks, ["Indeks pilot"]);
        assert!(n.props_readable && n.explicit_title && !n.truncated);
        assert_eq!(&EXAMPLE[n.body_start..n.body_start + 9], "Pembacaan");
    }

    #[test]
    fn unterminated_block_is_body() {
        let n = parse("---\ntitle: X\ntext\n");
        assert!(!n.props_readable);
        assert_eq!(n.body_start, 0);
        assert_eq!(n.props, Props::default());
    }

    #[test]
    fn unreadable_line_makes_the_whole_file_body() {
        let n = parse("---\ntitle: X\n- item\n---\nbody\n");
        assert!(!n.props_readable);
        assert_eq!(n.body_start, 0);
        assert_eq!(n.title, "stem");
    }

    #[test]
    fn non_utf8_is_unreadable_not_a_crash() {
        let n = parse_note("bin", &[0xff, 0xfe, 0x00, b'\n']);
        assert!(!n.props_readable);
        assert_eq!(n.title, "bin");
    }

    #[test]
    fn duplicate_key_first_wins() {
        let n = parse("---\ntitle: one\ntitle: two\n---\n");
        assert_eq!(n.title, "one");
        assert_eq!(n.duplicate_keys, ["title"]);
    }

    #[test]
    fn crlf_and_bom_parse_the_same() {
        let windows = format!("\u{feff}{}", EXAMPLE.replace('\n', "\r\n"));
        let a = parse(EXAMPLE);
        let b = parse(&windows);
        assert_eq!(a.props, b.props);
        assert_eq!(a.title, b.title);
        assert_eq!(a.wikilinks, b.wikilinks);
        assert!(b.props_readable);
        assert!(windows[b.body_start..].starts_with("Pembacaan"));
    }

    #[test]
    fn unknown_keys_survive_set_origin() {
        let src = "\u{feff}---\r\nmood: calm\r\norigin: human\r\n---\r\nbody\r\n";
        let out = set_origin(src.as_bytes(), Origin::Agent);
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "\u{feff}---\r\nmood: calm\r\norigin: agent\r\n---\r\nbody\r\n"
        );
        let added = set_origin(b"---\ntitle: T\n---\nbody", Origin::Agent);
        assert_eq!(added, b"---\ntitle: T\norigin: agent\n---\nbody");
    }

    #[test]
    fn set_origin_adds_a_block() {
        assert_eq!(
            set_origin(b"body\n", Origin::Agent),
            b"---\norigin: agent\n---\nbody\n"
        );
        let out = set_origin(b"---\nbroken\n", Origin::Agent);
        assert_eq!(out, b"---\norigin: agent\n---\n---\nbroken\n");
        assert_eq!(parse_note("s", &out).props.origin.as_deref(), Some("agent"));
    }

    #[test]
    fn links_in_code_are_ignored() {
        let n = parse("```\n[[no]]\n```\n`[[no]]` [[a]] and [[b]] [c](c.md) [w](https://x.test/y.md)\n![i](i.png) [p](p.pdf)\n");
        assert_eq!(n.wikilinks, ["a", "b"]);
        assert_eq!(n.md_links, ["c.md"]);
    }

    #[test]
    fn title_falls_back() {
        let property = parse("---\ntitle: P\n---\n# H\n");
        assert_eq!(
            (property.title.as_str(), property.explicit_title),
            ("P", true)
        );
        let heading = parse("intro\n## H\n");
        assert_eq!(
            (heading.title.as_str(), heading.explicit_title),
            ("H", true)
        );
        let stem = parse("plain\n");
        assert_eq!((stem.title.as_str(), stem.explicit_title), ("stem", false));
    }

    #[test]
    fn oversize_is_cut_and_labelled() {
        let mut text = "a".repeat(MAX_NOTE_BYTES);
        text.push_str("\n[[late]]\n");
        let n = parse(&text);
        assert!(n.truncated && n.props_readable);
        assert!(n.wikilinks.is_empty());
    }

    #[test]
    fn bad_names() {
        let long = "n".repeat(201);
        for bad in [
            "",
            ".",
            "..",
            ".hidden",
            "a/b",
            "a\\b",
            "CON",
            "nul.txt",
            "com1",
            "x.",
            "x ",
            "a:b",
            "a*b",
            "a?b",
            "a\"b",
            "a<b",
            "a|b",
            "a\u{1}b",
            long.as_str(),
        ] {
            let got = validate_note_name(bad).map_err(|r| r.code);
            assert_eq!(got, Err("invalid_name"), "{bad:?}");
        }
        let max = "é".repeat(100);
        for good in ["Catatan 18 Des", "console", "v1.2", max.as_str()] {
            assert_eq!(validate_note_name(good), Ok(()), "{good:?}");
        }
    }
}
