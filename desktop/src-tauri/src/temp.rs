// SPDX-License-Identifier: Apache-2.0
//! Temp folders of app instances. An instance holds a lock on `owner.lock` in its folder
//! for as long as it lives; the OS releases it however the process ends. No PID guessing.
//! The core leaves a copy of the repository's index there when it is killed mid-query.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};

const PREFIX: &str = "app-";
const LOCK: &str = "owner.lock";

/// Create the folder of this instance. Keep the returned file open while the app lives.
pub fn claim(root: &Path, name: &str) -> std::io::Result<(PathBuf, File)> {
    let dir = root.join(format!("{PREFIX}{name}"));
    std::fs::create_dir_all(&dir)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(LOCK))?;
    lock.try_lock().map_err(|e| match e {
        TryLockError::Error(e) => e,
        TryLockError::WouldBlock => std::io::ErrorKind::WouldBlock.into(),
    })?;
    Ok((dir, lock))
}

/// Remove the folders whose owner is gone; returns them. Anything that is not an instance
/// folder with a lock file, or whose lock is held, is left alone.
/// shortcut: a folder created but not yet locked has no lock file and is skipped for good.
pub fn sweep(root: &Path) -> Vec<PathBuf> {
    let mut removed = Vec::new();
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let dir = entry.path();
        // `file_type` does not follow links: a junction placed here is never entered.
        let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
        if !is_dir || !entry.file_name().to_string_lossy().starts_with(PREFIX) {
            continue;
        }
        let Ok(lock) = OpenOptions::new().write(true).open(dir.join(LOCK)) else {
            continue;
        };
        if lock.try_lock().is_err() {
            continue;
        }
        drop(lock);
        if std::fs::remove_dir_all(&dir).is_ok() {
            removed.push(dir);
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweep_removes_only_folders_of_dead_owners() {
        let root = std::env::temp_dir().join(format!("riltra-sweep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (live, _held) = claim(&root, "live").unwrap();
        let (dead, lock) = claim(&root, "dead").unwrap();
        drop(lock);
        std::fs::create_dir_all(dead.join("sidecar-0").join("riltra-changes-x")).unwrap();
        let no_lock = root.join("app-nolock");
        let foreign = root.join("other");
        std::fs::create_dir_all(&no_lock).unwrap();
        std::fs::create_dir_all(&foreign).unwrap();
        std::fs::write(foreign.join(LOCK), "").unwrap();

        assert_eq!(sweep(&root), vec![dead.clone()]);
        assert!(!dead.exists());
        assert!(live.exists() && no_lock.exists() && foreign.exists());
        std::fs::remove_dir_all(&root).ok();
    }
}
