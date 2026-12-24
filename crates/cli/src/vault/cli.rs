// SPDX-License-Identifier: Apache-2.0
//! `riltra vault`: command handlers and their single-line JSON. The read
//! documents are shared with the MCP tools.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{IsTerminal, Read as _};
use std::path::{Path, PathBuf};

use super::location::{self, Vault};
use super::note::{parse_note, Note, MAX_NOTE_BYTES};
use super::record::{self, OriginInfo};
use super::scan::{self, Entry, Resolution, Scan};
use super::{backup, write, Page, Refusal, Writer, Zone};
use crate::args::VaultOp;
use crate::{index, json, paths};

/// Debug builds let tests stand in for a terminal; release builds ignore it.
pub fn is_interactive(debug: bool, env: Option<&str>, stdin_is_terminal: bool) -> bool {
    stdin_is_terminal || (debug && env == Some("1"))
}

fn interactive() -> bool {
    let env = std::env::var("RILTRA_VAULT_ASSUME_TTY").ok();
    is_interactive(
        cfg!(debug_assertions),
        env.as_deref(),
        std::io::stdin().is_terminal(),
    )
}

/// A terminal on stdin and the path typed back.
fn confirm(path: &str) -> Result<(), Refusal> {
    let refuse = |why: &str| Err(Refusal::new("non_interactive", why));
    if !interactive() {
        return refuse("this needs an interactive terminal");
    }
    eprint!("Type {path} to confirm: ");
    let mut line = String::new();
    if std::io::stdin().read_line(&mut line).is_err() || line.trim_end_matches(['\r', '\n']) != path
    {
        return refuse("the confirmation did not match the path");
    }
    Ok(())
}

fn writer() -> Writer {
    if interactive() {
        Writer::CliTty
    } else {
        Writer::CliPipe
    }
}

fn text(value: &str) -> String {
    format!("\"{}\"", json::escape(value))
}

fn list_of<'a>(values: impl IntoIterator<Item = &'a String>) -> String {
    let items: Vec<String> = values.into_iter().map(|v| text(v)).collect();
    format!("[{}]", items.join(","))
}

pub fn error_json(r: &Refusal) -> String {
    format!(
        "{{\"error\":{{\"code\":{},\"message\":{},\"items\":{}}}}}",
        text(r.code),
        text(&r.message),
        list_of(&r.items)
    )
}

/// 3 when the vault or its storage is at fault, 2 when the request is.
fn exit_code(code: &str) -> i32 {
    match code {
        "storage" | "unreadable" | "vault_busy" | "vault_missing" | "marker_mismatch"
        | "schema_outdated" | "schema_ahead" => 3,
        _ => 2,
    }
}

/// The fixed keys of every note object, without the braces.
fn note_fields(path: &str, zone: Zone, note: &Note, hash: &str, info: &OriginInfo) -> String {
    let mismatch = note
        .props
        .origin
        .as_deref()
        .is_some_and(|origin| origin != info.origin.as_str());
    format!(
        "\"path\":{},\"zone\":{},\"title\":{},\"projects\":{},\"hash\":{},\"origin\":{},\"writer\":{},\"props_readable\":{},\"truncated\":{},\"origin_mismatch\":{mismatch},\"moved_outside\":{},\"changed_outside\":{},\"duplicate_keys\":{}",
        text(path),
        text(zone.as_str()),
        text(&note.title),
        list_of(&note.props.projects),
        text(hash),
        text(info.origin.as_str()),
        info.writer.as_deref().map_or("null".to_string(), text),
        note.props_readable,
        note.truncated,
        info.moved_outside,
        !info.known,
        list_of(&note.duplicate_keys),
    )
}

struct Reader {
    vault: Vault,
    record: Option<rusqlite::Connection>,
}

impl Reader {
    fn open(home: &Path) -> Result<Reader, Refusal> {
        let vault = location::open(home)?;
        let record = record::open_read(&vault.home, &vault.id)?;
        Ok(Reader { vault, record })
    }

    fn scan(&self) -> Result<Scan, Refusal> {
        scan::scan(&self.vault, scan::MAX_NOTES)
    }

    fn entry_json(&self, e: &Entry) -> Result<String, Refusal> {
        let info = record::origin_of(self.record.as_ref(), &e.path, &e.hash)?;
        Ok(format!(
            "{{{}}}",
            note_fields(&e.path, e.zone, &e.note, &e.hash, &info)
        ))
    }

    fn notes_json<'a>(
        &self,
        entries: impl IntoIterator<Item = &'a Entry>,
    ) -> Result<String, Refusal> {
        let notes = entries
            .into_iter()
            .map(|e| self.entry_json(e))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(format!("[{}]", notes.join(",")))
    }
}

fn limit_of(wanted: Option<usize>) -> Result<usize, Refusal> {
    let limit = wanted.unwrap_or(index::DEFAULT_SEARCH_LIMIT);
    if !(1..=index::MAX_SEARCH_LIMIT).contains(&limit) {
        return Err(Refusal::new(
            "invalid_limit",
            format!("limit is 1 to {}", index::MAX_SEARCH_LIMIT),
        ));
    }
    Ok(limit)
}

/// The page of `entries` and the keys that say how much there is.
fn page_json(reader: &Reader, entries: &[&Entry], page: Page) -> Result<String, Refusal> {
    let limit = limit_of(page.limit)?;
    let offset = page.offset.unwrap_or(0);
    let shown = entries.iter().skip(offset).take(limit).copied();
    Ok(format!(
        "\"notes\":{},\"total\":{},\"limit\":{limit},\"offset\":{offset},\"truncated\":{}",
        reader.notes_json(shown)?,
        entries.len(),
        offset.saturating_add(limit) < entries.len()
    ))
}

/// Files outside the zones: the first `limit`, and how many there are.
fn outside_json(s: &Scan, limit: usize) -> String {
    format!(
        "\"outside_zones\":{},\"outside_zones_total\":{}",
        list_of(s.outside_zones.iter().take(limit)),
        s.outside_zones.len()
    )
}

fn coverage(s: &Scan) -> String {
    format!("\"complete\":{},\"omitted\":{}", s.complete, s.omitted)
}

/// Notes per project name, exact as `list --project` matches them; a note
/// counts once per name. The first `limit` names, and how many there are.
fn projects_json(s: &Scan, limit: usize) -> String {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for e in &s.entries {
        let names: BTreeSet<&str> = e.note.props.projects.iter().map(String::as_str).collect();
        for name in names {
            *counts.entry(name).or_default() += 1;
        }
    }
    let shown: Vec<String> = counts
        .iter()
        .take(limit)
        .map(|(name, notes)| format!("{{\"name\":{},\"notes\":{notes}}}", text(name)))
        .collect();
    format!(
        "\"projects\":[{}],\"projects_total\":{}",
        shown.join(","),
        counts.len()
    )
}

pub fn status(home: &Path) -> Result<String, Refusal> {
    let reader = Reader::open(home)?;
    let s = reader.scan()?;
    let count = |zone: Zone| s.entries.iter().filter(|e| e.zone == zone).count();
    let conflicts = match &reader.record {
        Some(c) => write::conflicts(&reader.vault, c)?,
        None => Vec::new(),
    };
    Ok(format!(
        "{{\"vault_id\":{},\"path\":{},\"notes\":{{\"Scratch\":{},\"Workspace\":{},\"Wiki\":{}}},{},{},{},\"conflicts\":{}}}",
        text(&reader.vault.id),
        text(&reader.vault.root.to_string_lossy()),
        count(Zone::Scratch),
        count(Zone::Workspace),
        count(Zone::Wiki),
        projects_json(&s, index::DEFAULT_SEARCH_LIMIT),
        coverage(&s),
        outside_json(&s, index::DEFAULT_SEARCH_LIMIT),
        list_of(&conflicts)
    ))
}

pub fn list(
    home: &Path,
    zone: Option<Zone>,
    project: Option<&str>,
    page: Page,
) -> Result<String, Refusal> {
    let reader = Reader::open(home)?;
    let s = reader.scan()?;
    let wanted: Vec<&Entry> = s
        .entries
        .iter()
        .filter(|e| {
            zone.is_none_or(|z| e.zone == z)
                && project.is_none_or(|p| e.note.props.projects.iter().any(|have| have == p))
        })
        .collect();
    Ok(format!(
        "{{{},{},{}}}",
        page_json(&reader, &wanted, page)?,
        coverage(&s),
        outside_json(&s, page.limit.unwrap_or(index::DEFAULT_SEARCH_LIMIT))
    ))
}

/// The bytes of the note at `path`.
fn bytes_of(vault: &Vault, path: &str) -> Result<Vec<u8>, Refusal> {
    let target = vault.resolve(path)?;
    std::fs::read(&target).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => Refusal::new("not_found", format!("no note '{path}'")),
        std::io::ErrorKind::PermissionDenied => Refusal::new("unreadable", format!("{path}: {e}")),
        _ => Refusal::new("storage", format!("{path}: {e}")),
    })
}

pub fn read(home: &Path, path: &str) -> Result<String, Refusal> {
    let reader = Reader::open(home)?;
    let bytes = bytes_of(&reader.vault, path)?;
    let name = path.rsplit('/').next().unwrap_or(path);
    let note = parse_note(name.rsplit_once('.').map_or(name, |(stem, _)| stem), &bytes);
    let zone = Zone::ALL
        .into_iter()
        .find(|z| path.split('/').next() == Some(z.as_str()))
        .unwrap_or(Zone::Wiki);
    let hash = record::sha256_hex(&bytes);
    let info = record::origin_of(reader.record.as_ref(), path, &hash)?;
    // A character cut in half at the limit is dropped, not replaced.
    let mut shown = &bytes[..bytes.len().min(MAX_NOTE_BYTES)];
    if let Err(e) = std::str::from_utf8(shown) {
        if note.truncated && e.error_len().is_none() {
            shown = &shown[..e.valid_up_to()];
        }
    }
    Ok(format!(
        "{{{},\"anchors\":{},\"created\":{},\"updated\":{},\"content\":{}}}",
        note_fields(path, zone, &note, &hash, &info),
        list_of(&note.props.anchors),
        note.props
            .created
            .as_deref()
            .map_or("null".to_string(), text),
        note.props
            .updated
            .as_deref()
            .map_or("null".to_string(), text),
        text(&String::from_utf8_lossy(shown))
    ))
}

pub fn search(home: &Path, query: &str, page: Page) -> Result<String, Refusal> {
    let reader = Reader::open(home)?;
    let s = reader.scan()?;
    Ok(format!(
        "{{\"query\":{},{},{}}}",
        text(query),
        page_json(&reader, &scan::search(&s, query), page)?,
        coverage(&s)
    ))
}

fn entry_of<'a>(reader: &Reader, s: &'a Scan, path: &str) -> Result<&'a Entry, Refusal> {
    reader.vault.resolve(path)?;
    s.entries
        .iter()
        .find(|e| e.path == path)
        .ok_or_else(|| Refusal::new("not_found", format!("no note '{path}'")))
}

fn links_json(s: &Scan, entry: &Entry) -> String {
    let links: Vec<String> = scan::outgoing(s, entry)
        .into_iter()
        .map(|(target, resolution)| {
            let (status, found) = match resolution {
                Resolution::One(one) => ("resolved", vec![one]),
                Resolution::Many(many) => ("ambiguous", many),
                Resolution::Broken => ("broken", Vec::new()),
            };
            format!(
                "{{\"target\":{},\"status\":\"{status}\",\"paths\":{}}}",
                text(&target),
                list_of(&found)
            )
        })
        .collect();
    format!("[{}]", links.join(","))
}

pub fn links(home: &Path, path: &str) -> Result<String, Refusal> {
    let reader = Reader::open(home)?;
    let s = reader.scan()?;
    let entry = entry_of(&reader, &s, path)?;
    Ok(format!(
        "{{\"path\":{},\"links\":{},{}}}",
        text(path),
        links_json(&s, entry),
        coverage(&s)
    ))
}

pub fn backlinks(home: &Path, path: &str) -> Result<String, Refusal> {
    let reader = Reader::open(home)?;
    let s = reader.scan()?;
    entry_of(&reader, &s, path)?;
    Ok(format!(
        "{{\"path\":{},\"backlinks\":{},{}}}",
        text(path),
        list_of(&scan::backlinks(&s, path)),
        coverage(&s)
    ))
}

/// The `links` document with the notes that point here.
pub fn links_and_backlinks(home: &Path, path: &str) -> Result<String, Refusal> {
    let reader = Reader::open(home)?;
    let s = reader.scan()?;
    let entry = entry_of(&reader, &s, path)?;
    Ok(format!(
        "{{\"path\":{},\"links\":{},\"backlinks\":{},{}}}",
        text(path),
        links_json(&s, entry),
        list_of(&scan::backlinks(&s, path)),
        coverage(&s)
    ))
}

/// What the record says about the note at `path`. The record keeps fingerprints,
/// not text, so `latest_matches` speaks about the newest entry only.
pub fn history(home: &Path, path: &str, limit: Option<usize>) -> Result<String, Refusal> {
    let limit = limit_of(limit)?;
    let reader = Reader::open(home)?;
    let hash = record::sha256_hex(&bytes_of(&reader.vault, path)?);
    let (rows, truncated) = match &reader.record {
        Some(c) => record::history(c, path, limit)?,
        None => (Vec::new(), false),
    };
    let optional = |value: &Option<String>| value.as_deref().map_or("null".to_string(), text);
    let entries: Vec<String> = rows
        .iter()
        .map(|r| {
            format!(
                "{{\"revision\":{},\"at_unix\":{},\"action\":{},\"path\":{},\"from_path\":{},\"writer\":{},\"origin\":{},\"hash\":{}}}",
                r.revision,
                r.at_unix,
                text(&r.action),
                text(&r.path),
                optional(&r.from_path),
                text(&r.writer),
                optional(&r.origin),
                text(&r.hash)
            )
        })
        .collect();
    Ok(format!(
        "{{\"path\":{},\"hash\":{},\"latest_matches\":{},\"entries\":[{}],\"truncated\":{truncated}}}",
        text(path),
        text(&hash),
        rows.first().is_some_and(|r| r.hash == hash),
        entries.join(",")
    ))
}

pub fn written(w: &write::Written) -> String {
    format!(
        "{{\"path\":{},\"hash\":{},\"revision\":{}}}",
        text(&w.path),
        text(&w.hash),
        w.revision
    )
}

pub fn vault_json(v: &Vault) -> String {
    format!(
        "{{\"vault_id\":{},\"path\":{}}}",
        text(&v.id),
        text(&v.root.to_string_lossy())
    )
}

fn report_json(r: &backup::VerifyReport) -> String {
    format!(
        "{{\"matched\":{},\"without_record\":{},\"changed_during_backup\":{}}}",
        r.matched,
        list_of(&r.without_record),
        list_of(&r.changed_during_backup)
    )
}

/// The body of `--file`, refused before it is read when it is far too large.
fn body(file: &str) -> Result<Vec<u8>, Refusal> {
    let refuse = |e: std::io::Error| Refusal::new("not_found", format!("cannot read {file}: {e}"));
    let mut bytes = Vec::new();
    std::fs::File::open(file)
        .map_err(refuse)?
        .take(MAX_NOTE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(refuse)?;
    if bytes.len() > MAX_NOTE_BYTES {
        return Err(Refusal::new(
            "too_large",
            format!("a note holds at most {MAX_NOTE_BYTES} bytes"),
        ));
    }
    Ok(bytes)
}

fn document(home: PathBuf, op: VaultOp) -> Result<String, Refusal> {
    let open = || location::open(&home);
    match op {
        VaultOp::Status => status(&home),
        VaultOp::List {
            zone,
            project,
            page,
        } => list(&home, zone, project.as_deref(), page),
        VaultOp::Read { path } => read(&home, &path),
        VaultOp::Search { query, page } => search(&home, &query, page),
        VaultOp::Links { path } => links(&home, &path),
        VaultOp::Backlinks { path } => backlinks(&home, &path),
        VaultOp::History { path, limit } => history(&home, &path, limit),
        VaultOp::Init { path } => {
            confirm(&path)?;
            location::init(&home, Path::new(&path)).map(|v| vault_json(&v))
        }
        VaultOp::Create { zone, name, file } => {
            let v = open()?;
            let content = body(&file)?;
            if zone != Zone::Scratch {
                confirm(&format!("{}/{name}.md", zone.as_str()))?;
            }
            write::create(&v, writer(), zone, &name, &content).map(|w| written(&w))
        }
        VaultOp::Update {
            path,
            expected_hash,
            file,
        } => {
            let v = open()?;
            let content = body(&file)?;
            if !path.starts_with("Scratch/") {
                v.resolve(&path)?;
                confirm(&path)?;
            }
            write::update(&v, writer(), &path, &expected_hash, &content).map(|w| written(&w))
        }
        VaultOp::Move { path, to } => {
            let v = open()?;
            confirm(&path)?;
            write::move_note(&v, writer(), &path, to).map(|w| written(&w))
        }
        VaultOp::Delete { path } => {
            let v = open()?;
            confirm(&path)?;
            write::delete(&v, writer(), &path).map(|w| written(&w))
        }
        VaultOp::Backup { out } => {
            let v = open()?;
            confirm(&out)?;
            backup::backup(&v, Path::new(&out)).map(|r| report_json(&r))
        }
        VaultOp::Verify { from } => backup::verify(Path::new(&from)).map(|r| report_json(&r)),
        VaultOp::Restore { from, path } => {
            confirm(&path)?;
            backup::restore(&home, Path::new(&from), Path::new(&path)).map(|v| vault_json(&v))
        }
    }
}

pub fn run(op: VaultOp, out: &mut String) -> i32 {
    match document(paths::config_dir(), op) {
        Ok(doc) => {
            *out = doc + "\n";
            0
        }
        Err(refusal) => {
            *out = error_json(&refusal) + "\n";
            exit_code(refusal.code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_builds_ignore_the_terminal_seam() {
        assert!(!is_interactive(false, Some("1"), false));
        assert!(!is_interactive(true, None, false));
        assert!(!is_interactive(true, Some("0"), false));
        assert!(is_interactive(true, Some("1"), false));
        assert!(is_interactive(false, None, true));
    }

    #[test]
    fn exit_codes_split_input_from_storage() {
        assert_eq!(exit_code("requirement_unmet"), 2);
        assert_eq!(exit_code("vault_busy"), 3);
    }

    #[test]
    fn refusals_are_one_json_line() {
        let mut refusal = Refusal::new("requirement_unmet", "no \"title\"");
        refusal.items = vec!["title".into()];
        assert_eq!(
            error_json(&refusal),
            r#"{"error":{"code":"requirement_unmet","message":"no \"title\"","items":["title"]}}"#
        );
    }
}
