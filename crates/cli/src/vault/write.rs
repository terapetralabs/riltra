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
        Writer::CliTty => Origin::Human,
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

/// The bytes to store: the agent's `origin` added, limits and anchors checked.
fn prepare(w: Writer, name: &str, content: &[u8]) -> Result<Vec<u8>, Refusal> {
    let bytes = match w {
        Writer::McpAgent => set_origin(content, Origin::Agent),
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
    if record::origin_of(Some(c), path, &last.hash)?.origin != Origin::Agent {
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
    let current = file_hash(v, path)?.ok_or_else(|| missing(path))?;
    let mismatch = || {
        Refusal::new(
            "hash_mismatch",
            format!("'{path}' changed; read it again before updating"),
        )
    };
    if current != expected_hash {
        return Err(mismatch());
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

/// Settles pending rows and returns the conflicting paths. Call under the lock.
pub fn recover(v: &Vault, c: &Connection) -> Result<Vec<String>, Refusal> {
    let mut conflicts = Vec::new();
    for (id, from, to, hash) in record::pending(c)? {
        let here = |rel: &str| Ok::<_, Refusal>(file_hash(v, rel)?.as_deref() == Some(&hash));
        let status = match from {
            None if here(&to)? => "committed",
            None => "discarded",
            Some(from) => match (here(&from)?, here(&to)?) {
                (false, true) => "committed",
                (true, false) => "discarded",
                _ => {
                    conflicts.push(to.clone());
                    "conflict"
                }
            },
        };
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
}
