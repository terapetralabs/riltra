// SPDX-License-Identifier: Apache-2.0
//! Which Riltra data folder the sidecar uses (UI design, section 3).

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub enum Origin {
    #[serde(rename = "Saved choice")]
    Saved,
    #[serde(rename = "Inherited RILTRA_HOME")]
    Inherited,
    Default,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub path: PathBuf,
    pub origin: Origin,
}

/// Saved choice, then a non-empty inherited `RILTRA_HOME`, then the core's default.
/// `base` is `%APPDATA%` on Windows and `$HOME` elsewhere.
pub fn resolve(saved: Option<&Path>, env_home: Option<&str>, base: Option<&str>) -> Choice {
    if let Some(path) = saved {
        return Choice {
            path: path.into(),
            origin: Origin::Saved,
        };
    }
    if let Some(home) = env_home.filter(|h| !h.is_empty()) {
        return Choice {
            path: home.into(),
            origin: Origin::Inherited,
        };
    }
    // The same rule as the core's `paths::config_dir`; a test compares them.
    let mut path = match base {
        Some(base) => {
            let mut path = PathBuf::from(base);
            if cfg!(not(windows)) {
                path.push(".config");
            }
            path
        }
        None => std::env::temp_dir(),
    };
    path.push("riltra");
    Choice {
        path,
        origin: Origin::Default,
    }
}

/// The core answers `repos: []` for a folder that does not exist, so the adapter looks
/// first. Only the default folder may be absent: that is an empty registry.
pub fn check(choice: &Choice) -> Result<(), String> {
    let meta = match std::fs::metadata(&choice.path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            return match choice.origin {
                Origin::Default => Ok(()),
                _ => Err("folder does not exist".into()),
            }
        }
        Err(e) => return Err(format!("folder cannot be read: {}", e.kind())),
    };
    if !meta.is_dir() {
        return Err("not a folder".into());
    }
    std::fs::read_dir(&choice.path)
        .map(|_| ())
        .map_err(|e| format!("folder cannot be read: {}", e.kind()))
}

#[derive(Serialize, Deserialize)]
struct Preference {
    data_folder: Option<PathBuf>,
}

/// The one desktop preference: the saved folder. A file that exists but cannot be read is
/// an error, not "no choice": the app never falls back silently.
pub fn load_saved(file: &Path) -> Result<Option<PathBuf>, String> {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("saved choice cannot be read: {}", e.kind())),
    };
    serde_json::from_str::<Preference>(&text)
        .map(|p| p.data_folder)
        .map_err(|_| "saved choice is not valid".into())
}

pub fn save(file: &Path, folder: Option<&Path>) -> Result<(), String> {
    let preference = Preference {
        data_folder: folder.map(Path::to_path_buf),
    };
    let text = serde_json::to_string(&preference).map_err(|e| e.to_string())?;
    std::fs::write(file, text).map_err(|e| format!("choice cannot be saved: {}", e.kind()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("riltra-folder-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn saved_beats_inherited_beats_default_and_empty_env_is_ignored() {
        let saved = resolve(Some(Path::new("s")), Some("e"), Some("b"));
        assert_eq!((saved.path, saved.origin), ("s".into(), Origin::Saved));
        let env = resolve(None, Some("e"), Some("b"));
        assert_eq!((env.path, env.origin), ("e".into(), Origin::Inherited));
        let default = resolve(None, Some(""), Some("b"));
        let expected = if cfg!(windows) {
            Path::new("b").join("riltra")
        } else {
            Path::new("b").join(".config").join("riltra")
        };
        assert_eq!((default.path, default.origin), (expected, Origin::Default));
    }

    #[test]
    fn only_the_default_folder_may_be_missing() {
        let dir = scratch("check");
        let missing = dir.join("missing");
        let file = dir.join("file");
        std::fs::write(&file, "").unwrap();
        for origin in [Origin::Saved, Origin::Inherited] {
            let at = |path: &Path| {
                check(&Choice {
                    path: path.into(),
                    origin,
                })
            };
            assert!(at(&dir).is_ok());
            assert_eq!(at(&missing).unwrap_err(), "folder does not exist");
            assert_eq!(at(&file).unwrap_err(), "not a folder");
        }
        let default = |path: &Path| {
            check(&Choice {
                path: path.into(),
                origin: Origin::Default,
            })
        };
        assert!(default(&missing).is_ok());
        assert_eq!(default(&file).unwrap_err(), "not a folder");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_preference_round_trips_and_a_broken_file_is_an_error() {
        let dir = scratch("pref");
        let file = dir.join("preference.json");
        assert_eq!(load_saved(&file), Ok(None));
        save(&file, Some(Path::new("chosen folder"))).unwrap();
        assert_eq!(load_saved(&file), Ok(Some("chosen folder".into())));
        save(&file, None).unwrap();
        assert_eq!(load_saved(&file), Ok(None));
        std::fs::write(&file, "{not json").unwrap();
        assert!(load_saved(&file).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }
}
