// SPDX-License-Identifier: Apache-2.0
//! The append-only record of who wrote which content, bound to its SHA-256.
//! It is authoritative: it cannot be rebuilt from the Markdown files.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use sha2::{Digest, Sha256};

use super::{Origin, Refusal, Writer};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Create,
    Update,
    Move,
    Delete,
}

pub struct NewRevision<'a> {
    pub path: &'a str,
    pub from_path: Option<&'a str>,
    pub hash: &'a str,
    pub origin: Option<Origin>,
    pub writer: Writer,
    pub action: Action,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OriginInfo {
    pub origin: Origin,
    pub writer: Option<String>,
    pub known: bool,
    pub moved_outside: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revision {
    pub id: i64,
    pub path: String,
    pub hash: String,
    pub writer: String,
    pub status: String,
}

const SCHEMA_VERSION: i64 = 1;
const BUSY: Duration = Duration::from_millis(3000);

impl Action {
    fn as_str(self) -> &'static str {
        match self {
            Action::Create => "create",
            Action::Update => "update",
            Action::Move => "move",
            Action::Delete => "delete",
        }
    }
}

fn storage(e: impl std::fmt::Display) -> Refusal {
    Refusal::new("storage", format!("vault record: {e}"))
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn db_path(home: &Path, vault_id: &str) -> PathBuf {
    home.join("vault").join(format!("{vault_id}.db"))
}

/// (`user_version`, whether any table exists).
fn state(c: &Connection) -> Result<(i64, bool), Refusal> {
    let version = c
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(storage)?;
    let tables = c
        .query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master)", [], |r| {
            r.get(0)
        })
        .map_err(storage)?;
    Ok((version, tables))
}

fn check(version: i64) -> Result<(), Refusal> {
    let code = match version {
        SCHEMA_VERSION => return Ok(()),
        v if v > SCHEMA_VERSION => "schema_ahead",
        _ => "schema_outdated",
    };
    Err(Refusal::new(
        code,
        format!("vault record schema is v{version}; this build uses v{SCHEMA_VERSION}"),
    ))
}

pub fn open_write(home: &Path, vault_id: &str) -> Result<Connection, Refusal> {
    let db = db_path(home, vault_id);
    std::fs::create_dir_all(home.join("vault")).map_err(storage)?;
    let c = Connection::open(&db).map_err(storage)?;
    c.busy_timeout(BUSY).map_err(storage)?;
    if state(&c)? == (0, false) {
        c.execute_batch(&format!(
            "BEGIN IMMEDIATE;
             CREATE TABLE IF NOT EXISTS revisions(
                 id INTEGER PRIMARY KEY, path TEXT NOT NULL, from_path TEXT,
                 hash TEXT NOT NULL, origin TEXT, writer TEXT NOT NULL,
                 action TEXT NOT NULL, at_unix INTEGER NOT NULL, status TEXT NOT NULL);
             CREATE INDEX IF NOT EXISTS revisions_hash ON revisions(hash);
             PRAGMA user_version = {SCHEMA_VERSION};
             COMMIT;"
        ))
        .map_err(storage)?;
    }
    check(state(&c)?.0)?;
    Ok(c)
}

/// `None` when there is no record yet. Never creates or changes anything.
pub fn open_read(home: &Path, vault_id: &str) -> Result<Option<Connection>, Refusal> {
    let db = db_path(home, vault_id);
    if !db.try_exists().map_err(storage)? {
        return Ok(None);
    }
    let c = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(storage)?;
    c.busy_timeout(BUSY).map_err(storage)?;
    let (version, tables) = state(&c)?;
    if (version, tables) == (0, false) {
        return Ok(None);
    }
    check(version)?;
    Ok(Some(c))
}

/// Inserts a `pending` row and returns its id.
pub fn begin(c: &Connection, r: &NewRevision) -> Result<i64, Refusal> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    c.execute(
        "INSERT INTO revisions(path, from_path, hash, origin, writer, action, at_unix, status)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pending')",
        params![
            r.path,
            r.from_path,
            r.hash,
            r.origin.map(Origin::as_str),
            r.writer.as_str(),
            r.action.as_str(),
            now
        ],
    )
    .map_err(storage)?;
    Ok(c.last_insert_rowid())
}

/// `status` is `committed`, `discarded` or `conflict`.
pub fn finish(c: &Connection, id: i64, status: &str) -> Result<(), Refusal> {
    c.execute(
        "UPDATE revisions SET status = ?2 WHERE id = ?1 AND status = 'pending'",
        params![id, status],
    )
    .map_err(storage)?;
    Ok(())
}

pub fn origin_of(c: Option<&Connection>, path: &str, hash: &str) -> Result<OriginInfo, Refusal> {
    let unknown = OriginInfo {
        origin: Origin::Unknown,
        writer: None,
        known: false,
        moved_outside: false,
    };
    let Some(c) = c else {
        return Ok(unknown);
    };
    let first: Option<(Option<String>, String)> = c
        .query_row(
            "SELECT origin, writer FROM revisions
             WHERE hash = ?1 AND action IN ('create', 'update')
               AND (status = 'committed' OR (status = 'pending' AND path = ?2))
             ORDER BY id LIMIT 1",
            params![hash, path],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(storage)?;
    let Some((origin, writer)) = first else {
        return Ok(unknown);
    };
    // A pending row at this path is a write or move still to be settled, not a move outside.
    let here: bool = c
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM revisions
             WHERE hash = ?1 AND path = ?2 AND status IN ('committed', 'pending'))",
            params![hash, path],
            |r| r.get(0),
        )
        .map_err(storage)?;
    Ok(OriginInfo {
        origin: parse_origin(origin.as_deref()),
        writer: Some(writer),
        known: true,
        moved_outside: !here,
    })
}

/// Who last wrote exactly these bytes.
pub fn latest_origin(c: &Connection, hash: &str) -> Result<Origin, Refusal> {
    let origin: Option<Option<String>> = c
        .query_row(
            "SELECT origin FROM revisions WHERE hash = ?1 AND status = 'committed'
             AND action IN ('create', 'update') ORDER BY id DESC LIMIT 1",
            [hash],
            |r| r.get(0),
        )
        .optional()
        .map_err(storage)?;
    Ok(parse_origin(origin.flatten().as_deref()))
}

fn parse_origin(text: Option<&str>) -> Origin {
    match text {
        Some("human") => Origin::Human,
        Some("agent") => Origin::Agent,
        _ => Origin::Unknown,
    }
}

/// One committed row, as the history of a note shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryRow {
    pub revision: i64,
    pub at_unix: i64,
    pub action: String,
    pub path: String,
    pub from_path: Option<String>,
    pub writer: String,
    /// `None` on move and delete rows: they do not change the text.
    pub origin: Option<String>,
    pub hash: String,
}

/// The committed rows of the note now at `path`, newest first, followed back
/// through its moves; `true` when there are more than `limit`.
pub fn history(
    c: &Connection,
    path: &str,
    limit: usize,
) -> Result<(Vec<HistoryRow>, bool), Refusal> {
    let mut statement = c
        .prepare(
            "SELECT id, at_unix, action, path, from_path, writer, origin, hash
             FROM revisions WHERE status = 'committed' ORDER BY id DESC",
        )
        .map_err(storage)?;
    let rows = statement
        .query_map([], |r| {
            Ok(HistoryRow {
                revision: r.get(0)?,
                at_unix: r.get(1)?,
                action: r.get(2)?,
                path: r.get(3)?,
                from_path: r.get(4)?,
                writer: r.get(5)?,
                origin: r.get(6)?,
                hash: r.get(7)?,
            })
        })
        .map_err(storage)?;
    let mut current = path.to_string();
    let mut found = Vec::new();
    for row in rows {
        let row = row.map_err(storage)?;
        if row.path != current {
            // Moved or deleted away: whatever is older belongs to another note.
            if row.from_path.as_deref() == Some(current.as_str()) {
                break;
            }
            continue;
        }
        if found.len() == limit {
            return Ok((found, true));
        }
        let created = row.action == Action::Create.as_str();
        if let Some(from) = &row.from_path {
            current.clone_from(from);
        }
        found.push(row);
        if created {
            break;
        }
    }
    Ok((found, false))
}

/// The latest committed row that ends at `path`.
pub fn last_revision(c: &Connection, path: &str) -> Result<Option<Revision>, Refusal> {
    c.query_row(
        "SELECT id, path, hash, writer, status FROM revisions
         WHERE path = ?1 AND status = 'committed' ORDER BY id DESC LIMIT 1",
        [path],
        |r| {
            Ok(Revision {
                id: r.get(0)?,
                path: r.get(1)?,
                hash: r.get(2)?,
                writer: r.get(3)?,
                status: r.get(4)?,
            })
        },
    )
    .optional()
    .map_err(storage)
}

/// Pending rows as (id, from, to, hash).
#[allow(clippy::type_complexity)]
pub fn pending(c: &Connection) -> Result<Vec<(i64, Option<String>, String, String)>, Refusal> {
    let mut statement = c
        .prepare(
            "SELECT id, from_path, path, hash FROM revisions WHERE status = 'pending' ORDER BY id",
        )
        .map_err(storage)?;
    let rows = statement
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .map_err(storage)?;
    rows.collect::<Result<_, _>>().map_err(storage)
}

/// Paths of conflicting moves that no later committed row has settled.
pub fn conflicts(c: &Connection) -> Result<Vec<String>, Refusal> {
    let mut statement = c
        .prepare(
            "SELECT r.path FROM revisions r WHERE r.status = 'conflict' AND NOT EXISTS(
                 SELECT 1 FROM revisions l WHERE l.id > r.id AND l.status = 'committed'
                 AND (l.path IN (r.path, r.from_path) OR l.from_path IN (r.path, r.from_path)))
             ORDER BY r.id",
        )
        .map_err(storage)?;
    let rows = statement.query_map([], |r| r.get(0)).map_err(storage)?;
    rows.collect::<Result<_, _>>().map_err(storage)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::tmpdir;

    const ID: &str = "0123456789abcdef";

    fn row<'a>(path: &'a str, hash: &'a str, origin: Origin) -> NewRevision<'a> {
        NewRevision {
            path,
            from_path: None,
            hash,
            origin: Some(origin),
            writer: match origin {
                Origin::Agent => Writer::McpAgent,
                _ => Writer::CliTty,
            },
            action: Action::Create,
        }
    }

    fn add(c: &Connection, r: &NewRevision, status: &str) -> i64 {
        let id = begin(c, r).unwrap();
        if status != "pending" {
            finish(c, id, status).unwrap();
        }
        id
    }

    #[test]
    fn hashes_with_sha256() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn no_row_is_unknown() {
        let home = tmpdir("vault-record-none");
        assert!(open_read(&home, ID).unwrap().is_none());
        assert_eq!(std::fs::read_dir(&home).unwrap().count(), 0);
        let c = open_write(&home, ID).unwrap();
        for conn in [None, Some(&c)] {
            let info = origin_of(conn, "Wiki/a.md", "h").unwrap();
            assert_eq!(info.origin, Origin::Unknown);
            assert!(!info.known && !info.moved_outside && info.writer.is_none());
        }
        assert!(db_path(&home, ID).is_file());
        drop(c);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn committed_hash_is_known_under_any_path() {
        let home = tmpdir("vault-record-committed");
        let c = open_write(&home, ID).unwrap();
        let id = add(&c, &row("Scratch/a.md", "h", Origin::Agent), "committed");
        let here = origin_of(Some(&c), "Scratch/a.md", "h").unwrap();
        assert_eq!(here.origin, Origin::Agent);
        assert_eq!(here.writer.as_deref(), Some("mcp-agent"));
        assert!(here.known && !here.moved_outside);
        let elsewhere = origin_of(Some(&c), "Wiki/a.md", "h").unwrap();
        assert!(elsewhere.known && elsewhere.moved_outside);
        let last = last_revision(&c, "Scratch/a.md").unwrap().unwrap();
        assert_eq!(
            (last.id, last.hash.as_str(), last.status.as_str()),
            (id, "h", "committed")
        );
        assert!(last_revision(&c, "Wiki/a.md").unwrap().is_none());
        drop(c);
        let reader = open_read(&home, ID).unwrap().unwrap();
        assert!(origin_of(Some(&reader), "Scratch/a.md", "h").unwrap().known);
        drop(reader);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn pending_counts_only_at_its_path() {
        let home = tmpdir("vault-record-pending");
        let c = open_write(&home, ID).unwrap();
        let id = add(&c, &row("Scratch/a.md", "h", Origin::Agent), "pending");
        let here = origin_of(Some(&c), "Scratch/a.md", "h").unwrap();
        assert!(here.known && !here.moved_outside);
        assert!(!origin_of(Some(&c), "Scratch/b.md", "h").unwrap().known);
        assert!(last_revision(&c, "Scratch/a.md").unwrap().is_none());
        assert_eq!(
            pending(&c).unwrap(),
            [(id, None, "Scratch/a.md".to_string(), "h".to_string())]
        );
        drop(c);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn discarded_never_counts() {
        let home = tmpdir("vault-record-discarded");
        let c = open_write(&home, ID).unwrap();
        add(&c, &row("Scratch/a.md", "h", Origin::Human), "discarded");
        add(&c, &row("Scratch/a.md", "h", Origin::Human), "conflict");
        assert!(!origin_of(Some(&c), "Scratch/a.md", "h").unwrap().known);
        assert!(pending(&c).unwrap().is_empty());
        drop(c);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn earliest_writer_wins() {
        let home = tmpdir("vault-record-earliest");
        let c = open_write(&home, ID).unwrap();
        add(&c, &row("Scratch/a.md", "h", Origin::Agent), "committed");
        add(&c, &row("Wiki/b.md", "h", Origin::Human), "committed");
        let info = origin_of(Some(&c), "Wiki/b.md", "h").unwrap();
        assert_eq!(info.origin, Origin::Agent);
        assert!(!info.moved_outside);
        drop(c);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn move_rows_carry_no_origin() {
        let home = tmpdir("vault-record-move");
        let c = open_write(&home, ID).unwrap();
        add(&c, &row("Scratch/a.md", "h", Origin::Agent), "committed");
        let moved = NewRevision {
            from_path: Some("Scratch/a.md"),
            origin: None,
            writer: Writer::CliTty,
            action: Action::Move,
            ..row("Workspace/a.md", "h", Origin::Human)
        };
        add(&c, &moved, "committed");
        let info = origin_of(Some(&c), "Workspace/a.md", "h").unwrap();
        assert_eq!(info.origin, Origin::Agent);
        assert!(!info.moved_outside);
        drop(c);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn newer_schema_refused() {
        let home = tmpdir("vault-record-schema");
        drop(open_write(&home, ID).unwrap());
        let db = db_path(&home, ID);
        for (version, code) in [(99, "schema_ahead"), (0, "schema_outdated")] {
            let raw = Connection::open(&db).unwrap();
            raw.execute_batch(&format!("PRAGMA user_version = {version}"))
                .unwrap();
            drop(raw);
            let before = std::fs::read(&db).unwrap();
            assert_eq!(
                open_write(&home, ID).map(drop).map_err(|r| r.code),
                Err(code)
            );
            assert_eq!(
                open_read(&home, ID).map(drop).map_err(|r| r.code),
                Err(code)
            );
            assert_eq!(std::fs::read(&db).unwrap(), before);
        }
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn history_is_bounded_and_says_so() {
        let home = tmpdir("vault-record-history");
        let c = open_write(&home, ID).unwrap();
        c.execute_batch("BEGIN").unwrap();
        for _ in 0..1001 {
            add(&c, &row("Scratch/a.md", "h", Origin::Human), "committed");
        }
        c.execute_batch("COMMIT").unwrap();
        // `create` ends a walk, so all but the oldest are updates.
        c.execute_batch("UPDATE revisions SET action = 'update' WHERE id > 1")
            .unwrap();
        let (rows, more) = history(&c, "Scratch/a.md", 1000).unwrap();
        assert_eq!((rows.len(), more), (1000, true));
        assert!(rows[0].revision > rows[999].revision);
        let (rows, more) = history(&c, "Scratch/a.md", 1001).unwrap();
        assert_eq!((rows.len(), more), (1001, false));
        drop(c);
        std::fs::remove_dir_all(home).unwrap();
    }
}
