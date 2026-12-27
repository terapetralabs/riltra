// SPDX-License-Identifier: Apache-2.0
//! The window: a thin set of commands over `riltra_desktop::session`. The page gets no
//! filesystem or process permission; the folder picker runs here.
#![windows_subsystem = "windows"]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use riltra_desktop::session::{
    self, Cmd, CodeTab, Config, Mode, NoteQuery, NoteRef, NoteWrite, Pick, Place, Scope, Screen,
    Target, VaultRef, View,
};
use riltra_desktop::sidecar::{self, Launch};
use riltra_desktop::{folder, temp};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::mpsc;

/// The design's request timeout; changes and checks get six times as long.
const TIMEOUT: Duration = Duration::from_secs(10);

struct Running {
    cmds: mpsc::UnboundedSender<Cmd>,
    task: Option<tauri::async_runtime::JoinHandle<()>>,
    preference: PathBuf,
    instance: PathBuf,
    lock: Option<std::fs::File>,
}

#[derive(Default)]
struct App {
    running: Mutex<Option<Running>>,
    view: Arc<Mutex<Option<View>>>,
    /// The window holds text that is not saved.
    dirty: AtomicBool,
}

fn send(app: &App, cmd: Cmd) -> Result<(), String> {
    let guard = app.running.lock().unwrap();
    let running = guard.as_ref().ok_or("not ready")?;
    running.cmds.send(cmd).map_err(|_| "session ended".into())
}

fn start(handle: &AppHandle) -> Result<(), String> {
    let data = handle
        .path()
        .app_local_data_dir()
        .map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&data).map_err(|e| e.to_string())?;
    let temp_root = data.join("tmp");
    temp::sweep(&temp_root);
    let millis = std::time::UNIX_EPOCH
        .elapsed()
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let (instance, lock) = temp::claim(&temp_root, &format!("{}-{millis}", std::process::id()))
        .map_err(|e| format!("temp: {e}"))?;

    let preference = data.join("preference.json");
    let base = if cfg!(windows) { "APPDATA" } else { "HOME" };
    let config = Config {
        launch: Launch {
            // Only the binary installed next to this executable; nothing configurable.
            bin: std::env::current_exe()
                .map_err(|e| e.to_string())?
                .with_file_name(if cfg!(windows) {
                    "riltra-core.exe"
                } else {
                    "riltra-core"
                }),
            temp_root: instance.clone(),
            max_line: sidecar::MAX_LINE,
            env: Vec::new(),
        },
        env_home: std::env::var("RILTRA_HOME").ok(),
        base: std::env::var(base).ok(),
        timeout: TIMEOUT,
    };

    let (cmds, rx) = mpsc::unbounded_channel();
    let _ = cmds.send(Cmd::Folder(folder::load_saved(&preference)));
    let latest = handle.state::<App>().view.clone();
    let window = handle.clone();
    let task = tauri::async_runtime::spawn(session::run(config, rx, move |view| {
        *latest.lock().unwrap() = Some(view.clone());
        let _ = window.emit("view", view);
    }));
    *handle.state::<App>().running.lock().unwrap() = Some(Running {
        cmds,
        task: Some(task),
        preference,
        instance,
        lock: Some(lock),
    });
    Ok(())
}

#[tauri::command]
fn view(app: State<'_, App>) -> Option<View> {
    app.view.lock().unwrap().clone()
}

#[tauri::command]
fn select(app: State<'_, App>, name: String) -> Result<(), String> {
    send(&app, Cmd::Select(name))
}

#[tauri::command]
fn open_project(app: State<'_, App>, repo: String, screen: Screen) -> Result<(), String> {
    send(&app, Cmd::OpenProject { repo, screen })
}

#[tauri::command]
fn show_map(app: State<'_, App>) -> Result<(), String> {
    send(&app, Cmd::ShowMap)
}

#[tauri::command]
fn reload(app: State<'_, App>) -> Result<(), String> {
    send(&app, Cmd::Reload)
}

#[tauri::command]
fn retry(app: State<'_, App>) -> Result<(), String> {
    send(&app, Cmd::Retry)
}

#[tauri::command]
fn search(
    app: State<'_, App>,
    text: String,
    mode: Mode,
    source_screen: Screen,
    source_repo: String,
    source_folder: String,
    source_generation: u64,
) -> Result<(), String> {
    send(
        &app,
        Cmd::UiSearch {
            text,
            mode,
            screen: source_screen,
            repo: source_repo,
            folder: source_folder,
            generation: source_generation,
        },
    )
}

#[tauri::command]
fn open(app: State<'_, App>, from: Pick, list: u64, index: usize) -> Result<(), String> {
    send(&app, Cmd::UiOpen { from, list, index })
}

#[tauri::command]
fn back(app: State<'_, App>) -> Result<(), String> {
    send(&app, Cmd::Back)
}

#[tauri::command]
fn forward(app: State<'_, App>) -> Result<(), String> {
    send(&app, Cmd::Forward)
}

#[tauri::command]
fn linked_definition(app: State<'_, App>, note_list: u64, detail_list: u64) -> Result<(), String> {
    send(
        &app,
        Cmd::LinkedDefinition {
            note_list,
            detail_list,
        },
    )
}

#[tauri::command]
fn select_area(app: State<'_, App>, list: u64, index: usize) -> Result<(), String> {
    send(&app, Cmd::SelectArea { list, index })
}

#[tauri::command]
fn set_depth(app: State<'_, App>, depth: u8) -> Result<(), String> {
    send(&app, Cmd::SetDepth { depth })
}

#[tauri::command]
fn navigate(app: State<'_, App>, screen: Screen) -> Result<(), String> {
    send(&app, Cmd::Navigate(screen))
}

#[tauri::command]
fn set_code_tab(app: State<'_, App>, tab: CodeTab, list: u64) -> Result<(), String> {
    send(&app, Cmd::SetCodeTab { tab, list })
}

#[tauri::command]
fn ensure_code_tab(app: State<'_, App>, tab: CodeTab, list: u64) -> Result<(), String> {
    send(&app, Cmd::EnsureCodeTab { tab, list })
}

#[tauri::command]
fn changes(
    app: State<'_, App>,
    scope: Scope,
    base: Option<String>,
    source_screen: Screen,
    source_repo: String,
    source_folder: String,
    source_generation: u64,
) -> Result<(), String> {
    send(
        &app,
        Cmd::UiChanges {
            scope,
            base,
            screen: source_screen,
            repo: source_repo,
            folder: source_folder,
            generation: source_generation,
        },
    )
}

#[tauri::command]
fn search_notes(
    app: State<'_, App>,
    query: NoteQuery,
    source_screen: Screen,
    source_repo: String,
    source_folder: String,
    source_generation: u64,
) -> Result<(), String> {
    send(
        &app,
        Cmd::UiSearchNotes {
            query,
            screen: source_screen,
            repo: source_repo,
            folder: source_folder,
            generation: source_generation,
        },
    )
}

#[tauri::command]
fn more_notes(app: State<'_, App>, list: u64) -> Result<(), String> {
    send(&app, Cmd::MoreNotes { list })
}

#[tauri::command]
fn open_note(app: State<'_, App>, from: NoteRef, list: u64, index: usize) -> Result<(), String> {
    send(&app, Cmd::UiOpenNote { from, list, index })
}

#[tauri::command]
fn again(app: State<'_, App>, target: Target) -> Result<(), String> {
    send(&app, Cmd::Again(target))
}

#[tauri::command]
fn cancel(app: State<'_, App>, target: Target) -> Result<(), String> {
    send(&app, Cmd::Cancel(target))
}

#[tauri::command]
fn vault_zone(app: State<'_, App>, zone: Option<String>) -> Result<(), String> {
    send(&app, Cmd::VaultZone(zone))
}

#[tauri::command]
fn vault_project(app: State<'_, App>, pick: Option<(u64, usize)>) -> Result<(), String> {
    send(&app, Cmd::VaultProject(pick))
}

#[tauri::command]
fn vault_page(app: State<'_, App>, list: u64, forward: bool) -> Result<(), String> {
    send(&app, Cmd::VaultPage { list, forward })
}

#[tauri::command]
fn vault_search(app: State<'_, App>, text: String) -> Result<(), String> {
    send(&app, Cmd::VaultSearch(text))
}

#[tauri::command]
fn vault_open(
    app: State<'_, App>,
    from: VaultRef,
    list: u64,
    index: usize,
    path: usize,
) -> Result<(), String> {
    send(
        &app,
        Cmd::VaultOpen {
            from,
            list,
            index,
            path,
        },
    )
}

#[tauri::command]
fn vault_show(app: State<'_, App>) -> Result<(), String> {
    send(&app, Cmd::VaultShow)
}

#[tauri::command]
fn vault_tree(app: State<'_, App>, zone: String) -> Result<(), String> {
    send(&app, Cmd::VaultTree(zone))
}

#[tauri::command]
fn tab_search(
    app: State<'_, App>,
    text: String,
    mode: Option<Mode>,
    new_tab: bool,
) -> Result<(), String> {
    send(
        &app,
        Cmd::TabSearch {
            text,
            mode,
            new_tab,
        },
    )
}

#[tauri::command]
fn tab_new(app: State<'_, App>, screen: Screen) -> Result<(), String> {
    send(&app, Cmd::TabNew(screen))
}

#[tauri::command]
fn new_tab_at(app: State<'_, App>, place: Place) -> Result<(), String> {
    send(&app, Cmd::NewTabAt(place))
}

#[tauri::command]
fn tab_select(app: State<'_, App>, index: usize) -> Result<(), String> {
    send(&app, Cmd::TabSelect(index))
}

#[tauri::command]
fn tab_close(app: State<'_, App>, index: usize) -> Result<(), String> {
    send(&app, Cmd::TabClose(index))
}

#[tauri::command]
fn tab_move(app: State<'_, App>, from: usize, to: usize) -> Result<(), String> {
    send(&app, Cmd::TabMove { from, to })
}

/// Whether the window holds text that closing it would lose.
fn unsaved(app: &App) -> bool {
    app.dirty.load(Ordering::Relaxed)
}

/// Save the choice, then switch. A choice that cannot be saved is not applied.
fn apply(app: &App, chosen: Option<PathBuf>) -> Result<(), String> {
    // The picker goes around the window, so its draft is guarded here.
    if unsaved(app) {
        return Err("save or discard the note first".into());
    }
    let preference = {
        let guard = app.running.lock().unwrap();
        guard.as_ref().ok_or("not ready")?.preference.clone()
    };
    folder::save(&preference, chosen.as_deref())?;
    send(app, Cmd::Folder(Ok(chosen)))
}

#[tauri::command]
fn choose_folder(handle: AppHandle) {
    let after = handle.clone();
    handle.dialog().file().pick_folder(move |picked| {
        let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
            return;
        };
        if let Err(e) = apply(&after.state::<App>(), Some(path)) {
            let _ = after.emit("problem", e);
        }
    });
}

#[tauri::command]
fn use_default(app: State<'_, App>) -> Result<(), String> {
    apply(&app, None)
}

/// The switch in the settings, in a file of its own beside the folder choice: neither
/// choice can overwrite the other. Not taken from `running`: the page may ask before the
/// session is there.
fn animation_file(handle: &AppHandle) -> Result<PathBuf, String> {
    let data = handle.path().app_local_data_dir();
    Ok(data.map_err(|e| e.to_string())?.join("animation.txt"))
}

/// `None` until the switch is touched, and for a file that cannot be read: the system's
/// setting applies then.
fn read_animation(file: &Path) -> Option<bool> {
    match std::fs::read_to_string(file).ok()?.as_str() {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}

fn write_animation(file: &Path, on: bool) -> Result<(), String> {
    std::fs::write(file, if on { "on" } else { "off" })
        .map_err(|e| format!("choice cannot be saved: {}", e.kind()))
}

#[tauri::command]
fn animation(handle: AppHandle) -> Option<bool> {
    read_animation(&animation_file(&handle).ok()?)
}

#[tauri::command]
fn set_animation(handle: AppHandle, on: bool) -> Result<(), String> {
    write_animation(&animation_file(&handle)?, on)
}

#[tauri::command]
fn vault_write(app: State<'_, App>, id: u64, note: NoteWrite) -> Result<(), String> {
    send(&app, Cmd::VaultWrite { id, note })
}

/// The folder comes from the native picker only, so it is absolute.
#[tauri::command]
fn vault_init(handle: AppHandle, id: u64) {
    let after = handle.clone();
    handle.dialog().file().pick_folder(move |picked| {
        let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
            return;
        };
        if let Err(e) = send(&after.state::<App>(), Cmd::VaultInit { id, path }) {
            let _ = after.emit("problem", e);
        }
    });
}

#[tauri::command]
fn set_dirty(app: State<'_, App>, dirty: bool) {
    app.dirty.store(dirty, Ordering::Relaxed);
}

/// Stop the sidecar, wait for it, then remove this instance's temp folder.
async fn shut_down(handle: &AppHandle) {
    let running = handle.state::<App>().running.lock().unwrap().take();
    if let Some(mut running) = running {
        let _ = running.cmds.send(Cmd::Shutdown);
        if let Some(task) = running.task.take() {
            let _ = tokio::time::timeout(Duration::from_secs(15), task).await;
        }
        drop(running.lock.take());
        let _ = std::fs::remove_dir_all(&running.instance);
    }
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(App::default())
        .invoke_handler(tauri::generate_handler![
            view,
            select,
            open_project,
            show_map,
            reload,
            search,
            open,
            back,
            forward,
            navigate,
            select_area,
            set_depth,
            linked_definition,
            set_code_tab,
            ensure_code_tab,
            changes,
            search_notes,
            more_notes,
            open_note,
            vault_zone,
            vault_project,
            vault_page,
            vault_search,
            vault_open,
            vault_show,
            vault_tree,
            tab_search,
            tab_new,
            new_tab_at,
            tab_select,
            tab_close,
            tab_move,
            again,
            retry,
            cancel,
            choose_folder,
            use_default,
            vault_write,
            vault_init,
            set_dirty,
            animation,
            set_animation
        ])
        .setup(|app| Ok(start(app.handle())?))
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let handle = window.app_handle().clone();
                // The window asks its reader, then closes again.
                if unsaved(&handle.state::<App>()) {
                    let _ = handle.emit("close-blocked", ());
                    return;
                }
                tauri::async_runtime::spawn(async move {
                    shut_down(&handle).await;
                    handle.exit(0);
                });
            }
        })
        .run(tauri::generate_context!())
        .expect("tauri");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_with_unsaved_text_is_not_closed() {
        let app = App::default();
        assert!(!unsaved(&app));
        app.dirty.store(true, Ordering::Relaxed);
        assert!(unsaved(&app));
    }

    #[test]
    fn a_folder_is_not_changed_under_unsaved_text() {
        let preference =
            std::env::temp_dir().join(format!("riltra-main-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&preference);
        let (cmds, mut rx) = mpsc::unbounded_channel();
        let app = App::default();
        *app.running.lock().unwrap() = Some(Running {
            cmds,
            task: None,
            preference: preference.clone(),
            instance: PathBuf::new(),
            lock: None,
        });
        app.dirty.store(true, Ordering::Relaxed);
        assert!(apply(&app, Some("x".into())).is_err());
        assert!(!preference.exists());
        assert!(rx.try_recv().is_err());
        app.dirty.store(false, Ordering::Relaxed);
        apply(&app, Some("x".into())).unwrap();
        assert!(matches!(rx.try_recv(), Ok(Cmd::Folder(Ok(Some(_))))));
        std::fs::remove_file(&preference).unwrap();
    }

    /// An app whose preference file is in `dir`.
    fn started(dir: &Path) -> (App, mpsc::UnboundedReceiver<Cmd>) {
        let (cmds, rx) = mpsc::unbounded_channel();
        let app = App::default();
        *app.running.lock().unwrap() = Some(Running {
            cmds,
            task: None,
            preference: dir.join("preference.json"),
            instance: PathBuf::new(),
            lock: None,
        });
        (app, rx)
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("riltra-main-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_animation_choice_is_none_until_made_and_outlives_the_app() {
        let dir = scratch("animation");
        let file = dir.join("animation.txt");
        // A preference file from before the switch: no choice, and the folder is still read.
        std::fs::write(dir.join("preference.json"), r#"{"data_folder":"x"}"#).unwrap();
        assert_eq!(read_animation(&file), None);
        for on in [false, true] {
            write_animation(&file, on).unwrap();
            assert_eq!(read_animation(&file), Some(on));
        }
        assert_eq!(
            folder::load_saved(&dir.join("preference.json")),
            Ok(Some("x".into()))
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_folder_choice_and_the_animation_choice_never_overwrite_each_other() {
        let dir = scratch("both");
        let (preference, file) = (dir.join("preference.json"), dir.join("animation.txt"));
        let (app, _rx) = started(&dir);
        apply(&app, Some("x".into())).unwrap();
        write_animation(&file, false).unwrap();
        assert_eq!(folder::load_saved(&preference), Ok(Some("x".into())));
        // "Use default", then "Choose folder": the switch stays as it was.
        for chosen in [None, Some(PathBuf::from("y"))] {
            apply(&app, chosen.clone()).unwrap();
            assert_eq!(read_animation(&file), Some(false));
            assert_eq!(folder::load_saved(&preference), Ok(chosen));
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_switch_leaves_a_broken_preference_alone() {
        let dir = scratch("broken");
        let (preference, file) = (dir.join("preference.json"), dir.join("animation.txt"));
        std::fs::write(&preference, "{not json").unwrap();
        write_animation(&file, true).unwrap();
        assert_eq!(read_animation(&file), Some(true));
        assert_eq!(std::fs::read_to_string(&preference).unwrap(), "{not json");
        // A broken file of its own is no choice: the system's setting applies.
        std::fs::write(&file, "maybe").unwrap();
        assert_eq!(read_animation(&file), None);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "maybe");
        std::fs::remove_dir_all(&dir).ok();
    }
}
