// SPDX-License-Identifier: Apache-2.0
//! Every change to the vault: lock, recover, then the crash-safe write order
//! (temp file, `pending` row, rename, `committed`).

use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::Connection;

use super::location::{Guard, Vault};
use super::note::{
    parse_note, set_origin, validate_note_name, MAX_NOTE_BYTES, MAX_PROJECTS, MAX_TITLE_CHARS,
};
use super::record::{self, Action, NewRevision};
use super::scan::{self, Entry, Resolution, Scan};
use super::{Origin, Refusal, Writer, Zone};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    pub path: String,
    pub hash: String,
    pub revision: i64,
}

fn storage(e: impl std::fmt::Display) -> Refusal {
    Refusal::new("storage", e.to_string())
}

/// Debug builds only: abort at a named point, for the crash tests.
fn fault(point: &str) {
    if cfg!(debug_assertions) && std::env::var("RILTRA_VAULT_FAULT").is_ok_and(|v| v == point) {
        std::process::abort();
    }
}

fn origin_for(w: Writer) -> Origin {
    match w {
        Writer::McpAgent => Origin::Agent,
        Writer::CliTty | Writer::Ui => Origin::Human,
        Writer::CliPipe => Origin::Unknown,
    }
}

/// The agent writes in Scratch only; a pipe cannot write outside it either.
fn may_write(w: Writer, zone: Zone) -> Result<(), Refusal> {
    match w {
        Writer::McpAgent if zone != Zone::Scratch => Err(Refusal::new(
            "zone_forbidden",
            "the agent writes in Scratch only",
        )),
        Writer::CliPipe if zone != Zone::Scratch => Err(Refusal::new(
            "non_interactive",
            "writing outside Scratch needs an interactive terminal",
        )),
        _ => Ok(()),
    }
}

/// The bytes to store: the agent's `origin` added (or, from the app, taken back),
/// limits and anchors checked.
fn prepare(w: Writer, name: &str, content: &[u8]) -> Result<Vec<u8>, Refusal> {
    let bytes = match w {
        Writer::McpAgent => set_origin(content, Origin::Agent),
        // A person saved it in the app. Only that value is theirs to change.
        Writer::Ui if parse_note(name, content).props.origin.as_deref() == Some("agent") => {
            set_origin(content, Origin::Human)
        }
        _ => content.to_vec(),
    };
    let too_large = |why: String| Err(Refusal::new("too_large", why));
    if bytes.len() > MAX_NOTE_BYTES {
        return too_large(format!("a note holds at most {MAX_NOTE_BYTES} bytes"));
    }
    let note = parse_note(name, &bytes);
    if note.props.projects.len() > MAX_PROJECTS {
        return too_large(format!("a note holds at most {MAX_PROJECTS} projects"));
    }
    if note.explicit_title && note.title.chars().count() > MAX_TITLE_CHARS {
        return too_large(format!(
            "a title holds at most {MAX_TITLE_CHARS} characters"
        ));
    }
    let valid = |anchor: &String| {
        let mut parts = anchor.rsplitn(2, ':');
        let line = parts.next().and_then(|l| l.parse::<u32>().ok());
        let rest = parts.next().and_then(|r| r.split_once(':'));
        line.is_some_and(|l| l > 0) && rest.is_some_and(|(r, p)| !r.is_empty() && !p.is_empty())
    };
    if let Some(bad) = note.props.anchors.iter().find(|a| !valid(a)) {
        return Err(Refusal::new(
            "invalid_anchor",
            format!("'{bad}' is not repo:path:line"),
        ));
    }
    Ok(bytes)
}

/// The content hash of a vault-relative file, `None` when there is no file.
fn file_hash(v: &Vault, rel: &str) -> Result<Option<String>, Refusal> {
    match std::fs::read(v.root.join(rel)) {
        Ok(bytes) => Ok(Some(record::sha256_hex(&bytes))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(storage(e)),
    }
}

/// True when the folder already has this name in any letter case.
fn name_taken(path: &Path) -> Result<bool, Refusal> {
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
        return Ok(true);
    };
    let wanted = name.to_string_lossy().to_lowercase();
    let items = match std::fs::read_dir(folder) {
        Ok(items) => items,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(storage(e)),
    };
    for item in items {
        let item = item.map_err(storage)?;
        if item.file_name().to_string_lossy().to_lowercase() == wanted {
            return Ok(true);
        }
    }
    Ok(false)
}

/// A synced temp file in the target's folder, so the rename stays atomic.
fn temp_file(target: &Path, bytes: &[u8]) -> Result<PathBuf, Refusal> {
    let folder = target.parent().ok_or_else(|| storage("no parent folder"))?;
    std::fs::create_dir_all(folder).map_err(storage)?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let temp = folder.join(format!(".riltra-tmp-{}-{nanos}", std::process::id()));
    let written =
        File::create_new(&temp).and_then(|mut f| f.write_all(bytes).and_then(|()| f.sync_all()));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&temp);
        return Err(storage(e));
    }
    Ok(temp)
}

fn taken(path: &str) -> Refusal {
    Refusal::new("exists", format!("'{path}' already exists"))
}

/// Puts a new file in place without ever replacing one.
fn publish_new(temp: &Path, target: &Path, rel: &str) -> Result<(), Refusal> {
    match std::fs::hard_link(temp, target) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(taken(rel)),
        // Some file systems have no hard links.
        Err(_) if !target.exists() => std::fs::rename(temp, target).map_err(storage),
        Err(_) => Err(taken(rel)),
    }
}

/// Lock, recover, and hand back the record for one write.
fn writer_session(v: &Vault) -> Result<(Guard, Connection), Refusal> {
    let guard = v.lock()?;
    // The folder may have gone since `open`, for example during a confirmation.
    v.check_marker()?;
    let c = record::open_write(&v.home, &v.id)?;
    recover(v, &c)?;
    Ok((guard, c))
}

/// Temp file, `pending` row, `publish`, `committed`.
fn store(
    c: &Connection,
    target: &Path,
    bytes: &[u8],
    revision: NewRevision,
    publish: impl FnOnce(&Path) -> Result<(), Refusal>,
) -> Result<i64, Refusal> {
    let temp = temp_file(target, bytes)?;
    fault("after-temp");
    let id = record::begin(c, &revision).inspect_err(|_| {
        let _ = std::fs::remove_file(&temp);
    })?;
    fault("after-pending");
    let published = publish(&temp);
    if published.is_ok() {
        fault("after-rename");
    }
    // Gone already after a rename; a second name for the note after a hard link.
    let _ = std::fs::remove_file(&temp);
    match published {
        Ok(()) => record::finish(c, id, "committed")?,
        Err(e) => {
            record::finish(c, id, "discarded")?;
            return Err(e);
        }
    }
    Ok(id)
}

pub fn create(
    v: &Vault,
    w: Writer,
    zone: Zone,
    name: &str,
    content: &[u8],
) -> Result<Written, Refusal> {
    may_write(w, zone)?;
    validate_note_name(name)?;
    let bytes = prepare(w, name, content)?;
    let (_guard, c) = writer_session(v)?;
    let path = format!("{}/{name}.md", zone.as_str());
    let target = v.resolve(&path)?;
    if name_taken(&target)? {
        return Err(taken(&path));
    }
    let hash = record::sha256_hex(&bytes);
    let revision = store(
        &c,
        &target,
        &bytes,
        NewRevision {
            path: &path,
            from_path: None,
            hash: &hash,
            origin: Some(origin_for(w)),
            writer: w,
            action: Action::Create,
        },
        |temp| publish_new(temp, &target, &path),
    )?;
    Ok(Written {
        path,
        hash,
        revision,
    })
}

/// The zone of a path `resolve` has accepted.
fn zone_of(path: &str) -> Zone {
    let top = path.split('/').next().unwrap_or("");
    Zone::ALL
        .into_iter()
        .find(|z| z.as_str() == top)
        .unwrap_or(Zone::Wiki)
}

fn missing(path: &str) -> Refusal {
    Refusal::new("not_found", format!("no note '{path}'"))
}

/// The agent may change only what it wrote and nobody has touched since.
fn agent_owns(c: &Connection, path: &str, current: &str) -> Result<(), Refusal> {
    let denied = |code, why: &str| Err(Refusal::new(code, format!("'{path}' {why}")));
    let Some(last) = record::last_revision(c, path)? else {
        return denied("not_agent_authored", "was not written by the agent");
    };
    // Both the first and the latest author of these bytes: a human who restores
    // an earlier agent text owns it.
    let first = record::origin_of(Some(c), path, &last.hash)?.origin;
    if first != Origin::Agent || record::latest_origin(c, &last.hash)? != Origin::Agent {
        return denied("not_agent_authored", "was not written by the agent");
    }
    if last.hash != current {
        return denied("edited_outside", "changed after the agent wrote it");
    }
    Ok(())
}

pub fn update(
    v: &Vault,
    w: Writer,
    path: &str,
    expected_hash: &str,
    content: &[u8],
) -> Result<Written, Refusal> {
    let target = v.resolve(path)?;
    may_write(w, zone_of(path))?;
    let name = path.rsplit('/').next().unwrap_or(path);
    let bytes = prepare(w, name, content)?;
    let (_guard, c) = writer_session(v)?;
    let old = match std::fs::read(&target) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(missing(path)),
        Err(e) => return Err(storage(e)),
    };
    let current = record::sha256_hex(&old);
    let mismatch = || {
        Refusal::new(
            "hash_mismatch",
            format!("'{path}' was changed somewhere else; load the latest version first"),
        )
    };
    if current != expected_hash {
        return Err(mismatch());
    }
    // A read showed only part of it, or a lossy copy: replacing it loses the rest.
    let unwritable = if old.len() > MAX_NOTE_BYTES {
        Some(("too_large", "is over the size limit"))
    } else if std::str::from_utf8(&old).is_err() {
        Some(("not_utf8", "is not UTF-8 text"))
    } else {
        None
    };
    if let Some((code, why)) = unwritable {
        return Err(Refusal::new(
            code,
            format!("'{path}' {why}; edit it in an editor"),
        ));
    }
    if w == Writer::McpAgent {
        agent_owns(&c, path, &current)?;
    }
    let hash = record::sha256_hex(&bytes);
    let revision = store(
        &c,
        &target,
        &bytes,
        NewRevision {
            path,
            from_path: None,
            hash: &hash,
            origin: Some(origin_for(w)),
            writer: w,
            action: Action::Update,
        },
        |temp| {
            // Compare again right before the rename: an editor may have saved meanwhile.
            if file_hash(v, path)?.as_deref() != Some(expected_hash) {
                return Err(mismatch());
            }
            std::fs::rename(temp, &target).map_err(storage)
        },
    )?;
    Ok(Written {
        path: path.to_string(),
        hash,
        revision,
    })
}

/// What keeps the note from reaching `to`; empty when it may move.
pub fn promotion_gaps(s: &Scan, path: &str, to: Zone) -> Result<Vec<String>, Refusal> {
    let incomplete = |why: &str| Err(Refusal::new("scan_incomplete", why));
    let entry = s
        .entries
        .iter()
        .find(|e| e.path == path)
        .ok_or_else(|| missing(path))?;
    let promotes = matches!(
        (entry.zone, to),
        (Zone::Scratch, Zone::Workspace) | (Zone::Workspace, Zone::Wiki)
    );
    // "No link breaks" cannot be shown from part of the vault.
    if promotes && !s.complete {
        return incomplete(
            "some notes in the vault are too large or are not plain text, so links cannot be checked; fix them first",
        );
    }
    let mut gaps = Vec::new();
    let rest = path.split_once('/').map_or(path, |(_, rest)| rest);
    let dest = format!("{}/{rest}", to.as_str());
    match (entry.zone, to) {
        (from, to) if from == to => gaps.push("other_zone".to_string()),
        (Zone::Scratch, Zone::Workspace) => {
            if !entry.note.explicit_title {
                gaps.push("title".to_string());
            }
            if entry.note.props.projects.is_empty() {
                gaps.push("project".to_string());
            }
        }
        (Zone::Scratch, Zone::Wiki) => gaps.push("from_workspace".to_string()),
        (Zone::Workspace, Zone::Wiki) => {
            if !entry.note.explicit_title {
                gaps.push("title".to_string());
            }
            let mut linked = !scan::backlinks(s, path).is_empty();
            // Judged from the destination: relative links change meaning there.
            for (target, resolution) in scan::outgoing_after(s, entry, path, &dest) {
                match resolution {
                    Resolution::One(other) => linked |= other != dest,
                    Resolution::Many(_) => gaps.push(format!("ambiguous_link: {target}")),
                    Resolution::Broken => gaps.push(format!("broken_link: {target}")),
                }
            }
            if !linked {
                gaps.push("link".to_string());
            }
        }
        // Moving down has no requirements.
        _ => return Ok(gaps),
    }
    if promotes {
        broken_by_move(s, entry, &dest, to, &mut gaps);
    }
    Ok(gaps)
}

/// Links that resolve now and would not after the move.
fn broken_by_move(s: &Scan, moved: &Entry, dest: &str, to: Zone, gaps: &mut Vec<String>) {
    for other in &s.entries {
        let before = scan::outgoing(s, other);
        let after = scan::outgoing_after(s, other, &moved.path, dest);
        for ((target, was), (_, now)) in before.into_iter().zip(after) {
            let Resolution::One(was) = was else {
                continue;
            };
            let wanted = if was == moved.path { dest } else { &was };
            if now == Resolution::One(wanted.to_string()) {
                continue;
            }
            if other.path != moved.path {
                gaps.push(format!("broken_inbound: {}: {target}", other.path));
            } else if to == Zone::Workspace {
                // The Wiki rules already list every broken link of the note.
                gaps.push(format!("broken_link: {target}"));
            }
        }
    }
}

/// A gap of `promotion_gaps` as the person reads it.
fn gap_words(gap: &str) -> String {
    let (kind, about) = gap.split_once(": ").unwrap_or((gap, ""));
    match kind {
        "title" => "add a title line (# Title)".to_string(),
        "project" => "add a project (projects: name)".to_string(),
        "from_workspace" => "move it to Workspace first".to_string(),
        "link" => "link it to another note ([[note name]])".to_string(),
        "broken_link" => format!("fix the broken link {about}"),
        "ambiguous_link" => format!("the link {about} matches more than one note"),
        "other_zone" => "it is already in that zone".to_string(),
        "broken_inbound" => {
            // `path: target`; either may hold ": ", but the path ends in ".md".
            let cut = about
                .match_indices(": ")
                .find(|(at, _)| about[..*at].to_ascii_lowercase().ends_with(".md"));
            match cut {
                Some((at, sep)) => format!(
                    "moving it would break the link {} in {}",
                    &about[at + sep.len()..],
                    &about[..at]
                ),
                None => gap.to_string(),
            }
        }
        _ => gap.to_string(),
    }
}

/// The note is not the one the person, or the rules, looked at.
fn changed_before_move(path: &str) -> Refusal {
    Refusal::new(
        "hash_mismatch",
        format!("'{path}' was changed somewhere else; load the latest version before moving it"),
    )
}

/// Delete, and a move without the hash the person saw, are for a human at a terminal.
fn human_only(w: Writer) -> Result<(), Refusal> {
    match w {
        Writer::CliTty => Ok(()),
        Writer::McpAgent => Err(Refusal::new(
            "zone_forbidden",
            "the agent cannot move or delete notes",
        )),
        Writer::Ui => Err(Refusal::new(
            "zone_forbidden",
            "the app cannot delete, or move a note it has not shown",
        )),
        Writer::CliPipe => Err(Refusal::new(
            "non_interactive",
            "moving or deleting needs an interactive terminal",
        )),
    }
}

/// `pending` row with both paths, rename, `committed`. The bytes do not change.
fn relocate(
    v: &Vault,
    c: &Connection,
    w: Writer,
    action: Action,
    from: &str,
    to: &str,
    hash: &str,
) -> Result<Written, Refusal> {
    let target = v.root.join(to);
    if let Some(folder) = target.parent() {
        std::fs::create_dir_all(folder).map_err(storage)?;
    }
    let id = record::begin(
        c,
        &NewRevision {
            path: to,
            from_path: Some(from),
            hash,
            origin: None,
            writer: w,
            action,
        },
    )?;
    fault("after-pending");
    let moved = (|| {
        // The rules were checked on this content: an edit since then voids them.
        if file_hash(v, from)?.as_deref() != Some(hash) {
            return Err(match action {
                Action::Move => changed_before_move(from),
                _ => Refusal::new("hash_mismatch", format!("'{from}' changed")),
            });
        }
        // Checked under the lock; a rename would replace an existing file. The
        // second test catches names the file system folds but we do not.
        if name_taken(&target)? || target.symlink_metadata().is_ok() {
            return Err(Refusal::new(
                "target_exists",
                format!("'{to}' already exists"),
            ));
        }
        std::fs::rename(v.root.join(from), &target).map_err(storage)
    })();
    match moved {
        Ok(()) => {
            fault("after-rename");
            record::finish(c, id, "committed")?;
        }
        Err(e) => {
            record::finish(c, id, "discarded")?;
            return Err(e);
        }
    }
    Ok(Written {
        path: to.to_string(),
        hash: hash.to_string(),
        revision: id,
    })
}

pub fn move_note(v: &Vault, w: Writer, path: &str, to: Zone) -> Result<Written, Refusal> {
    human_only(w)?;
    promote(v, w, path, to, None)
}

/// A move of the note as the person saw it: the app's way, and a terminal's.
pub fn move_reviewed(
    v: &Vault,
    w: Writer,
    path: &str,
    to: Zone,
    expected_hash: &str,
) -> Result<Written, Refusal> {
    if w != Writer::Ui {
        human_only(w)?;
    }
    promote(v, w, path, to, Some(expected_hash))
}

fn promote(
    v: &Vault,
    w: Writer,
    path: &str,
    to: Zone,
    expected_hash: Option<&str>,
) -> Result<Written, Refusal> {
    v.resolve(path)?;
    let (_guard, c) = writer_session(v)?;
    let s = scan::scan(v, scan::MAX_NOTES)?;
    let hash = s
        .entries
        .iter()
        .find(|e| e.path == path)
        .map(|e| e.hash.clone())
        .ok_or_else(|| missing(path))?;
    // Before the rules: what they would say is about text the person has not seen.
    if expected_hash.is_some_and(|seen| seen != hash) {
        return Err(changed_before_move(path));
    }
    let gaps = promotion_gaps(&s, path, to)?;
    if !gaps.is_empty() {
        let mut refusal = Refusal::new(
            "requirement_unmet",
            format!(
                "'{path}' cannot move to {} yet: {}",
                to.as_str(),
                gaps.iter()
                    .map(|g| gap_words(g))
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
        );
        refusal.items = gaps;
        return Err(refusal);
    }
    let rest = path.split_once('/').map_or(path, |(_, rest)| rest);
    let dest = format!("{}/{rest}", to.as_str());
    let target = v.resolve(&dest)?;
    if name_taken(&target)? {
        return Err(Refusal::new(
            "target_exists",
            format!("'{dest}' already exists"),
        ));
    }
    relocate(v, &c, w, Action::Move, path, &dest, &hash)
}

/// Moves the note to `.trash/`. Nothing is ever removed for good.
pub fn delete(v: &Vault, w: Writer, path: &str) -> Result<Written, Refusal> {
    human_only(w)?;
    v.resolve(path)?;
    let (_guard, c) = writer_session(v)?;
    let hash = file_hash(v, path)?.ok_or_else(|| missing(path))?;
    let linked = v.root.join(".trash").symlink_metadata();
    if linked.is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Err(Refusal::new("symlink_refused", "'.trash' is a link"));
    }
    let name = path.rsplit('/').next().unwrap_or(path);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let mut dest = format!(".trash/{now}-{name}");
    let mut copy = 1;
    while v.root.join(&dest).try_exists().map_err(storage)? {
        copy += 1;
        dest = format!(".trash/{now}-{copy}-{name}");
    }
    relocate(v, &c, w, Action::Delete, path, &dest, &hash)
}

/// Where a pending move stands, judged by where the file is.
fn move_status(v: &Vault, from: &str, to: &str, hash: &str) -> Result<&'static str, Refusal> {
    let here = |rel: &str| Ok::<_, Refusal>(file_hash(v, rel)?.as_deref() == Some(hash));
    Ok(match (here(from)?, here(to)?) {
        (false, true) => "committed",
        (true, false) => "discarded",
        _ => "conflict",
    })
}

/// Unsettled conflicts, including moves not yet recovered. Read-only.
pub fn conflicts(v: &Vault, c: &Connection) -> Result<Vec<String>, Refusal> {
    let mut found = record::conflicts(c)?;
    for (_, from, to, hash) in record::pending(c)? {
        if let Some(from) = from {
            if move_status(v, &from, &to, &hash)? == "conflict" {
                found.push(to);
            }
        }
    }
    Ok(found)
}

/// Settles pending rows and returns the conflicting paths. Call under the lock.
pub fn recover(v: &Vault, c: &Connection) -> Result<Vec<String>, Refusal> {
    let mut conflicts = Vec::new();
    for (id, from, to, hash) in record::pending(c)? {
        let status = match from {
            None if file_hash(v, &to)?.as_deref() == Some(&hash) => "committed",
            None => "discarded",
            Some(from) => move_status(v, &from, &to, &hash)?,
        };
        if status == "conflict" {
            conflicts.push(to);
        }
        record::finish(c, id, status)?;
    }
    Ok(conflicts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::tmpdir;
    use crate::vault::location;
    use crate::vault::record::{sha256_hex, OriginInfo};

    fn vault(tag: &str) -> (PathBuf, Vault) {
        let base = tmpdir(tag);
        std::fs::create_dir_all(base.join("notes")).unwrap();
        let v = location::init(&base.join("home"), &base.join("notes")).unwrap();
        (base, v)
    }

    fn code<T>(r: Result<T, Refusal>) -> &'static str {
        match r {
            Ok(_) => "ok",
            Err(e) => e.code,
        }
    }

    fn read(v: &Vault, path: &str) -> String {
        std::fs::read_to_string(v.resolve(path).unwrap()).unwrap()
    }

    fn origin(v: &Vault, path: &str) -> OriginInfo {
        let c = record::open_read(&v.home, &v.id).unwrap();
        let hash = sha256_hex(read(v, path).as_bytes());
        record::origin_of(c.as_ref(), path, &hash).unwrap()
    }

    fn files(v: &Vault, zone: &str) -> usize {
        std::fs::read_dir(v.root.join(zone)).unwrap().count()
    }

    #[test]
    fn agent_creates_in_scratch() {
        let (base, v) = vault("vault-write-agent");
        let w = create(&v, Writer::McpAgent, Zone::Scratch, "idea", b"text\n").unwrap();
        assert_eq!(w.path, "Scratch/idea.md");
        let text = read(&v, &w.path);
        assert_eq!(text, "---\norigin: agent\n---\ntext\n");
        assert_eq!(w.hash, sha256_hex(text.as_bytes()));
        let info = origin(&v, &w.path);
        assert_eq!(info.origin, Origin::Agent);
        assert_eq!(info.writer.as_deref(), Some("mcp-agent"));
        assert_eq!(files(&v, "Scratch"), 1, "no temp file is left");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn agent_other_zone_is_forbidden() {
        let (base, v) = vault("vault-write-zone");
        for zone in [Zone::Workspace, Zone::Wiki] {
            assert_eq!(
                code(create(&v, Writer::McpAgent, zone, "a", b"x")),
                "zone_forbidden"
            );
            assert_eq!(
                code(create(&v, Writer::CliPipe, zone, "a", b"x")),
                "non_interactive"
            );
        }
        create(&v, Writer::CliTty, Zone::Wiki, "a", b"x").unwrap();
        let hash = sha256_hex(b"x");
        assert_eq!(
            code(update(&v, Writer::McpAgent, "Wiki/a.md", &hash, b"y")),
            "zone_forbidden"
        );
        assert_eq!(
            code(update(&v, Writer::CliPipe, "Wiki/a.md", &hash, b"y")),
            "non_interactive"
        );
        assert_eq!(read(&v, "Wiki/a.md"), "x");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn create_never_overwrites() {
        let (base, v) = vault("vault-write-exists");
        create(&v, Writer::CliTty, Zone::Scratch, "Note", b"first").unwrap();
        for name in ["Note", "note", "NOTE"] {
            assert_eq!(
                code(create(&v, Writer::CliTty, Zone::Scratch, name, b"second")),
                "exists"
            );
        }
        assert_eq!(read(&v, "Scratch/Note.md"), "first");
        assert_eq!(files(&v, "Scratch"), 1);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn limits_are_refused_before_writing() {
        let (base, v) = vault("vault-write-limits");
        let put = |content: &[u8]| create(&v, Writer::CliTty, Zone::Scratch, "n", content);
        assert_eq!(code(put(&vec![b'a'; MAX_NOTE_BYTES + 1])), "too_large");
        let projects = vec!["p"; MAX_PROJECTS + 1].join(",");
        assert_eq!(
            code(put(format!("---\nprojects: {projects}\n---\n").as_bytes())),
            "too_large"
        );
        let title = "t".repeat(201);
        assert_eq!(
            code(put(format!("---\ntitle: {title}\n---\n").as_bytes())),
            "too_large"
        );
        for anchor in ["repo:path", "repo:path:0", ":p:1", "repo::1", "path"] {
            let content = format!("---\nanchors: {anchor}\n---\n");
            assert_eq!(code(put(content.as_bytes())), "invalid_anchor", "{anchor}");
        }
        assert_eq!(
            code(create(&v, Writer::CliTty, Zone::Scratch, "a/b", b"x")),
            "invalid_name"
        );
        // The agent's origin block counts towards the limit.
        let full = vec![b'a'; MAX_NOTE_BYTES];
        assert_eq!(
            code(create(&v, Writer::McpAgent, Zone::Scratch, "n", &full)),
            "too_large"
        );
        assert_eq!(files(&v, "Scratch"), 0);
        put(&full).unwrap();
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn update_needs_current_hash() {
        let (base, v) = vault("vault-write-hash");
        let w = create(&v, Writer::CliTty, Zone::Wiki, "a", b"one").unwrap();
        assert_eq!(
            code(update(&v, Writer::CliTty, &w.path, "0", b"two")),
            "hash_mismatch"
        );
        assert_eq!(read(&v, &w.path), "one");
        assert_eq!(
            code(update(&v, Writer::CliTty, "Wiki/none.md", "0", b"x")),
            "not_found"
        );
        let next = update(&v, Writer::CliTty, &w.path, &w.hash, b"two").unwrap();
        assert_eq!(read(&v, &w.path), "two");
        assert!(next.revision > w.revision);
        assert_eq!(origin(&v, &w.path).origin, Origin::Human);
        assert_eq!(files(&v, "Wiki"), 1);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn agent_update_rules() {
        let (base, v) = vault("vault-write-rules");
        let human = create(&v, Writer::CliTty, Zone::Scratch, "human", b"mine").unwrap();
        let denied = update(&v, Writer::McpAgent, &human.path, &human.hash, b"theirs");
        assert_eq!(code(denied), "not_agent_authored");
        std::fs::write(v.root.join("Scratch/outside.md"), "o").unwrap();
        let outside = update(
            &v,
            Writer::McpAgent,
            "Scratch/outside.md",
            &sha256_hex(b"o"),
            b"x",
        );
        assert_eq!(code(outside), "not_agent_authored");

        let own = create(&v, Writer::McpAgent, Zone::Scratch, "own", b"v1\n").unwrap();
        let second = update(&v, Writer::McpAgent, &own.path, &own.hash, b"v2\n").unwrap();
        assert_eq!(read(&v, &own.path), "---\norigin: agent\n---\nv2\n");
        std::fs::write(v.resolve(&own.path).unwrap(), "edited").unwrap();
        let edited = update(
            &v,
            Writer::McpAgent,
            &own.path,
            &sha256_hex(b"edited"),
            b"v3",
        );
        assert_eq!(code(edited), "edited_outside");
        assert_eq!(read(&v, &own.path), "edited");
        let stale = update(&v, Writer::McpAgent, &own.path, &second.hash, b"v3");
        assert_eq!(code(stale), "hash_mismatch");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn pipe_write_records_unknown_origin() {
        let (base, v) = vault("vault-write-pipe");
        let content = b"---\norigin: human\n---\nx";
        let w = create(&v, Writer::CliPipe, Zone::Scratch, "p", content).unwrap();
        assert_eq!(
            read(&v, &w.path).as_bytes(),
            content,
            "core does not rewrite it"
        );
        let info = origin(&v, &w.path);
        assert_eq!(info.origin, Origin::Unknown);
        assert!(info.known);
        assert_eq!(info.writer.as_deref(), Some("cli-pipe"));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn busy_vault_refuses() {
        let (base, v) = vault("vault-write-busy");
        let held = v.lock().unwrap();
        assert_eq!(
            code(create(&v, Writer::CliTty, Zone::Scratch, "a", b"x")),
            "vault_busy"
        );
        drop(held);
        assert_eq!(files(&v, "Scratch"), 0);
        std::fs::remove_dir_all(base).unwrap();
    }

    /// An editor that does not share delete access blocks the rename.
    #[cfg(windows)]
    #[test]
    fn file_held_open_keeps_the_old_content() {
        use std::os::windows::fs::OpenOptionsExt;
        let (base, v) = vault("vault-write-held");
        let w = create(&v, Writer::CliTty, Zone::Scratch, "a", b"old").unwrap();
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(3) // FILE_SHARE_READ | FILE_SHARE_WRITE
            .open(v.resolve(&w.path).unwrap())
            .unwrap();
        assert_eq!(
            code(update(&v, Writer::CliTty, &w.path, &w.hash, b"new")),
            "storage"
        );
        drop(held);
        assert_eq!(read(&v, &w.path), "old");
        assert_eq!(files(&v, "Scratch"), 1);
        let c = record::open_read(&v.home, &v.id).unwrap().unwrap();
        assert!(record::pending(&c).unwrap().is_empty());
        drop(c);
        std::fs::remove_dir_all(base).unwrap();
    }

    fn put(v: &Vault, path: &str, content: &str) {
        let target = v.root.join(path);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(target, content).unwrap();
    }

    fn gaps(v: &Vault, path: &str, to: Zone) -> Vec<String> {
        promotion_gaps(&scan::scan(v, scan::MAX_NOTES).unwrap(), path, to).unwrap()
    }

    #[test]
    fn promotion_to_workspace_needs_title_and_project() {
        let (base, v) = vault("vault-promote-workspace");
        put(&v, "Scratch/a.md", "text");
        assert_eq!(
            gaps(&v, "Scratch/a.md", Zone::Workspace),
            ["title", "project"]
        );
        let refused = move_note(&v, Writer::CliTty, "Scratch/a.md", Zone::Workspace).unwrap_err();
        assert_eq!(refused.code, "requirement_unmet");
        assert_eq!(refused.items, ["title", "project"]);
        put(&v, "Scratch/a.md", "---\nprojects: pilot\n---\n# A\n");
        move_note(&v, Writer::CliTty, "Scratch/a.md", Zone::Workspace).unwrap();
        assert_eq!(
            read(&v, "Workspace/a.md"),
            "---\nprojects: pilot\n---\n# A\n"
        );
        assert!(!v.root.join("Scratch/a.md").exists());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn promotion_to_wiki_needs_resolved_links() {
        let (base, v) = vault("vault-promote-wiki");
        put(&v, "Scratch/s.md", "# S\n");
        assert_eq!(gaps(&v, "Scratch/s.md", Zone::Wiki), ["from_workspace"]);
        put(&v, "Workspace/w.md", "no heading\n");
        assert_eq!(gaps(&v, "Workspace/w.md", Zone::Wiki), ["title", "link"]);
        put(&v, "Workspace/w.md", "# W\n[[nowhere]] [[w]]\n");
        assert_eq!(
            gaps(&v, "Workspace/w.md", Zone::Wiki),
            ["broken_link: nowhere", "link"]
        );
        // A link in is enough.
        put(&v, "Workspace/w.md", "# W\n");
        put(&v, "Scratch/s.md", "[[W]]\n");
        assert!(gaps(&v, "Workspace/w.md", Zone::Wiki).is_empty());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn ambiguous_link_blocks_wiki() {
        let (base, v) = vault("vault-promote-ambiguous");
        put(&v, "Workspace/w.md", "# W\n[[dup]] [[one]]\n");
        put(&v, "Scratch/dup.md", "x");
        put(&v, "Wiki/dup.md", "x");
        put(&v, "Wiki/one.md", "x");
        assert_eq!(
            gaps(&v, "Workspace/w.md", Zone::Wiki),
            ["ambiguous_link: dup"]
        );
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn incomplete_scan_blocks_wiki() {
        let (base, v) = vault("vault-promote-incomplete");
        put(&v, "Workspace/a.md", "# A\n[[b]]\n");
        put(&v, "Workspace/b.md", "# B\n");
        let s = scan::scan(&v, 1).unwrap();
        let refused = promotion_gaps(&s, "Workspace/a.md", Zone::Wiki);
        assert_eq!(code(refused), "scan_incomplete");
        let big = format!("# Big\n[[b]]\n{}", "a".repeat(MAX_NOTE_BYTES));
        put(&v, "Workspace/big.md", &big);
        let all = scan::scan(&v, scan::MAX_NOTES).unwrap();
        let refused = promotion_gaps(&all, "Workspace/big.md", Zone::Wiki);
        assert_eq!(code(refused), "scan_incomplete");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn unread_links_elsewhere_block_promotion() {
        let (base, v) = vault("vault-promote-hidden");
        put(&v, "Workspace/a.md", "# A\n[[b]]\n");
        put(&v, "Wiki/b.md", "# B\n");
        put(&v, "Scratch/s.md", "---\nprojects: p\n---\n# S\n");
        let tail = "a".repeat(MAX_NOTE_BYTES);
        put(&v, "Workspace/large.md", &format!("{tail}\n[a](a.md)\n"));
        for (path, to) in [
            ("Workspace/a.md", Zone::Wiki),
            ("Scratch/s.md", Zone::Workspace),
        ] {
            assert_eq!(
                code(move_note(&v, Writer::CliTty, path, to)),
                "scan_incomplete"
            );
        }
        // Moving down has no requirements.
        move_note(&v, Writer::CliTty, "Workspace/a.md", Zone::Scratch).unwrap();
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn move_is_human_only_and_never_overwrites() {
        let (base, v) = vault("vault-move-rules");
        let own = create(
            &v,
            Writer::McpAgent,
            Zone::Scratch,
            "a",
            b"---\nprojects: p\n---\n# A\n",
        )
        .unwrap();
        let to = Zone::Workspace;
        assert_eq!(
            code(move_note(&v, Writer::McpAgent, &own.path, to)),
            "zone_forbidden"
        );
        assert_eq!(
            code(move_note(&v, Writer::CliPipe, &own.path, to)),
            "non_interactive"
        );
        assert_eq!(
            code(delete(&v, Writer::McpAgent, &own.path)),
            "zone_forbidden"
        );
        assert_eq!(
            code(delete(&v, Writer::CliPipe, &own.path)),
            "non_interactive"
        );
        put(&v, "Workspace/A.md", "other");
        assert_eq!(
            code(move_note(&v, Writer::CliTty, &own.path, to)),
            "target_exists"
        );
        assert_eq!(read(&v, "Workspace/A.md"), "other");
        assert_eq!(
            code(move_note(&v, Writer::CliTty, "Scratch/no.md", to)),
            "not_found"
        );
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn move_keeps_origin_agent() {
        let (base, v) = vault("vault-move-origin");
        let own = create(
            &v,
            Writer::McpAgent,
            Zone::Scratch,
            "a",
            b"---\nprojects: p\n---\n# A\n",
        )
        .unwrap();
        let moved = move_note(&v, Writer::CliTty, &own.path, Zone::Workspace).unwrap();
        assert_eq!(
            (moved.path.as_str(), &moved.hash),
            ("Workspace/a.md", &own.hash)
        );
        let info = origin(&v, &moved.path);
        assert_eq!(info.origin, Origin::Agent);
        assert!(!info.moved_outside);
        let back = move_note(&v, Writer::CliTty, &moved.path, Zone::Scratch).unwrap();
        update(&v, Writer::McpAgent, &back.path, &back.hash, b"again").unwrap();
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn delete_goes_to_trash() {
        let (base, v) = vault("vault-delete");
        for _ in 0..2 {
            let w = create(&v, Writer::CliTty, Zone::Wiki, "a", b"kept").unwrap();
            let gone = delete(&v, Writer::CliTty, &w.path).unwrap();
            assert!(
                gone.path.starts_with(".trash/") && gone.path.ends_with("a.md"),
                "{gone:?}"
            );
            assert_eq!(std::fs::read(v.root.join(&gone.path)).unwrap(), b"kept");
        }
        assert_eq!(files(&v, ".trash"), 2);
        assert_eq!(files(&v, "Wiki"), 0);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn recover_move() {
        // (file at source, file at destination) -> status
        for (at_from, at_to, status) in [
            (false, true, "committed"),
            (true, false, "discarded"),
            (true, true, "conflict"),
            (false, false, "conflict"),
        ] {
            let (base, v) = vault("vault-recover-move");
            let c = record::open_write(&v.home, &v.id).unwrap();
            let hash = sha256_hex(b"n");
            let id = record::begin(
                &c,
                &NewRevision {
                    path: "Workspace/a.md",
                    from_path: Some("Scratch/a.md"),
                    hash: &hash,
                    origin: None,
                    writer: Writer::CliTty,
                    action: Action::Move,
                },
            )
            .unwrap();
            if at_from {
                put(&v, "Scratch/a.md", "n");
            }
            if at_to {
                put(&v, "Workspace/a.md", "n");
            }
            let conflicts = recover(&v, &c).unwrap();
            assert_eq!(
                conflicts.len(),
                usize::from(status == "conflict"),
                "{status}"
            );
            let got: String = c
                .query_row("SELECT status FROM revisions WHERE id = ?1", [id], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(got, status);
            let expected = usize::from(status == "conflict");
            assert_eq!(record::conflicts(&c).unwrap().len(), expected);
            drop(c);
            std::fs::remove_dir_all(base).unwrap();
        }
    }

    #[test]
    fn delete_does_not_follow_a_linked_trash() {
        let (base, v) = vault("vault-delete-linked");
        let w = create(&v, Writer::CliTty, Zone::Wiki, "a", b"kept").unwrap();
        let outside = base.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        assert!(crate::testutil::link_dir(&outside, &v.root.join(".trash")));
        assert_eq!(code(delete(&v, Writer::CliTty, &w.path)), "symlink_refused");
        assert_eq!(read(&v, &w.path), "kept");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn agent_cannot_undo_a_human_restore() {
        let (base, v) = vault("vault-write-restore");
        let own = create(&v, Writer::McpAgent, Zone::Scratch, "a", b"one").unwrap();
        let first = std::fs::read(v.resolve(&own.path).unwrap()).unwrap();
        let second = update(&v, Writer::McpAgent, &own.path, &own.hash, b"two").unwrap();
        let restored = update(&v, Writer::CliTty, &own.path, &second.hash, &first).unwrap();
        assert_eq!(restored.hash, own.hash);
        let undo = update(&v, Writer::McpAgent, &own.path, &restored.hash, b"three");
        assert_eq!(code(undo), "not_agent_authored");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_vanished_vault_folder_is_not_rebuilt() {
        let (base, v) = vault("vault-write-vanished");
        std::fs::remove_dir_all(&v.root).unwrap();
        assert_eq!(
            code(create(&v, Writer::CliTty, Zone::Wiki, "a", b"x")),
            "vault_missing"
        );
        assert!(!v.root.exists());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn update_never_drops_what_a_read_could_not_show() {
        let (base, v) = vault("vault-write-cut");
        for (name, content, refusal) in [
            ("big", vec![b'a'; MAX_NOTE_BYTES + 1], "too_large"),
            ("bin", vec![0xff, 0x00], "not_utf8"),
        ] {
            let path = format!("Scratch/{name}.md");
            std::fs::write(v.root.join(&path), &content).unwrap();
            let hash = sha256_hex(&content);
            assert_eq!(
                code(update(&v, Writer::CliTty, &path, &hash, b"short")),
                refusal
            );
            assert_eq!(std::fs::read(v.root.join(&path)).unwrap(), content);
        }
        std::fs::remove_dir_all(base).unwrap();
    }

    /// APFS treats composed and decomposed names as one file.
    #[cfg(target_os = "macos")]
    #[test]
    fn move_does_not_replace_a_note_stored_decomposed() {
        let (base, v) = vault("vault-move-nfd");
        put(&v, "Workspace/Cafe\u{301}.md", "theirs");
        put(&v, "Scratch/Caf\u{e9}.md", "---\nprojects: p\n---\n# C\n");
        let moved = move_note(&v, Writer::CliTty, "Scratch/Caf\u{e9}.md", Zone::Workspace);
        assert_eq!(code(moved), "target_exists");
        assert_eq!(read(&v, "Workspace/Cafe\u{301}.md"), "theirs");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn promotion_refuses_links_that_the_move_would_break() {
        let (base, v) = vault("vault-move-links");
        put(&v, "Workspace/a.md", "# A\n[b](b.md)\n");
        put(&v, "Workspace/b.md", "x");
        assert_eq!(
            gaps(&v, "Workspace/a.md", Zone::Wiki),
            ["broken_link: b.md", "link"]
        );
        let refused = move_note(&v, Writer::CliTty, "Workspace/a.md", Zone::Wiki);
        assert_eq!(code(refused), "requirement_unmet");
        assert!(v.root.join("Workspace/a.md").is_file());

        // A link from another note to the moved one.
        put(&v, "Workspace/a.md", "# A\n[[b]]\n");
        put(&v, "Workspace/c.md", "[a](a.md)\n");
        assert_eq!(
            gaps(&v, "Workspace/a.md", Zone::Wiki),
            ["broken_inbound: Workspace/c.md: a.md"]
        );

        // Links that survive the move are fine, and moving down stays free.
        put(&v, "Workspace/a.md", "# A\n[b](/Workspace/b.md)\n");
        put(&v, "Workspace/c.md", "[[a]]\n");
        move_note(&v, Writer::CliTty, "Workspace/a.md", Zone::Wiki).unwrap();
        put(&v, "Wiki/d.md", "[e](e.md)\n");
        put(&v, "Wiki/e.md", "x");
        assert!(gaps(&v, "Wiki/d.md", Zone::Scratch).is_empty());

        put(
            &v,
            "Scratch/s.md",
            "---\nprojects: p\n---\n# S\n[t](t.md)\n",
        );
        put(&v, "Scratch/t.md", "x");
        assert_eq!(
            gaps(&v, "Scratch/s.md", Zone::Workspace),
            ["broken_link: t.md"]
        );
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn ui_writes_every_zone_as_human() {
        let (base, v) = vault("vault-ui-zones");
        for zone in Zone::ALL {
            let content = b"---\nprojects: p\n---\n# N\n";
            let w = create(&v, Writer::Ui, zone, "n", content).unwrap();
            assert_eq!(read(&v, &w.path).as_bytes(), content, "{zone:?}");
            let info = origin(&v, &w.path);
            assert_eq!(info.origin, Origin::Human, "{zone:?}");
            assert_eq!(info.writer.as_deref(), Some("ui"), "{zone:?}");
        }
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn ui_rewrites_the_agent_origin_line_only() {
        let (base, v) = vault("vault-ui-origin");
        let own = create(&v, Writer::McpAgent, Zone::Scratch, "a", b"# A\ntext\n").unwrap();
        let agent = read(&v, &own.path);
        update(&v, Writer::Ui, &own.path, &own.hash, agent.as_bytes()).unwrap();
        assert_eq!(
            read(&v, &own.path),
            agent.replace("origin: agent", "origin: human")
        );
        for (name, content) in [
            ("none", "plain\n"),
            ("else", "---\norigin: something-else\n---\nx\n"),
        ] {
            let w = create(&v, Writer::Ui, Zone::Wiki, name, content.as_bytes()).unwrap();
            assert_eq!(read(&v, &w.path), content, "{name}");
        }
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn ui_keeps_bom_and_unreadable_block() {
        let (base, v) = vault("vault-ui-bytes");
        for (name, content) in [
            ("bom", "\u{feff}---\nprojects: p\n---\n# B\n"),
            ("open", "---\norigin: agent\nno closing line\n"),
        ] {
            let w = create(&v, Writer::Ui, Zone::Scratch, name, content.as_bytes()).unwrap();
            assert_eq!(read(&v, &w.path), content, "{name}");
        }
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn agent_cannot_retake_a_note_the_ui_saved() {
        let (base, v) = vault("vault-ui-retake");
        let own = create(&v, Writer::McpAgent, Zone::Scratch, "a", b"one\n").unwrap();
        let saved = update(&v, Writer::Ui, &own.path, &own.hash, b"two\n").unwrap();
        let again = update(&v, Writer::McpAgent, &own.path, &saved.hash, b"three\n");
        assert_eq!(code(again), "not_agent_authored");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn ui_cannot_move_without_a_hash_or_delete() {
        let (base, v) = vault("vault-ui-gate");
        let w = create(&v, Writer::Ui, Zone::Wiki, "a", b"x").unwrap();
        assert_eq!(
            code(move_note(&v, Writer::Ui, &w.path, Zone::Scratch)),
            "zone_forbidden"
        );
        assert_eq!(code(delete(&v, Writer::Ui, &w.path)), "zone_forbidden");
        assert_eq!(read(&v, &w.path), "x");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_reviewed_move_needs_the_hash_shown() {
        let (base, v) = vault("vault-reviewed-hash");
        let shown = create(
            &v,
            Writer::Ui,
            Zone::Scratch,
            "a",
            b"---\nprojects: p\n---\n# A\n",
        )
        .unwrap();
        std::fs::write(
            v.root.join(&shown.path),
            "---\nprojects: p\n---\n# Edited\n",
        )
        .unwrap();
        let moved = move_reviewed(&v, Writer::Ui, &shown.path, Zone::Workspace, &shown.hash);
        assert_eq!(code(moved), "hash_mismatch");
        assert_eq!(files(&v, "Scratch"), 1);
        assert!(!v.root.join("Workspace/a.md").exists());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn ui_moves_up_and_down_with_the_same_rules() {
        let (base, v) = vault("vault-reviewed-rules");
        let bare = create(&v, Writer::Ui, Zone::Scratch, "a", b"text\n").unwrap();
        let to_workspace = move_reviewed(&v, Writer::Ui, &bare.path, Zone::Workspace, &bare.hash);
        assert_eq!(to_workspace.unwrap_err().items, ["title", "project"]);
        let to_wiki = move_reviewed(&v, Writer::Ui, &bare.path, Zone::Wiki, &bare.hash);
        assert_eq!(to_wiki.unwrap_err().items, ["from_workspace"]);

        let text = "---\nprojects: p\n---\n# B\n[[a]]\n";
        let note = create(&v, Writer::Ui, Zone::Scratch, "b", text.as_bytes()).unwrap();
        let mut at = note.path;
        for zone in [Zone::Workspace, Zone::Wiki, Zone::Scratch] {
            let moved = move_reviewed(&v, Writer::Ui, &at, zone, &note.hash).unwrap();
            assert_eq!(moved.path, format!("{}/b.md", zone.as_str()));
            assert_eq!(read(&v, &moved.path), text);
            at = moved.path;
        }
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn agent_and_pipe_cannot_use_the_reviewed_move() {
        let (base, v) = vault("vault-reviewed-gate");
        let text = b"---\nprojects: p\n---\n# A\n";
        let w = create(&v, Writer::Ui, Zone::Scratch, "a", text).unwrap();
        for (writer, refusal) in [
            (Writer::McpAgent, "zone_forbidden"),
            (Writer::CliPipe, "non_interactive"),
        ] {
            let moved = move_reviewed(&v, writer, &w.path, Zone::Workspace, &w.hash);
            assert_eq!(code(moved), refusal);
        }
        move_reviewed(&v, Writer::CliTty, &w.path, Zone::Workspace, &w.hash).unwrap();
        std::fs::remove_dir_all(base).unwrap();
    }

    fn message<T: std::fmt::Debug>(r: Result<T, Refusal>) -> String {
        r.unwrap_err().message
    }

    #[test]
    fn a_changed_note_is_refused_in_plain_words() {
        let (base, v) = vault("vault-words-hash");
        let w = create(&v, Writer::Ui, Zone::Scratch, "a", b"one").unwrap();
        assert_eq!(
            message(update(&v, Writer::Ui, &w.path, "0", b"two")),
            "'Scratch/a.md' was changed somewhere else; load the latest version first"
        );
        let moving =
            "'Scratch/a.md' was changed somewhere else; load the latest version before moving it";
        assert_eq!(
            message(move_reviewed(&v, Writer::Ui, &w.path, Zone::Workspace, "0")),
            moving
        );
        // The check right before the rename says the same.
        let c = record::open_write(&v.home, &v.id).unwrap();
        let late = relocate(
            &v,
            &c,
            Writer::Ui,
            Action::Move,
            &w.path,
            "Workspace/a.md",
            "0",
        );
        assert_eq!(message(late), moving);
        drop(c);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn missing_requirements_are_said_in_plain_words() {
        let (base, v) = vault("vault-words-gaps");
        put(&v, "Scratch/a.md", "text");
        put(&v, "Workspace/w.md", "[[nowhere]] [[dup]]\n");
        put(&v, "Scratch/dup.md", "x");
        put(&v, "Wiki/dup.md", "x");
        put(&v, "Workspace/in.md", "# In\n");
        put(&v, "Workspace/c.md", "[in](in.md)\n");
        for (path, to, says) in [
            (
                "Scratch/a.md",
                Zone::Workspace,
                "'Scratch/a.md' cannot move to Workspace yet: add a title line (# Title); add a project (projects: name)",
            ),
            (
                "Scratch/a.md",
                Zone::Wiki,
                "'Scratch/a.md' cannot move to Wiki yet: move it to Workspace first",
            ),
            (
                "Scratch/a.md",
                Zone::Scratch,
                "'Scratch/a.md' cannot move to Scratch yet: it is already in that zone",
            ),
            (
                "Workspace/w.md",
                Zone::Wiki,
                "'Workspace/w.md' cannot move to Wiki yet: add a title line (# Title); fix the broken link nowhere; the link dup matches more than one note; link it to another note ([[note name]])",
            ),
            (
                "Workspace/in.md",
                Zone::Wiki,
                "'Workspace/in.md' cannot move to Wiki yet: moving it would break the link in.md in Workspace/c.md",
            ),
        ] {
            assert_eq!(message(move_note(&v, Writer::CliTty, path, to)), says);
        }
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_link_with_a_colon_keeps_its_name() {
        assert_eq!(
            gap_words("broken_inbound: Wiki/a.MD: b: c"),
            "moving it would break the link b: c in Wiki/a.MD"
        );
    }

    #[test]
    fn an_unreadable_vault_is_said_in_plain_words() {
        let (base, v) = vault("vault-words-scan");
        put(&v, "Workspace/a.md", "# A\n[[b]]\n");
        put(&v, "Workspace/big.md", &"a".repeat(MAX_NOTE_BYTES + 1));
        assert_eq!(
            message(move_note(&v, Writer::CliTty, "Workspace/a.md", Zone::Wiki)),
            "some notes in the vault are too large or are not plain text, so links cannot be checked; fix them first"
        );
        std::fs::remove_dir_all(base).unwrap();
    }
}
