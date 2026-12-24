// SPDX-License-Identifier: Apache-2.0
//! Backup, verify and restore: `notes/`, `record.db` and `manifest.json`.

use std::io::Write;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

use super::location::{self, Vault};
use super::{record, write, Refusal, Zone};
use crate::json;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VerifyReport {
    pub matched: usize,
    pub without_record: Vec<String>,
    pub changed_during_backup: Vec<String>,
}

fn storage(e: impl std::fmt::Display) -> Refusal {
    Refusal::new("storage", format!("vault backup: {e}"))
}

fn mismatch(why: impl Into<String>) -> Refusal {
    Refusal::new("manifest_mismatch", why)
}

struct Manifest {
    vault_id: String,
    /// (path, SHA-256), in path order.
    files: Vec<(String, String)>,
    last_revision: i64,
    changed_during_backup: Vec<String>,
}

fn manifest_json(m: &Manifest) -> String {
    let files: Vec<String> = m
        .files
        .iter()
        .map(|(path, hash)| {
            format!(
                "{{\"path\":\"{}\",\"sha256\":\"{}\"}}",
                json::escape(path),
                json::escape(hash)
            )
        })
        .collect();
    let changed: Vec<String> = m
        .changed_during_backup
        .iter()
        .map(|path| format!("\"{}\"", json::escape(path)))
        .collect();
    format!(
        "{{\"vault_id\":\"{}\",\"last_revision\":{},\"files\":[{}],\"changed_during_backup\":[{}]}}",
        json::escape(&m.vault_id),
        m.last_revision,
        files.join(","),
        changed.join(",")
    )
}

/// A manifest path is relative, `.md`, and cannot leave its folder. `:` and
/// `\` are ordinary characters in a file name except on Windows.
fn safe_path(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".md")
        && path.split('/').all(|part| {
            let drive_or_separator = cfg!(windows) && part.contains(['\\', ':']);
            !part.is_empty() && part != "." && part != ".." && !drive_or_separator
        })
}

fn read_manifest(src: &Path) -> Result<Manifest, Refusal> {
    let bad = || mismatch("manifest.json is missing or not readable");
    let text = std::fs::read_to_string(src.join("manifest.json")).map_err(|_| bad())?;
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|_| bad())?;
    let text_of = |v: &serde_json::Value| v.as_str().map(str::to_string);
    let files = value["files"]
        .as_array()
        .and_then(|files| {
            files
                .iter()
                .map(|f| Some((text_of(&f["path"])?, text_of(&f["sha256"])?)))
                .collect::<Option<Vec<_>>>()
        })
        .ok_or_else(bad)?;
    let changed = value["changed_during_backup"]
        .as_array()
        .and_then(|c| c.iter().map(text_of).collect::<Option<Vec<_>>>())
        .ok_or_else(bad)?;
    let manifest = Manifest {
        vault_id: text_of(&value["vault_id"]).ok_or_else(bad)?,
        files,
        last_revision: value["last_revision"].as_i64().ok_or_else(bad)?,
        changed_during_backup: changed,
    };
    if !location::is_id(&manifest.vault_id) || !manifest.files.iter().all(|f| safe_path(&f.0)) {
        return Err(bad());
    }
    Ok(manifest)
}

/// Every `.md` file under `root`, `.trash` included, as sorted relative paths.
/// Other dot entries and symlinks are left out.
fn markdown(root: &Path) -> Result<Vec<String>, Refusal> {
    let mut found = Vec::new();
    let mut folders = vec![String::new()];
    while let Some(folder) = folders.pop() {
        for item in std::fs::read_dir(root.join(&folder)).map_err(storage)? {
            let item = item.map_err(storage)?;
            let kind = item.file_type().map_err(storage)?;
            let name = item
                .file_name()
                .into_string()
                .map_err(|_| storage("a file name is not UTF-8"))?;
            if name.starts_with('.') && name != ".trash" {
                continue;
            }
            if kind.is_symlink() {
                // A backup that silently left notes out would be worse than none.
                let hidden_notes = name == ".trash"
                    || name.to_ascii_lowercase().ends_with(".md")
                    || item.path().is_dir();
                if hidden_notes {
                    return Err(Refusal::new(
                        "symlink_refused",
                        format!("'{folder}/{name}' is a link; a backup cannot include it"),
                    ));
                }
                continue;
            }
            let path = if folder.is_empty() {
                name
            } else {
                format!("{folder}/{name}")
            };
            if kind.is_dir() {
                folders.push(path);
            } else if kind.is_file() && path.to_ascii_lowercase().ends_with(".md") {
                found.push(path);
            }
        }
    }
    found.sort();
    Ok(found)
}

fn put(target: &Path, bytes: &[u8]) -> Result<(), Refusal> {
    if let Some(folder) = target.parent() {
        std::fs::create_dir_all(folder).map_err(storage)?;
    }
    let mut file = std::fs::File::create_new(target).map_err(storage)?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(storage)
}

/// Which backed-up files the record knows.
fn report(db: &Path, m: &Manifest) -> Result<VerifyReport, Refusal> {
    let broken = |e: rusqlite::Error| mismatch(format!("record.db: {e}"));
    let c = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(broken)?;
    let check: String = c
        .query_row("PRAGMA quick_check", [], |r| r.get(0))
        .map_err(broken)?;
    let last: i64 = c
        .query_row("SELECT COALESCE(MAX(id), 0) FROM revisions", [], |r| {
            r.get(0)
        })
        .map_err(broken)?;
    if check != "ok" || last != m.last_revision {
        return Err(mismatch("record.db does not match the manifest"));
    }
    let mut out = VerifyReport {
        changed_during_backup: m.changed_during_backup.clone(),
        ..VerifyReport::default()
    };
    for (path, hash) in &m.files {
        if record::origin_of(Some(&c), path, hash)?.known {
            out.matched += 1;
        } else {
            out.without_record.push(path.clone());
        }
    }
    Ok(out)
}

/// Copies the notes and the record into `out`.
fn copy_into(v: &Vault, c: &Connection, out: &Path) -> Result<VerifyReport, Refusal> {
    let notes = out.join("notes");
    std::fs::create_dir_all(&notes).map_err(storage)?;
    let mut files = Vec::new();
    for path in markdown(&v.root)? {
        let bytes = std::fs::read(v.root.join(&path)).map_err(storage)?;
        put(&notes.join(&path), &bytes)?;
        files.push((path, record::sha256_hex(&bytes)));
    }
    // What an editor saved while we were copying.
    let mut now = markdown(&v.root)?;
    let mut changed = Vec::new();
    for (path, hash) in &files {
        now.retain(|p| p != path);
        let same =
            std::fs::read(v.root.join(path)).is_ok_and(|bytes| record::sha256_hex(&bytes) == *hash);
        if !same {
            changed.push(path.clone());
        }
    }
    changed.append(&mut now);
    let db = out.join("record.db");
    let db_text = db
        .to_str()
        .ok_or_else(|| storage("the path is not UTF-8"))?;
    c.execute("VACUUM INTO ?1", [db_text]).map_err(storage)?;
    let last_revision = c
        .query_row("SELECT COALESCE(MAX(id), 0) FROM revisions", [], |r| {
            r.get(0)
        })
        .map_err(storage)?;
    let manifest = Manifest {
        vault_id: v.id.clone(),
        files,
        last_revision,
        changed_during_backup: changed,
    };
    put(
        &out.join("manifest.json"),
        manifest_json(&manifest).as_bytes(),
    )?;
    report(&db, &manifest)
}

/// The absolute form of a path that may not exist yet.
fn resolved(path: &Path) -> Result<PathBuf, Refusal> {
    let mut rest = Vec::new();
    let mut at = path.to_path_buf();
    loop {
        if let Ok(mut real) = at.canonicalize() {
            real.extend(rest.iter().rev());
            return Ok(real);
        }
        match (at.parent(), at.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_os_string());
                at = if parent.as_os_str().is_empty() {
                    PathBuf::from(".")
                } else {
                    parent.to_path_buf()
                };
            }
            // A `..` behind a missing folder: where it leads cannot be checked.
            _ => {
                return Err(Refusal::new(
                    "not_a_folder",
                    "the folder path cannot be resolved; remove '..' from it",
                ))
            }
        }
    }
}

/// Writes a new folder `dest`, under the vault's write lock.
pub fn backup(v: &Vault, dest: &Path) -> Result<VerifyReport, Refusal> {
    let target = resolved(dest)?;
    if target.starts_with(&v.root) {
        return Err(Refusal::new(
            "not_a_folder",
            "the backup folder cannot be inside the vault",
        ));
    }
    if target.try_exists().map_err(storage)? {
        return Err(Refusal::new(
            "target_not_empty",
            "the backup folder already exists",
        ));
    }
    let _guard = v.lock()?;
    let c = record::open_write(&v.home, &v.id)?;
    write::recover(v, &c)?;
    let mut name = target
        .file_name()
        .ok_or_else(|| storage("the backup folder has no name"))?
        .to_os_string();
    name.push(format!(".riltra-partial-{}", std::process::id()));
    let partial = target.with_file_name(name);
    std::fs::create_dir_all(&partial).map_err(storage)?;
    let copied = copy_into(v, &c, &partial).and_then(|report| {
        std::fs::rename(&partial, &target)
            .map_err(storage)
            .map(|()| report)
    });
    if copied.is_err() {
        // Only what this call created.
        let _ = std::fs::remove_dir_all(&partial);
    }
    copied
}

/// The manifest and report of a backup whose notes match its manifest.
fn checked(src: &Path) -> Result<(Manifest, VerifyReport), Refusal> {
    let manifest = read_manifest(src)?;
    let notes = src.join("notes");
    let present = markdown(&notes).map_err(|e| mismatch(e.message))?;
    let listed: Vec<&String> = manifest.files.iter().map(|f| &f.0).collect();
    if !present.iter().eq(listed) {
        return Err(mismatch("the notes are not the ones the manifest lists"));
    }
    for (path, hash) in &manifest.files {
        let bytes = std::fs::read(notes.join(path)).map_err(|e| mismatch(e.to_string()))?;
        if record::sha256_hex(&bytes) != *hash {
            return Err(mismatch(format!("'{path}' differs from the manifest")));
        }
    }
    let report = report(&src.join("record.db"), &manifest)?;
    Ok((manifest, report))
}

/// Recomputes every hash in the backup. Read-only.
pub fn verify(src: &Path) -> Result<VerifyReport, Refusal> {
    checked(src).map(|(_, report)| report)
}

/// Restores into an empty folder and makes it the vault. Removes nothing.
pub fn restore(home: &Path, src: &Path, folder: &Path) -> Result<Vault, Refusal> {
    let (manifest, _) = checked(src)?;
    let target = resolved(folder)?;
    let not_empty = || Refusal::new("target_not_empty", "restore needs an empty folder");
    match std::fs::read_dir(&target) {
        Ok(mut items) => {
            if items.next().is_some() {
                return Err(not_empty());
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err(not_empty()),
    }
    location::refuse_repositories(home, &target)?;
    // It saves the preference too, so it takes the same turn as a setup.
    let _setup = location::lock_home(home)?;
    let db = record::db_path(home, &manifest.vault_id);
    if db.try_exists().map_err(storage)? {
        return Err(Refusal::new(
            "exists",
            format!(
                "a record for this vault is already here: {}; move it away to restore",
                db.display()
            ),
        ));
    }
    std::fs::create_dir_all(&target).map_err(storage)?;
    let root = target.canonicalize().map_err(storage)?;
    let v = Vault {
        home: home.to_path_buf(),
        root,
        id: manifest.vault_id.clone(),
    };
    let _guard = v.lock()?;
    for zone in Zone::ALL {
        std::fs::create_dir_all(v.root.join(zone.as_str())).map_err(storage)?;
    }
    for (path, _) in &manifest.files {
        let bytes = std::fs::read(src.join("notes").join(path)).map_err(storage)?;
        put(&v.root.join(path), &bytes)?;
    }
    put(
        &v.root.join(location::MARKER),
        format!("{}\n", v.id).as_bytes(),
    )?;
    let bytes = std::fs::read(src.join("record.db")).map_err(storage)?;
    put(&db, &bytes)?;
    let root_text = v
        .root
        .to_str()
        .ok_or_else(|| storage("the path is not UTF-8"))?;
    location::save_preference(home, &v.id, root_text)?;
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::tmpdir;
    use crate::vault::record::sha256_hex;
    use crate::vault::{Origin, Writer};

    fn vault(tag: &str) -> (PathBuf, Vault) {
        let base = tmpdir(tag);
        std::fs::create_dir_all(base.join("notes")).unwrap();
        let v = location::init(&base.join("home"), &base.join("notes")).unwrap();
        write::create(&v, Writer::McpAgent, Zone::Scratch, "a", b"agent\n").unwrap();
        std::fs::write(v.root.join("Wiki/hand.md"), "by hand\n").unwrap();
        (base, v)
    }

    fn code<T>(r: Result<T, Refusal>) -> &'static str {
        match r {
            Ok(_) => "ok",
            Err(e) => e.code,
        }
    }

    #[test]
    fn round_trip_keeps_origin() {
        let (base, v) = vault("vault-backup-trip");
        let out = base.join("out");
        let report = backup(&v, &out).unwrap();
        assert_eq!(report.matched, 1);
        assert_eq!(report.without_record, ["Wiki/hand.md"]);
        assert!(report.changed_during_backup.is_empty());
        assert_eq!(verify(&out).unwrap(), report);

        let home = base.join("other-home");
        let target = base.join("restored");
        let restored = restore(&home, &out, &target).unwrap();
        assert_eq!(restored.id, v.id);
        assert_eq!(location::open(&home).unwrap().root, restored.root);
        let bytes = std::fs::read(target.join("Scratch/a.md")).unwrap();
        let c = record::open_read(&home, &v.id).unwrap().unwrap();
        let info = record::origin_of(Some(&c), "Scratch/a.md", &sha256_hex(&bytes)).unwrap();
        assert_eq!(info.origin, Origin::Agent);
        drop(c);
        assert!(v.root.join("Scratch/a.md").is_file(), "the original stays");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn dest_exists_or_inside_the_vault_is_refused() {
        let (base, v) = vault("vault-backup-dest");
        let out = base.join("out");
        std::fs::create_dir_all(&out).unwrap();
        assert_eq!(code(backup(&v, &out)), "target_not_empty");
        assert_eq!(
            code(backup(&v, &v.root.join("Scratch/out"))),
            "not_a_folder"
        );
        assert!(!v.root.join("Scratch/out").exists());
        std::fs::remove_dir_all(base).unwrap();
    }

    /// `..` behind a missing folder must not slip past the containment checks.
    #[test]
    fn dest_through_a_missing_parent_stays_out_of_the_vault() {
        let (base, v) = vault("vault-backup-dotdot");
        let sneaky = v.root.join("missing").join("..").join("out");
        assert_eq!(code(backup(&v, &sneaky)), "not_a_folder");
        assert!(!v.root.join("out").exists() && !v.root.join("missing").exists());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn busy_vault_is_refused() {
        let (base, v) = vault("vault-backup-busy");
        let held = v.lock().unwrap();
        assert_eq!(code(backup(&v, &base.join("out"))), "vault_busy");
        drop(held);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn tampered_note_or_manifest_is_mismatch() {
        let (base, v) = vault("vault-backup-tamper");
        let out = base.join("out");
        backup(&v, &out).unwrap();
        let manifest = std::fs::read_to_string(out.join("manifest.json")).unwrap();
        let home = base.join("other-home");
        let target = base.join("restored");

        std::fs::write(out.join("notes/Wiki/hand.md"), "changed").unwrap();
        assert_eq!(code(verify(&out)), "manifest_mismatch");
        assert_eq!(code(restore(&home, &out, &target)), "manifest_mismatch");
        std::fs::write(out.join("notes/Wiki/hand.md"), "by hand\n").unwrap();
        std::fs::write(out.join("notes/Wiki/extra.md"), "x").unwrap();
        assert_eq!(code(verify(&out)), "manifest_mismatch");
        std::fs::remove_file(out.join("notes/Wiki/extra.md")).unwrap();
        verify(&out).unwrap();

        let escaped = manifest.replace("Wiki/hand.md", "../hand.md");
        std::fs::write(out.join("manifest.json"), escaped).unwrap();
        assert_eq!(code(verify(&out)), "manifest_mismatch");
        std::fs::write(out.join("manifest.json"), "{").unwrap();
        assert_eq!(code(verify(&out)), "manifest_mismatch");
        assert!(!target.exists() && !home.exists());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn restore_target_not_empty() {
        let (base, v) = vault("vault-backup-full");
        let out = base.join("out");
        backup(&v, &out).unwrap();
        let target = base.join("restored");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("mine.md"), "mine").unwrap();
        let home = base.join("other-home");
        assert_eq!(code(restore(&home, &out, &target)), "target_not_empty");
        assert_eq!(std::fs::read_dir(&target).unwrap().count(), 1);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn existing_record_not_overwritten() {
        let (base, v) = vault("vault-backup-record");
        let out = base.join("out");
        backup(&v, &out).unwrap();
        let db = record::db_path(&v.home, &v.id);
        let before = std::fs::read(&db).unwrap();
        let target = base.join("restored");
        assert_eq!(code(restore(&v.home, &out, &target)), "exists");
        assert_eq!(std::fs::read(&db).unwrap(), before);
        assert_eq!(location::open(&v.home).unwrap().root, v.root);
        assert!(!target.exists());
        std::fs::remove_dir_all(base).unwrap();
    }

    /// Fails after some notes are copied: the second note cannot be read.
    #[test]
    fn failed_backup_leaves_no_partial_output() {
        let (base, v) = vault("vault-backup-partial");
        let note = v.root.join("Wiki/hand.md");
        #[cfg(windows)]
        let held = {
            use std::os::windows::fs::OpenOptionsExt;
            let mut open = std::fs::OpenOptions::new();
            open.read(true).share_mode(0).open(&note).unwrap()
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&note, std::fs::Permissions::from_mode(0o000)).unwrap();
        }
        // Root reads it anyway; there is nothing to express then.
        if std::fs::read(&note).is_err() {
            let before = std::fs::read_dir(&base).unwrap().count();
            assert_eq!(code(backup(&v, &base.join("out"))), "storage");
            assert_eq!(std::fs::read_dir(&base).unwrap().count(), before);
        }
        #[cfg(windows)]
        drop(held);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&note, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn linked_folders_stop_the_backup() {
        let (base, v) = vault("vault-backup-linked");
        let outside = base.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        assert!(crate::testutil::link_dir(
            &outside,
            &v.root.join("Wiki/linked")
        ));
        assert_eq!(code(backup(&v, &base.join("out"))), "symlink_refused");
        assert!(!base.join("out").exists());
        std::fs::remove_dir_all(base).unwrap();
    }

    /// A name the backup accepts must be one that verify accepts too.
    #[cfg(unix)]
    #[test]
    fn a_colon_in_a_name_survives_the_round_trip() {
        let (base, v) = vault("vault-backup-colon");
        std::fs::write(v.root.join("Wiki/9:30.md"), "x").unwrap();
        let out = base.join("out");
        let report = backup(&v, &out).unwrap();
        assert_eq!(verify(&out).unwrap(), report);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn restore_waits_its_turn_with_a_vault_setup() {
        let (base, v) = vault("vault-backup-setup-lock");
        let out = base.join("out");
        backup(&v, &out).unwrap();
        let (home, target) = (base.join("other-home"), base.join("restored"));
        let held = location::lock_home(&home).unwrap();
        assert_eq!(code(restore(&home, &out, &target)), "vault_busy");
        assert!(!target.exists() && !home.join("vault.json").exists());
        drop(held);
        restore(&home, &out, &target).unwrap();
        std::fs::remove_dir_all(base).unwrap();
    }
}
