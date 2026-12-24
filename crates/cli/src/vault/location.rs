// SPDX-License-Identifier: Apache-2.0
//! Where the vault is: init, open, the marker file, path containment and the
//! write lock.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, ErrorCode};

use super::{record, Refusal, Zone};
use crate::{json, paths, registry};

pub const MARKER: &str = ".riltra-vault";

#[derive(Debug, Clone)]
pub struct Vault {
    pub home: PathBuf,
    pub root: PathBuf,
    pub id: String,
}

/// Held for one write operation. A crash releases the lock with the process.
#[derive(Debug)]
pub struct Guard {
    _conn: Connection,
}

struct Preference {
    id: String,
    path: PathBuf,
}

fn storage(e: impl std::fmt::Display) -> Refusal {
    Refusal::new("storage", e.to_string())
}

fn io_refusal(e: &io::Error, missing: &'static str, what: &str) -> Refusal {
    let code = match e.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => missing,
        io::ErrorKind::PermissionDenied => "unreadable",
        _ => "storage",
    };
    Refusal::new(code, format!("{what}: {e}"))
}

pub(super) fn is_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The marker's content, `None` when there is no marker.
fn marker(root: &Path) -> Result<Option<String>, Refusal> {
    match std::fs::read_to_string(root.join(MARKER)) {
        Ok(text) => Ok(Some(text.trim().to_string())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io_refusal(&e, "storage", "vault marker")),
    }
}

fn preference(home: &Path) -> Result<Option<Preference>, Refusal> {
    let text = match std::fs::read_to_string(home.join("vault.json")) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io_refusal(&e, "storage", "vault preference")),
    };
    let value: serde_json::Value = serde_json::from_str(&text).map_err(storage)?;
    match (value["id"].as_str(), value["path"].as_str()) {
        (Some(id), Some(path)) if is_id(id) => Ok(Some(Preference {
            id: id.to_string(),
            path: PathBuf::from(path),
        })),
        _ => Err(Refusal::new("storage", "vault preference is not readable")),
    }
}

pub(super) fn save_preference(home: &Path, id: &str, root: &str) -> Result<(), Refusal> {
    let text = format!(
        "{{\"id\":\"{}\",\"path\":\"{}\"}}",
        json::escape(id),
        json::escape(root)
    );
    std::fs::create_dir_all(home).map_err(storage)?;
    let temp = home.join("vault.json.tmp");
    std::fs::write(&temp, text).map_err(storage)?;
    std::fs::rename(&temp, home.join("vault.json")).map_err(storage)
}

pub(super) fn refuse_repositories(home: &Path, root: &Path) -> Result<(), Refusal> {
    let registry = registry::load(&home.join("registry.json")).map_err(storage)?;
    for repo in registry.repos {
        // A repository that is gone still guards its recorded location.
        let repo_root = paths::canonical_root(Path::new(&repo.root))
            .unwrap_or_else(|_| PathBuf::from(&repo.root));
        if root.starts_with(&repo_root) || repo_root.starts_with(root) {
            return Err(Refusal::new(
                "inside_indexed_repo",
                format!(
                    "the folder overlaps the registered repository '{}'",
                    repo.name
                ),
            ));
        }
    }
    Ok(())
}

/// Only `.md` files may already be there; dot entries are left alone.
fn refuse_other_content(root: &Path) -> Result<(), Refusal> {
    let refuse = |path: &Path, why: &str| {
        let shown = path.strip_prefix(root).unwrap_or(path).display();
        Err(Refusal::new("not_a_folder", format!("{why}: {shown}")))
    };
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let read = |e| io_refusal(&e, "storage", "cannot read the folder");
        for item in std::fs::read_dir(&folder).map_err(read)? {
            let item = item.map_err(read)?;
            let name = item.file_name().to_string_lossy().into_owned();
            let path = item.path();
            if folder == root
                && Zone::ALL
                    .iter()
                    .any(|z| name != z.as_str() && name.eq_ignore_ascii_case(z.as_str()))
            {
                return refuse(&path, "a zone folder is named differently");
            }
            if name.starts_with('.') {
                continue;
            }
            let kind = item.file_type().map_err(read)?;
            if kind.is_dir() {
                folders.push(path);
            } else if !(kind.is_file() && name.to_ascii_lowercase().ends_with(".md")) {
                return refuse(
                    &path,
                    "choose an empty folder or one with only Markdown notes; found",
                );
            }
        }
    }
    Ok(())
}

fn new_id(root: &Path) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let seed = format!("{nanos}\0{}\0{}", std::process::id(), root.display());
    record::sha256_hex(seed.as_bytes())[..32].to_string()
}

/// The id this folder gets, given its marker and the current preference.
fn choose_id(home: &Path, root: &Path) -> Result<String, Refusal> {
    let conflict = |why: &str| Err(Refusal::new("marker_conflict", why));
    let current = preference(home)?;
    let same_folder = |path: &Path| paths::canonical_root(path).is_ok_and(|p| p == root);
    let known = |id: &str| record::db_path(home, id).exists();
    match (marker(root)?, current) {
        (Some(found), _) if !is_id(&found) => conflict("the marker does not hold a vault id"),
        (Some(found), Some(current)) if found == current.id => {
            let elsewhere = !same_folder(&current.path)
                && marker(&current.path).ok().flatten().as_deref() == Some(found.as_str());
            if elsewhere {
                return conflict("another folder already is this vault");
            }
            Ok(found)
        }
        (Some(found), Some(current)) if known(&found) || same_folder(&current.path) => {
            conflict("the marker belongs to a different vault than the recorded one")
        }
        (Some(found), _) => Ok(found),
        // The marker of the recorded vault was removed: put it back.
        (None, Some(current)) if same_folder(&current.path) => Ok(current.id),
        (None, _) => Ok(new_id(root)),
    }
}

/// Creates the zones, the marker and the preference. Every check runs first.
pub fn init(home: &Path, folder: &Path) -> Result<Vault, Refusal> {
    let _setup = lock_home(home)?;
    init_locked(home, folder)
}

fn init_locked(home: &Path, folder: &Path) -> Result<Vault, Refusal> {
    let root = paths::canonical_root(folder)
        .map_err(|e| io_refusal(&e, "not_a_folder", "vault folder"))?;
    let Some(root_text) = root.to_str() else {
        return Err(Refusal::new("not_a_folder", "the folder path is not UTF-8"));
    };
    refuse_repositories(home, &root)?;
    refuse_other_content(&root)?;
    let id = choose_id(home, &root)?;
    if marker(&root)?.is_none() {
        std::fs::File::create_new(root.join(MARKER))
            .and_then(|mut file| writeln!(file, "{id}"))
            .map_err(storage)?;
    }
    for zone in Zone::ALL {
        std::fs::create_dir_all(root.join(zone.as_str())).map_err(storage)?;
    }
    save_preference(home, &id, root_text)?;
    Ok(Vault {
        home: home.to_path_buf(),
        root,
        id,
    })
}

/// The app's `init`: the first vault only. It never points a saved preference
/// somewhere else, even one whose folder is gone.
pub fn init_first(home: &Path, folder: &Path) -> Result<Vault, Refusal> {
    let _setup = lock_home(home)?;
    if preference(home)?.is_some() {
        return Err(Refusal::new("exists", "a vault is already set up"));
    }
    init_locked(home, folder)
}

/// Read-only: never creates or repairs anything.
pub fn open(home: &Path) -> Result<Vault, Refusal> {
    let Some(current) = preference(home)? else {
        return Err(Refusal::new(
            "vault_missing",
            "no vault is set up yet; create one in Riltra Desktop or run 'riltra vault init --path <dir>'",
        ));
    };
    let root = paths::canonical_root(&current.path)
        .map_err(|e| io_refusal(&e, "vault_missing", "vault folder"))?;
    let vault = Vault {
        home: home.to_path_buf(),
        root,
        id: current.id,
    };
    vault.check_marker()?;
    Ok(vault)
}

impl Vault {
    /// `rel` is `Zone/.../name.md` with `/` separators.
    pub fn resolve(&self, rel: &str) -> Result<PathBuf, Refusal> {
        let parts: Vec<&str> = rel.split('/').collect();
        // `\` and `:` are a separator and a drive or stream only on Windows.
        let plain = |part: &str| {
            let special = cfg!(windows) && part.contains(['\\', ':']);
            !part.is_empty() && !part.starts_with('.') && !special
        };
        let well_formed = parts.len() >= 2
            && Zone::ALL.iter().any(|z| z.as_str() == parts[0])
            && parts.iter().all(|p| plain(p))
            && rel.to_ascii_lowercase().ends_with(".md");
        if !well_formed {
            return Err(Refusal::new(
                "path_outside_vault",
                format!("'{rel}' is not a note path like Scratch/name.md"),
            ));
        }
        let mut path = self.root.clone();
        for part in parts {
            path.push(part);
            match std::fs::symlink_metadata(&path) {
                // Windows junctions count as symlinks here too.
                Ok(meta) if meta.file_type().is_symlink() => {
                    return Err(Refusal::new(
                        "symlink_refused",
                        format!("'{rel}' goes through a symlink"),
                    ));
                }
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(io_refusal(&e, "storage", rel)),
            }
        }
        Ok(path)
    }

    /// The folder is still there and still this vault.
    pub fn check_marker(&self) -> Result<(), Refusal> {
        if !self.root.is_dir() {
            return Err(Refusal::new("vault_missing", "the vault folder is gone"));
        }
        if marker(&self.root)?.as_deref() != Some(self.id.as_str()) {
            return Err(Refusal::new(
                "marker_mismatch",
                "the folder's marker is missing or names another vault",
            ));
        }
        Ok(())
    }

    pub fn lock(&self) -> Result<Guard, Refusal> {
        let file = self.home.join("vault").join(format!("{}.lock.db", self.id));
        exclusive(&file, "another process is writing to the vault")
    }
}

/// An exclusive lock held on `file`, waited for briefly.
fn exclusive(file: &Path, busy: &str) -> Result<Guard, Refusal> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder).map_err(storage)?;
    }
    let conn = Connection::open(file).map_err(storage)?;
    conn.busy_timeout(Duration::from_millis(3000))
        .map_err(storage)?;
    conn.execute_batch("BEGIN EXCLUSIVE").map_err(|e| {
        if e.sqlite_error_code() == Some(ErrorCode::DatabaseBusy) {
            Refusal::new("vault_busy", busy)
        } else {
            storage(e)
        }
    })?;
    Ok(Guard { _conn: conn })
}

/// Held while the saved preference is read and replaced. It is one per Riltra
/// home: two setups may name different folders, so no vault's own lock covers them.
pub(super) fn lock_home(home: &Path) -> Result<Guard, Refusal> {
    let file = home.join("setup.lock.db");
    exclusive(&file, "another process is setting up a vault")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{link_dir, tmpdir};

    /// A scratch area with a Riltra home and a vault folder.
    fn setup(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
        let base = tmpdir(tag);
        let home = base.join("home");
        let folder = base.join("notes");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&folder).unwrap();
        (base, home, folder)
    }

    fn code<T>(r: Result<T, Refusal>) -> &'static str {
        match r {
            Ok(_) => "ok",
            Err(e) => e.code,
        }
    }

    fn register(home: &Path, root: &Path) {
        let mut reg = crate::registry::load(&home.join("registry.json")).unwrap();
        let root = crate::paths::canonical_root(root).unwrap();
        crate::registry::add(&mut reg, "pilot", &root.to_string_lossy(), 1).unwrap();
        crate::registry::save(&home.join("registry.json"), &reg).unwrap();
    }

    fn untouched(folder: &Path, home: &Path) -> bool {
        !folder.join(MARKER).exists()
            && !folder.join("Scratch").exists()
            && !home.join("vault.json").exists()
    }

    #[test]
    fn init_creates_zones_marker_and_preference() {
        let (base, home, folder) = setup("vault-init");
        std::fs::write(folder.join("old.md"), "kept").unwrap();
        std::fs::create_dir_all(folder.join(".obsidian")).unwrap();
        std::fs::write(folder.join(".obsidian").join("app.json"), "{}").unwrap();
        let first = init(&home, &folder).unwrap();
        for zone in Zone::ALL {
            assert!(folder.join(zone.as_str()).is_dir());
        }
        let marker = std::fs::read_to_string(folder.join(MARKER)).unwrap();
        assert_eq!(marker.trim(), first.id);
        assert!(first.id.len() == 32 && first.id.bytes().all(|b| b.is_ascii_hexdigit()));
        let again = init(&home, &folder).unwrap();
        assert_eq!(again.id, first.id);
        let opened = open(&home).unwrap();
        assert_eq!((opened.id, opened.root), (first.id, first.root));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn init_refuses_inside_or_around_a_repo() {
        let (base, home, folder) = setup("vault-repo");
        register(&home, &folder);
        let inner = folder.join("inner");
        std::fs::create_dir_all(&inner).unwrap();
        for target in [&folder, &inner, &base] {
            assert_eq!(
                code(init(&home, target)),
                "inside_indexed_repo",
                "{target:?}"
            );
        }
        assert!(untouched(&folder, &home) && untouched(&inner, &home));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn init_refuses_files_and_other_content() {
        let (base, home, folder) = setup("vault-content");
        std::fs::write(folder.join("a.txt"), "x").unwrap();
        assert_eq!(code(init(&home, &folder.join("a.txt"))), "not_a_folder");
        assert_eq!(code(init(&home, &base.join("absent"))), "not_a_folder");
        let refused = init(&home, &folder).unwrap_err();
        assert_eq!(refused.code, "not_a_folder");
        assert!(refused.message.contains("a.txt"), "{}", refused.message);
        assert!(untouched(&folder, &home));
        std::fs::remove_file(folder.join("a.txt")).unwrap();
        std::fs::create_dir_all(folder.join("wiki")).unwrap();
        assert_eq!(
            code(init(&home, &folder)),
            "not_a_folder",
            "zone names are exact"
        );
        assert!(untouched(&folder, &home));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn init_refuses_marker_conflicts() {
        let (base, home, folder) = setup("vault-marker");
        let vault = init(&home, &folder).unwrap();
        let copy = base.join("copy");
        std::fs::create_dir_all(&copy).unwrap();
        std::fs::write(copy.join(MARKER), format!("{}\n", vault.id)).unwrap();
        assert_eq!(
            code(init(&home, &copy)),
            "marker_conflict",
            "two folders, one id"
        );

        let other = "f".repeat(32);
        drop(record::open_write(&home, &other).unwrap());
        std::fs::write(copy.join(MARKER), format!("{other}\n")).unwrap();
        assert_eq!(
            code(init(&home, &copy)),
            "marker_conflict",
            "another known id"
        );
        std::fs::write(copy.join(MARKER), "../../x\n").unwrap();
        assert_eq!(code(init(&home, &copy)), "marker_conflict", "not an id");
        assert_eq!(open(&home).unwrap().id, vault.id);

        // A renamed folder keeps its record.
        let renamed = base.join("renamed");
        std::fs::rename(&folder, &renamed).unwrap();
        assert_eq!(init(&home, &renamed).unwrap().id, vault.id);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn init_refuses_an_unreadable_registry() {
        let (base, home, folder) = setup("vault-registry");
        std::fs::write(home.join("registry.json"), "{not json").unwrap();
        assert_eq!(code(init(&home, &folder)), "storage");
        assert!(untouched(&folder, &home));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn open_without_preference_or_folder_is_vault_missing() {
        let (base, home, folder) = setup("vault-open");
        assert_eq!(code(open(&home)), "vault_missing");
        assert_eq!(std::fs::read_dir(&home).unwrap().count(), 0);
        init(&home, &folder).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(code(open(&home)), "vault_missing");
        assert!(!folder.exists());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn changed_or_missing_marker_is_mismatch() {
        let (base, home, folder) = setup("vault-mismatch");
        let vault = init(&home, &folder).unwrap();
        std::fs::write(folder.join(MARKER), "a".repeat(32)).unwrap();
        assert_eq!(code(open(&home)), "marker_mismatch");
        std::fs::remove_file(folder.join(MARKER)).unwrap();
        assert_eq!(code(open(&home)), "marker_mismatch");
        assert!(!folder.join(MARKER).exists());
        assert_eq!(
            init(&home, &folder).unwrap().id,
            vault.id,
            "init restores it"
        );
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn resolve_refuses() {
        let (base, home, folder) = setup("vault-resolve");
        let vault = init(&home, &folder).unwrap();
        assert_eq!(
            vault.resolve("Wiki/sub/new.md").unwrap(),
            vault.root.join("Wiki").join("sub").join("new.md")
        );
        let absolute = base.join("x.md").to_string_lossy().replace('\\', "/");
        for bad in [
            "../x.md",
            "/etc/x.md",
            // Split or escaped so the source holds nothing that reads as a local path.
            concat!("C", ":/x.md"),
            absolute.as_str(),
            "Wiki/../../x.md",
            "Wiki/./x.md",
            "Wiki//x.md",
            "Wiki\x5c..\x5cx.md",
            "Wiki/x.md:ads",
            "Wiki/x.txt",
            "Wiki/.hidden.md",
            "wiki/x.md",
            "x.md",
            "Wiki",
        ] {
            assert_eq!(code(vault.resolve(bad)), "path_outside_vault", "{bad}");
        }
        let outside = base.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        assert!(link_dir(&outside, &folder.join("Wiki").join("linked")));
        assert_eq!(code(vault.resolve("Wiki/linked/x.md")), "symlink_refused");
        std::fs::write(outside.join("t.md"), "x").unwrap();
        let file_link = folder.join("Wiki").join("t.md");
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(outside.join("t.md"), &file_link).is_ok();
        // Needs a privilege on Windows; the junction above covers the refusal.
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_file(outside.join("t.md"), &file_link).is_ok();
        if made {
            assert_eq!(code(vault.resolve("Wiki/t.md")), "symlink_refused");
        }
        std::fs::remove_dir_all(base).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_folder_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let (base, home, folder) = setup("vault-unreadable");
        let locked = folder.join("locked");
        std::fs::create_dir_all(&locked).unwrap();
        let mode = |m| std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(m));
        mode(0o000).unwrap();
        // Root reads it anyway; there is nothing to express then.
        if std::fs::read_dir(&locked).is_err() {
            assert_eq!(code(init(&home, &folder)), "unreadable");
        }
        mode(0o700).unwrap();
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn second_lock_is_vault_busy() {
        let (base, home, folder) = setup("vault-lock");
        let vault = init(&home, &folder).unwrap();
        let held = vault.lock().unwrap();
        assert_eq!(code(vault.lock()), "vault_busy");
        drop(held);
        drop(vault.lock().unwrap());
        std::fs::remove_dir_all(base).unwrap();
    }

    /// `:` is an ordinary character in a file name outside Windows.
    #[test]
    fn colon_names_resolve_where_the_system_has_them() {
        let (base, home, folder) = setup("vault-colon");
        let vault = init(&home, &folder).unwrap();
        let got = code(vault.resolve("Wiki/9:30.md"));
        assert_eq!(
            got,
            if cfg!(windows) {
                "path_outside_vault"
            } else {
                "ok"
            }
        );
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn refusals_tell_what_to_do() {
        let (base, home, folder) = setup("vault-words");
        assert_eq!(
            open(&home).unwrap_err().message,
            "no vault is set up yet; create one in Riltra Desktop or run 'riltra vault init --path <dir>'"
        );
        std::fs::write(folder.join("a.txt"), "x").unwrap();
        assert_eq!(
            init(&home, &folder).unwrap_err().message,
            "choose an empty folder or one with only Markdown notes; found: a.txt"
        );
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn only_one_vault_setup_runs_at_a_time() {
        let (base, home, folder) = setup("vault-setup-lock");
        let held = lock_home(&home).unwrap();
        assert_eq!(code(init_first(&home, &folder)), "vault_busy");
        assert_eq!(code(init(&home, &folder)), "vault_busy");
        assert!(untouched(&folder, &home));
        drop(held);
        init_first(&home, &folder).unwrap();
        // The check for a saved preference is inside the lock, not before it.
        let held = lock_home(&home).unwrap();
        assert_eq!(code(init_first(&home, &folder)), "vault_busy");
        drop(held);
        assert_eq!(code(init_first(&home, &folder)), "exists");
        std::fs::remove_dir_all(base).unwrap();
    }
}
