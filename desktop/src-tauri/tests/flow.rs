// SPDX-License-Identifier: Apache-2.0
//! The first flow against the real bundled core: `desktop/prepare-core.mjs` must have put
//! it in `binaries/`, or `RILTRA_TEST_CORE` names it. Everything is written under temp.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use riltra_desktop::session::{
    self, Changeset, Cmd, CodeTab, Config, FolderState, Mode, NoteBy, NoteQuery, NoteRef,
    NoteWrite, Panel, Pick, Place, Scope, Screen, Target, VaultRef, View,
};
use riltra_desktop::sidecar::{Launch, Sidecar};
use riltra_desktop::verdict::{IndexState, Repair};
use rmcp::model::ServerResult;
use serde_json::{json, Value};
use tokio::sync::mpsc;

fn core() -> PathBuf {
    let path = std::env::var_os("RILTRA_TEST_CORE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("binaries/riltra-core-x86_64-pc-windows-msvc.exe")
        });
    assert!(path.is_file(), "no core at {}", path.display());
    path
}

fn ok(command: &mut Command) -> String {
    let out = command.output().expect("run");
    assert!(
        out.status.success(),
        "{command:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn real_git() -> PathBuf {
    let exe = if cfg!(windows) { "git.exe" } else { "git" };
    std::env::split_paths(&std::env::var_os("PATH").expect("PATH"))
        .map(|d| d.join(exe))
        .find(|p| p.is_file())
        .expect("git on PATH")
}

struct Fixture {
    root: PathBuf,
    max_line: std::cell::Cell<usize>,
}

impl Fixture {
    /// `home` registers `one` and `two` (indexed) and `bare` (never indexed); `other` is a
    /// second data folder that registers only `three`.
    fn new(name: &str) -> Fixture {
        let root = std::env::temp_dir().join(format!("riltra-flow-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let fx = Fixture {
            root,
            max_line: riltra_desktop::sidecar::MAX_LINE.into(),
        };
        for dir in ["home", "other", "empty", "temp", "shim"] {
            std::fs::create_dir_all(fx.path(dir)).unwrap();
        }
        for (repo, home, index) in [
            ("one", "home", true),
            ("two", "home", true),
            ("bare", "home", false),
            ("three", "other", true),
        ] {
            fx.repo(repo);
            fx.riltra(
                home,
                &[
                    "init",
                    "--repo",
                    fx.path(repo).to_str().unwrap(),
                    "--name",
                    repo,
                ],
            );
            if index {
                fx.riltra(home, &["index", "--repo", repo]);
            }
        }
        let shim_crate = Path::new(env!("CARGO_MANIFEST_DIR")).join("../testkit/gitshim");
        let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join("gitshim");
        ok(Command::new(env!("CARGO"))
            .args(["build", "--release", "--offline", "--manifest-path"])
            .arg(shim_crate.join("Cargo.toml"))
            .arg("--target-dir")
            .arg(&target));
        let built = target
            .join("release")
            .join(if cfg!(windows) { "git.exe" } else { "git" });
        std::fs::copy(&built, fx.path("shim").join(built.file_name().unwrap())).unwrap();
        std::fs::write(fx.path("shim/real_git.txt"), real_git().to_str().unwrap()).unwrap();
        fx.hold(0);
        fx
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    fn hold(&self, ms: u64) {
        std::fs::write(self.path("shim/hold_ms.txt"), ms.to_string()).unwrap();
    }

    fn repo(&self, name: &str) {
        let dir = self.path(name);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("src/main.rs"),
            format!("fn main() {{ {name}(); }}\nfn {name}() {{}}\n"),
        )
        .unwrap();
        // Indexed with the repository, so `checks` can suggest it for `main.rs`.
        std::fs::create_dir_all(dir.join("tests")).unwrap();
        std::fs::write(dir.join("tests/main_test.rs"), "#[test]\nfn t() {}\n").unwrap();
        // Two definitions of one name in one file: a selector without a column is ambiguous.
        std::fs::write(
            dir.join("src/two.rs"),
            "struct A; struct B;\nimpl A { fn new() -> A { A } }\nimpl B { fn new() -> B { B } }\n",
        )
        .unwrap();
        for args in [
            &["init", "-q"][..],
            &["add", "-A"],
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.invalid",
                "commit",
                "-qm",
                "base",
            ],
        ] {
            ok(Command::new(real_git()).arg("-C").arg(&dir).args(args));
        }
    }

    /// Commit what a test added to a repository.
    fn commit(&self, repo: &str) {
        for args in [
            &["add", "-A"][..],
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.invalid",
                "commit",
                "-qm",
                "more",
            ],
        ] {
            ok(Command::new(real_git())
                .arg("-C")
                .arg(self.path(repo))
                .args(args));
        }
    }

    fn riltra(&self, home: &str, args: &[&str]) {
        ok(Command::new(core())
            .args(args)
            .env("RILTRA_HOME", self.path(home)));
    }

    fn app(&self, saved: Option<&str>) -> App {
        self.app_with(core(), saved)
    }

    /// A core that stays silent for `hold_ms` before it answers the handshake: the slow
    /// shim, told that the core is the program to run.
    fn slow_core(&self, hold_ms: u64) -> PathBuf {
        let dir = self.path("slow");
        std::fs::create_dir_all(&dir).unwrap();
        let bin = dir.join("core.exe");
        if !bin.is_file() {
            let shim = if cfg!(windows) {
                "shim/git.exe"
            } else {
                "shim/git"
            };
            std::fs::copy(self.path(shim), &bin).unwrap();
            std::fs::write(dir.join("real_git.txt"), core().to_str().unwrap()).unwrap();
        }
        std::fs::write(dir.join("hold_ms.txt"), hold_ms.to_string()).unwrap();
        bin
    }

    fn app_with(&self, bin: PathBuf, saved: Option<&str>) -> App {
        self.app_with_path(bin, saved, None)
    }

    fn app_with_path(
        &self,
        bin: PathBuf,
        saved: Option<&str>,
        isolated_path: Option<PathBuf>,
    ) -> App {
        let path = std::env::join_paths(
            std::iter::once(self.path("shim"))
                .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
        )
        .unwrap();
        let path = isolated_path.map(Into::into).unwrap_or(path);
        let config = Config {
            launch: Launch {
                bin,
                temp_root: self.path("temp"),
                max_line: self.max_line.get(),
                env: vec![("PATH".into(), path.into_string().unwrap())],
            },
            env_home: None,
            base: Some(self.path("no-appdata").to_str().unwrap().into()),
            timeout: Duration::from_secs(30),
        };
        let (cmds, rx) = mpsc::unbounded_channel();
        let (tx, views) = mpsc::unbounded_channel();
        let task = tokio::spawn(session::run(config, rx, move |v| {
            let _ = tx.send(v);
        }));
        cmds.send(Cmd::Folder(Ok(saved.map(|s| self.path(s))))).ok();
        App {
            cmds,
            views,
            task,
            seen: Vec::new(),
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

struct App {
    cmds: mpsc::UnboundedSender<Cmd>,
    views: mpsc::UnboundedReceiver<View>,
    task: tokio::task::JoinHandle<()>,
    seen: Vec<View>,
}

impl App {
    fn send(&self, cmd: Cmd) {
        assert!(self.cmds.send(cmd).is_ok(), "session is running");
    }

    async fn until(&mut self, what: &str, test: impl Fn(&View) -> bool) -> View {
        let deadline = Instant::now() + Duration::from_secs(40);
        loop {
            let view = tokio::time::timeout_at(deadline.into(), self.views.recv())
                .await
                .unwrap_or_else(|_| panic!("timed out waiting for {what}: {:?}", self.seen.last()))
                .expect("session ended");
            self.seen.push(view.clone());
            if test(&view) {
                return view;
            }
        }
    }

    /// Both panels of the selected repository have an answer.
    async fn loaded(&mut self, repo: &str) -> View {
        let done = |p: &Panel| matches!(p, Panel::Done { .. });
        self.until(repo, |v| {
            v.repo.as_deref() == Some(repo) && done(&v.status) && done(&v.map)
        })
        .await
    }

    async fn stop(self) {
        self.cmds.send(Cmd::Shutdown).ok();
        tokio::time::timeout(Duration::from_secs(20), self.task)
            .await
            .expect("shutdown")
            .unwrap();
    }

    /// No snapshot ever showed a payload that belongs to another repository, or relations
    /// of another note than the one shown.
    fn assert_no_foreign_payload(&self) {
        for view in &self.seen {
            for panel in [&view.outbound, &view.inbound] {
                if let Panel::Done {
                    data: Some(data), ..
                } = panel
                {
                    let note = &done(&view.note).1["result"];
                    assert_eq!(
                        (&data["result"]["id"], &data["result"]["revision"]),
                        (&note["id"], &note["revision"]),
                        "relations of another note in {view:?}"
                    );
                }
            }
            for panel in [
                &view.status,
                &view.map,
                &view.search,
                &view.detail,
                &view.callers,
                &view.callees,
                &view.impact,
                &view.changes,
                &view.checks,
                &view.notes,
                &view.note,
                &view.outbound,
                &view.inbound,
            ]
            .into_iter()
            .chain(view.last_map.as_ref())
            {
                if let Panel::Done {
                    data: Some(data), ..
                } = panel
                {
                    let from = data["repo"].as_str().or(data["name"].as_str());
                    assert_eq!(from, view.repo.as_deref(), "stale payload in {view:?}");
                }
            }
        }
    }
}

fn index_of(panel: &Panel) -> &IndexState {
    match panel {
        Panel::Done { index, .. } => index,
        other => panic!("not done: {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn missing_folder_empty_registry_and_broken_registry_differ() {
    let fx = Fixture::new("folders");
    let mut app = fx.app(Some("nowhere"));
    let v = app
        .until("unavailable", |v| {
            !matches!(v.folder, FolderState::Queued | FolderState::Checking)
        })
        .await;
    assert_eq!(
        v.folder,
        FolderState::Unavailable {
            cause: "folder does not exist".into()
        }
    );
    assert!(!fx.path("nowhere").exists(), "the check must not create it");

    app.send(Cmd::Folder(Ok(Some(fx.path("empty")))));
    let v = app.until("empty", |v| v.folder == FolderState::Empty).await;
    assert!(v.repos.is_empty());
    assert_eq!(v.core_version, "0.7.0");
    assert_eq!(riltra_desktop::CORE_VERSION, v.core_version);

    std::fs::write(fx.path("empty/registry.json"), "{not json").unwrap();
    app.send(Cmd::Retry);
    app.until(
        "failed",
        |v| matches!(&v.folder, FolderState::Failed { error, .. } if error == "store_error"),
    )
    .await;

    // The default folder may be absent: an empty registry, and still absent afterwards.
    app.send(Cmd::Folder(Ok(None)));
    app.until("default empty", |v| v.folder == FolderState::Empty)
        .await;
    assert!(!fx.path("no-appdata").exists());

    app.send(Cmd::Folder(Err("unreadable".into())));
    app.until("preference", |v| {
        matches!(v.folder, FolderState::Unavailable { .. })
    })
    .await;
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn indexed_repository_when_git_is_missing() {
    let fx = Fixture::new("missing-git");
    let empty = fx.path("no-git");
    std::fs::create_dir_all(&empty).unwrap();
    let isolated_core = empty.join(if cfg!(windows) { "core.exe" } else { "core" });
    std::fs::copy(core(), &isolated_core).unwrap();
    if cfg!(windows) {
        let windows = PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot"));
        for dir in [windows.join("System32"), windows] {
            assert!(
                !dir.join("git.exe").is_file(),
                "Git is discoverable outside PATH in {}",
                dir.display()
            );
        }
    }
    let mut app = fx.app_with_path(isolated_core, Some("home"), Some(empty));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    let v = app
        .until("status and map finished", |v| {
            !pending(&v.status)
                && !pending(&v.map)
                && v.status != Panel::Idle
                && v.map != Panel::Idle
        })
        .await;
    let (_, status) = done(&v.status);
    assert_eq!(status["git"]["present"], true);
    assert_eq!(status["git"]["valid"], false);
    assert!(matches!(
        index_of(&v.status),
        IndexState::Stale { .. } | IndexState::Unknown { .. }
    ));
    assert!(matches!(
        index_of(&v.map),
        IndexState::Stale { .. } | IndexState::Unknown { .. }
    ));
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn no_index_stale_and_schema_mismatch_are_distinct_states() {
    let fx = Fixture::new("states");
    let mut app = fx.app(Some("home"));
    let v = app.until("ready", |v| v.folder == FolderState::Ready).await;
    assert_eq!(
        v.repos.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
        ["bare", "one", "two"]
    );
    assert_eq!(v.repo, None, "no repository is chosen for the user");

    app.send(Cmd::Select("bare".into()));
    let v = app.loaded("bare").await;
    assert_eq!(index_of(&v.status), &IndexState::NoIndex);
    assert_eq!(index_of(&v.map), &IndexState::NoIndex);

    std::fs::write(fx.path("one/src/new.rs"), "fn n() {}\n").unwrap();
    for args in [
        &["add", "-A"][..],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.invalid",
            "commit",
            "-qm",
            "next",
        ],
    ] {
        ok(Command::new(real_git())
            .arg("-C")
            .arg(fx.path("one"))
            .args(args));
    }
    app.send(Cmd::Select("one".into()));
    let v = app.loaded("one").await;
    assert!(
        matches!(index_of(&v.status), IndexState::Stale { reasons } if reasons.iter().any(|r| r == "head-changed"))
    );

    // Only the version number in the SQLite header (bytes 60..64) is changed.
    let db = fx.path("home/index/two.db");
    for (version, expected) in [
        (5u32, IndexState::SchemaOlder),
        (7, IndexState::SchemaNewer),
    ] {
        let mut bytes = std::fs::read(&db).unwrap();
        bytes[60..64].copy_from_slice(&version.to_be_bytes());
        std::fs::write(&db, bytes).unwrap();
        app.send(Cmd::Select("bare".into()));
        app.loaded("bare").await;
        app.send(Cmd::Select("two".into()));
        let v = app.loaded("two").await;
        assert_eq!(index_of(&v.status), &expected);
        assert_eq!(index_of(&v.map), &expected);
    }
    app.assert_no_foreign_payload();
    app.stop().await;
}

fn repair_of(panel: &Panel) -> Option<&Repair> {
    match panel {
        Panel::Done { repair, .. } => repair.as_ref(),
        _ => None,
    }
}

/// What the core itself put in `index_status.repair`, read from the payload kept unchanged.
fn core_repair(panel: &Panel) -> Option<Repair> {
    let Panel::Done {
        data: Some(data), ..
    } = panel
    else {
        return None;
    };
    let repair = &data["index_status"]["repair"];
    Some(Repair {
        condition: repair["condition"].as_str()?.to_string(),
        message: repair["message"].as_str().map(String::from),
        command: repair["command"].as_str().map(String::from),
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn index_repair_guidance_is_only_what_the_core_sent() {
    let fx = Fixture::new("repair-guidance");
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("bare".into()));
    let v = app.loaded("bare").await;
    // Whatever core is bundled, the panel holds the core's guidance and nothing of its own.
    assert_eq!(repair_of(&v.status), core_repair(&v.status).as_ref());
    // A core that has the repair contract names the command; the check runs when one is given.
    if std::env::var_os("RILTRA_TEST_CORE_REPAIR").is_some() {
        let repair = repair_of(&v.status).expect("a repair for a repository with no index");
        assert_eq!(repair.condition, "no_index");
        assert_eq!(repair.command.as_deref(), Some("riltra index --repo bare"));
    }
    // A healthy index has none.
    app.send(Cmd::Select("two".into()));
    let v = app.loaded("two").await;
    assert_eq!(repair_of(&v.status), None);
    app.assert_no_foreign_payload();
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_for_the_previous_repository_or_folder_never_appears() {
    let fx = Fixture::new("stale");
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;

    // Control: left alone, a slow request does arrive. One query calls git many times.
    fx.hold(300);
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;

    fx.hold(20_000);
    app.send(Cmd::Select("two".into()));
    app.until("running", |v| {
        v.status == Panel::Loading && v.map == Panel::Queued
    })
    .await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    fx.hold(0);
    let started = Instant::now();
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "waited for the old request"
    );

    fx.hold(20_000);
    app.send(Cmd::Select("two".into()));
    app.until("running", |v| v.status == Panel::Loading).await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    fx.hold(0);
    app.send(Cmd::Folder(Ok(Some(fx.path("other")))));
    let switched = app.seen.len();
    let v = app
        .until("new folder", |v| {
            v.folder == FolderState::Ready && v.folder_path.ends_with("other")
        })
        .await;
    assert_eq!(v.repo, None);
    assert_eq!((&v.status, &v.map), (&Panel::Idle, &Panel::Idle));
    assert_eq!(
        v.repos.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
        ["three"]
    );
    app.send(Cmd::Select("three".into()));
    app.loaded("three").await;
    // Nothing from the old folder turns up later either.
    assert!(
        tokio::time::timeout(Duration::from_secs(3), app.views.recv())
            .await
            .is_err()
    );
    assert!(app.seen[switched..]
        .iter()
        .all(|v| v.repo.as_deref() != Some("two")));
    app.assert_no_foreign_payload();
    app.stop().await;
    assert_eq!(
        std::fs::read_dir(fx.path("temp")).unwrap().count(),
        0,
        "temp folders left"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_project_seen_before_shows_its_last_map_while_it_is_asked_again() {
    let fx = Fixture::new("last-map");
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    let one = app.loaded("one").await;
    app.send(Cmd::Select("two".into()));
    let two = app.loaded("two").await;
    assert_eq!(two.last_map, None);

    app.send(Cmd::Select("one".into()));
    let back = app
        .until("one again", |v| v.repo.as_deref() == Some("one"))
        .await;
    assert_eq!(back.last_map.as_ref(), Some(&one.map));
    assert!(!matches!(back.map, Panel::Done { .. }), "{:?}", back.map);
    // Left while its map is still on the way: nothing of it may show under the other.
    app.until("asked again", |v| v.map == Panel::Loading).await;
    app.send(Cmd::Select("two".into()));
    let now = app.loaded("two").await;
    assert_eq!(now.last_map, None);
    app.assert_no_foreign_payload();
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_and_timeout_end_the_request_and_the_next_one_works() {
    let fx = Fixture::new("cancel");
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;

    fx.hold(20_000);
    app.send(Cmd::Select("one".into()));
    app.until("running", |v| v.status == Panel::Loading).await;
    app.send(Cmd::Cancel(Target::Map));
    app.until("queued one cancelled", |v| {
        v.map == Panel::Cancelled && v.status == Panel::Loading
    })
    .await;
    app.send(Cmd::Cancel(Target::Status));
    app.until("running one cancelled", |v| v.status == Panel::Cancelled)
        .await;

    app.send(Cmd::Timeout(Duration::from_secs(2)));
    app.send(Cmd::Reload);
    app.until("timeout", |v| v.status == Panel::TimedOut).await;

    fx.hold(0);
    app.send(Cmd::Timeout(Duration::from_secs(30)));
    app.send(Cmd::Reload);
    app.loaded("one").await;

    app.send(Cmd::Timeout(Duration::ZERO));
    app.send(Cmd::Retry);
    app.until("folder timeout", |v| {
        v.folder == FolderState::TimedOut && v.repos.is_empty()
    })
    .await;
    app.stop().await;
    assert_eq!(
        std::fs::read_dir(fx.path("temp")).unwrap().count(),
        0,
        "temp folders left"
    );
}

/// The payload and list id of a finished panel.
fn done(panel: &Panel) -> (u64, &serde_json::Value) {
    match panel {
        Panel::Done {
            list,
            data: Some(data),
            ..
        } => (*list, data),
        other => panic!("not done with data: {other:?}"),
    }
}

impl App {
    async fn searched(&mut self, text: &str, mode: Mode) -> View {
        self.send(Cmd::Search {
            text: text.into(),
            mode,
        });
        self.until(text, |v| {
            v.query.as_ref().is_some_and(|q| q.text == text.trim())
                && matches!(v.search, Panel::Done { .. })
        })
        .await
    }

    async fn opened(&mut self, from: Pick, list: u64, index: usize) -> View {
        self.send(Cmd::Open { from, list, index });
        self.until("detail running", |v| {
            matches!(v.detail, Panel::Queued | Panel::Loading)
        })
        .await;
        self.until("detail", |v| matches!(v.detail, Panel::Done { .. }))
            .await
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn definition_history_reloads_and_is_cleared_on_repo_change() {
    let fx = Fixture::new("definition-history");
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;

    let v = app.searched("n", Mode::Name).await;
    let (search_list, found) = done(&v.search);
    let rows = found["results"].as_array().unwrap();
    let main = rows.iter().position(|r| r["name"] == "main").unwrap();
    let one = rows.iter().position(|r| r["name"] == "one").unwrap();
    let v = app.opened(Pick::Results, search_list, main).await;
    let main_list = done(&v.detail).0;
    let main_anchor = done(&v.detail).1["anchors"][0]["resolved"].clone();
    app.send(Cmd::SetCodeTab {
        tab: CodeTab::Source,
        list: main_list,
    });
    app.until("source tab", |v| v.code_tab == CodeTab::Source)
        .await;
    let v = app.opened(Pick::Results, search_list, one).await;
    let one_list = done(&v.detail).0;
    let one_anchor = done(&v.detail).1["anchors"][0]["resolved"].clone();
    app.send(Cmd::SetCodeTab {
        tab: CodeTab::Impact,
        list: one_list,
    });
    let v = app
        .until("impact tab", |v| v.code_tab == CodeTab::Impact)
        .await;
    assert!(v.can_go_back);
    assert!(v.history_inspector);
    let first_move = v.history_move;
    app.send(Cmd::Back);
    let v = app
        .until("back", |v| {
            v.history_move > first_move && matches!(v.detail, Panel::Done { .. })
        })
        .await;
    assert_ne!(done(&v.detail).0, main_list);
    assert_eq!(done(&v.detail).1["anchors"][0]["resolved"], main_anchor);
    assert_eq!(v.code_tab, CodeTab::Source);
    assert_eq!(v.impact, Panel::Idle);
    assert!(v.can_go_forward);
    let back_move = v.history_move;
    app.send(Cmd::SetCodeTab {
        tab: CodeTab::Relations,
        list: one_list,
    });
    app.send(Cmd::Forward);
    let v = app
        .until("forward", |v| {
            v.history_move > back_move && matches!(v.detail, Panel::Done { .. })
        })
        .await;
    assert_ne!(done(&v.detail).0, one_list);
    assert_eq!(done(&v.detail).1["anchors"][0]["resolved"], one_anchor);
    assert_eq!(v.code_tab, CodeTab::Impact);
    assert!(v.can_go_back);
    let forward_move = v.history_move;
    app.send(Cmd::Back);
    let v = app
        .until("back again", |v| {
            v.history_move > forward_move && matches!(v.detail, Panel::Done { .. })
        })
        .await;
    assert_eq!(v.code_tab, CodeTab::Source);
    assert_eq!(done(&v.detail).1["anchors"][0]["resolved"], main_anchor);
    // One step further back is the list the definitions were picked from.
    let before = v.history_move;
    app.send(Cmd::Back);
    let v = app
        .until("the results", |v| {
            v.history_move > before && matches!(v.search, Panel::Done { .. })
        })
        .await;
    assert_eq!(v.detail, Panel::Idle);
    assert!(!v.history_inspector);

    app.send(Cmd::Select("two".into()));
    let v = app.loaded("two").await;
    assert!(!v.can_go_back && !v.can_go_forward);
    app.assert_no_foreign_payload();
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn history_restores_views_and_reloads_inactive_panels() {
    let fx = Fixture::new("view-history");
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;
    app.send(Cmd::Navigate(Screen::Changes));
    let v = app
        .until("changes", |v| {
            v.screen == Screen::Changes
                && matches!(v.changes, Panel::Done { .. })
                && matches!(v.checks, Panel::Done { .. })
        })
        .await;
    assert_eq!(v.changeset.as_ref().unwrap().scope, Scope::All);
    app.send(Cmd::Changes {
        scope: Scope::Staged,
        base: None,
    });
    let v = app
        .until("staged", |v| {
            v.changeset
                .as_ref()
                .is_some_and(|c| c.scope == Scope::Staged)
                && matches!(v.changes, Panel::Done { .. })
                && matches!(v.checks, Panel::Done { .. })
        })
        .await;
    let stale_generation = v.navigation_generation;
    let folder = v.folder_path.clone();
    let before = v.history_move;
    app.send(Cmd::Back);
    let v = app
        .until("back to all", |v| {
            v.history_move > before
                && v.changeset.as_ref().is_some_and(|c| c.scope == Scope::All)
                && matches!(v.changes, Panel::Done { .. })
                && matches!(v.checks, Panel::Done { .. })
        })
        .await;
    assert!(v.can_go_forward);
    app.send(Cmd::UiChanges {
        scope: Scope::Staged,
        base: None,
        screen: Screen::Changes,
        repo: "one".into(),
        folder,
        generation: stale_generation,
    });
    app.quiet().await;
    let change_list = done(&v.changes).0;
    let v = app.searched("one", Mode::Name).await;
    assert_eq!(v.screen, Screen::Code);
    app.send(Cmd::UiChanges {
        scope: Scope::Staged,
        base: None,
        screen: Screen::Changes,
        repo: "one".into(),
        folder: v.folder_path.clone(),
        generation: v.navigation_generation,
    });
    app.quiet().await;
    let code_list = done(&v.search).0;
    let before = v.history_move;
    app.send(Cmd::Back);
    let v = app
        .until("back to changes", |v| {
            v.history_move > before
                && v.screen == Screen::Changes
                && matches!(v.changes, Panel::Done { .. })
                && matches!(v.checks, Panel::Done { .. })
        })
        .await;
    assert_ne!(done(&v.changes).0, change_list);
    let before = v.history_move;
    app.send(Cmd::Forward);
    let v = app
        .until("forward to code", |v| {
            v.history_move > before
                && v.screen == Screen::Code
                && matches!(v.search, Panel::Done { .. })
        })
        .await;
    assert_ne!(done(&v.search).0, code_list);
    app.send(Cmd::Navigate(Screen::Changes));
    let v = app
        .until("changes reloaded", |v| {
            v.screen == Screen::Changes
                && matches!(v.changes, Panel::Done { .. })
                && matches!(v.checks, Panel::Done { .. })
        })
        .await;
    assert_eq!(v.changeset.as_ref().unwrap().scope, Scope::All);
    app.send(Cmd::Select("two".into()));
    let v = app.loaded("two").await;
    assert!(!v.can_go_back && !v.can_go_forward);
    app.assert_no_foreign_payload();
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn history_refreshes_index_status_and_preserves_results_pane() {
    let fx = Fixture::new("history-freshness");
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    let v = app.loaded("one").await;
    assert_eq!(index_of(&v.status), &IndexState::Fresh);
    let v = app.searched("one", Mode::Name).await;
    let v = app.opened(Pick::Results, done(&v.search).0, 0).await;
    assert!(v.history_inspector);
    app.send(Cmd::Navigate(Screen::Overview));
    let v = app
        .until("overview", |v| v.screen == Screen::Overview)
        .await;
    std::fs::write(
        fx.path("one/src/main.rs"),
        "fn main() {}\nfn one() { changed(); }\n",
    )
    .unwrap();
    let before = v.history_move;
    app.send(Cmd::Back);
    let v = app
        .until("refreshed code", |v| {
            v.screen == Screen::Code
                && v.history_move > before
                && matches!(v.status, Panel::Done { .. })
                && matches!(v.detail, Panel::Done { .. })
        })
        .await;
    assert!(v.history_inspector);
    assert!(matches!(index_of(&v.status), IndexState::Stale { .. }));
    assert_ne!(
        done(&v.detail).1["anchors"][0]["source_reason"],
        Value::Null
    );
    // The step before it is the results page, asked again too.
    let before = v.history_move;
    app.send(Cmd::Back);
    let v = app
        .until("the results", |v| {
            v.history_move > before && matches!(v.search, Panel::Done { .. })
        })
        .await;
    assert_eq!(v.detail, Panel::Idle);
    assert!(!v.history_inspector);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn consecutive_note_filters_from_one_view_are_both_applied() {
    let fx = Fixture::new("history-filters");
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;
    app.send(Cmd::Navigate(Screen::Knowledge));
    let v = app
        .until("knowledge", |v| v.screen == Screen::Knowledge)
        .await;
    let mut first = query("note", NoteBy::Text);
    first.archived = true;
    let mut second = first.clone();
    second.superseded = true;
    for query in [first, second] {
        app.send(Cmd::UiSearchNotes {
            query,
            screen: Screen::Knowledge,
            repo: "one".into(),
            folder: v.folder_path.clone(),
            generation: v.navigation_generation,
        });
    }
    let v = app
        .until("both filters", |v| {
            v.note_query
                .as_ref()
                .is_some_and(|q| q.archived && q.superseded)
                && matches!(v.notes, Panel::Done { .. })
        })
        .await;
    assert!(v.note_query.unwrap().archived);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn search_candidates_detail_and_source() {
    let fx = Fixture::new("code");
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;

    // A name result has a column, so it opens directly, with its source.
    let v = app.searched("  one ", Mode::Name).await;
    let (list, found) = done(&v.search);
    assert_eq!(found["results"][0]["name"], "one");
    let v = app.opened(Pick::Results, list, 0).await;
    let (_, packet) = done(&v.detail);
    assert_eq!(packet["anchors"][0]["status"], "resolved");
    assert_eq!(packet["snippets"][0]["text"], "fn one() {}");
    assert_eq!(packet["snippets"][0]["check"], "index-digest-match");

    // A words result has no column: the backend answers with candidates, none is chosen.
    let v = app.searched("new", Mode::Words).await;
    assert_eq!(v.detail, Panel::Idle, "a new search drops the old detail");
    let (list, found) = done(&v.search);
    assert_eq!(found["total"], 2);
    let v = app.opened(Pick::Results, list, 0).await;
    let (candidates, packet) = done(&v.detail);
    assert_eq!(packet["anchors"][0]["status"], "ambiguous");
    assert_eq!(packet["anchors"][0]["total"], 2);
    let v = app.opened(Pick::Candidates, candidates, 1).await;
    let (_, packet) = done(&v.detail);
    assert_eq!(packet["anchors"][0]["resolved"]["line"], 3);

    // A click on a list that is no longer shown does nothing.
    app.send(Cmd::Open {
        from: Pick::Candidates,
        list: candidates,
        index: 0,
    });
    assert!(
        tokio::time::timeout(Duration::from_millis(500), app.views.recv())
            .await
            .is_err()
    );

    // Source edited after indexing is not shown as the indexed code.
    std::fs::write(
        fx.path("one/src/main.rs"),
        "fn main() {}\nfn one() { edited() }\n",
    )
    .unwrap();
    let v = app.searched("one", Mode::Name).await;
    let (list, _) = done(&v.search);
    let v = app.opened(Pick::Results, list, 0).await;
    let (_, packet) = done(&v.detail);
    assert_eq!(packet["anchors"][0]["source_included"], false);
    assert_eq!(packet["anchors"][0]["source_reason"], "source-changed");

    // No index is a state, not an empty result.
    app.send(Cmd::Select("bare".into()));
    app.loaded("bare").await;
    let v = app.searched("one", Mode::Name).await;
    assert_eq!(index_of(&v.search), &IndexState::NoIndex);
    app.assert_no_foreign_payload();
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_for_an_earlier_search_or_selection_never_appears() {
    let fx = Fixture::new("search-stale");
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;

    // Control: left alone, a slow search does arrive.
    fx.hold(300);
    app.searched("main", Mode::Name).await;

    // A newer search replaces the running one without waiting for it.
    fx.hold(20_000);
    app.send(Cmd::Search {
        text: "main".into(),
        mode: Mode::Name,
    });
    app.until("running", |v| v.search == Panel::Loading).await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    fx.hold(0);
    let started = Instant::now();
    let from = app.seen.len();
    app.searched("one", Mode::Name).await;
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "waited for the old search"
    );
    for view in &app.seen[from..] {
        if let Panel::Done {
            data: Some(data), ..
        } = &view.search
        {
            assert_eq!(data["query"]["symbol"], "one", "an earlier search appeared");
        }
    }

    // Changing the repository drops the running search with everything of the old one.
    fx.hold(20_000);
    app.send(Cmd::Search {
        text: "main".into(),
        mode: Mode::Name,
    });
    app.until("running", |v| v.search == Panel::Loading).await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    fx.hold(0);
    app.send(Cmd::Select("two".into()));
    let v = app.loaded("two").await;
    assert_eq!(
        (&v.query, &v.search, &v.detail),
        (&None, &Panel::Idle, &Panel::Idle)
    );
    assert!(
        tokio::time::timeout(Duration::from_secs(3), app.views.recv())
            .await
            .is_err()
    );
    app.assert_no_foreign_payload();

    // Blank, over-long and control-character queries are not sent.
    for text in ["   ".to_string(), "x".repeat(201), "a\u{7}b".to_string()] {
        app.send(Cmd::Search {
            text,
            mode: Mode::Name,
        });
    }
    assert!(
        tokio::time::timeout(Duration::from_millis(500), app.views.recv())
            .await
            .is_err()
    );
    app.stop().await;
}

fn varint(mut v: u64, out: &mut Vec<u8>) {
    loop {
        let mut b = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        out.push(b);
        if v == 0 {
            break;
        }
    }
}

fn tag(field: u32, wire: u32, out: &mut Vec<u8>) {
    varint(((field << 3) | wire) as u64, out);
}

fn len_field(field: u32, bytes: &[u8], out: &mut Vec<u8>) {
    tag(field, 2, out);
    varint(bytes.len() as u64, out);
    out.extend_from_slice(bytes);
}

fn str_field(field: u32, value: &str, out: &mut Vec<u8>) {
    len_field(field, value.as_bytes(), out);
}

fn varint_field(field: u32, value: u64, out: &mut Vec<u8>) {
    tag(field, 0, out);
    varint(value, out);
}

fn single_range(line: i64, start: i64, end: i64) -> Vec<u8> {
    let mut r = Vec::new();
    varint_field(1, line as u64, &mut r);
    varint_field(2, start as u64, &mut r);
    varint_field(3, end as u64, &mut r);
    r
}

fn occurrence(symbol: &str, roles: u64, line: i64, start: i64, end: i64) -> Vec<u8> {
    let mut o = Vec::new();
    if !symbol.is_empty() {
        str_field(2, symbol, &mut o);
    }
    varint_field(3, roles, &mut o);
    len_field(8, &single_range(line, start, end), &mut o);
    o
}

fn symbol_info(symbol: &str, display: &str) -> Vec<u8> {
    let mut s = Vec::new();
    str_field(1, symbol, &mut s);
    str_field(6, display, &mut s);
    s
}

fn document(rel: &str, occs: &[Vec<u8>], symbols: &[Vec<u8>]) -> Vec<u8> {
    let mut d = Vec::new();
    str_field(1, rel, &mut d);
    for o in occs {
        len_field(2, o, &mut d);
    }
    for s in symbols {
        len_field(3, s, &mut d);
    }
    varint_field(6, 1, &mut d);
    d
}

/// Full SCIP index payload with UTF-8 positions and the given documents.
fn index_bytes(root: &Path, docs: &[Vec<u8>]) -> Vec<u8> {
    let mut tool = Vec::new();
    str_field(1, "scip-test-cli", &mut tool);
    str_field(2, "1.0", &mut tool);
    let mut md = Vec::new();
    len_field(2, &tool, &mut md);
    str_field(
        3,
        &format!("file://{}", root.to_string_lossy().replace('\\', "/")),
        &mut md,
    );
    varint_field(4, 1, &mut md);
    let mut out = Vec::new();
    len_field(1, &md, &mut out);
    for d in docs {
        len_field(2, d, &mut out);
    }
    out
}

fn module_occurrence(symbol: &str) -> Vec<u8> {
    let mut range = Vec::new();
    varint_field(1, 0, &mut range);
    varint_field(2, 0, &mut range);
    varint_field(3, 1, &mut range);
    varint_field(4, 11, &mut range);
    let mut occurrence = Vec::new();
    str_field(2, symbol, &mut occurrence);
    varint_field(3, 1, &mut occurrence);
    len_field(9, &range, &mut occurrence);
    occurrence
}

impl Fixture {
    /// The semantic index of repository `one`: its function is a hub. Returns the symbol.
    fn import_one(&self) -> &'static str {
        let fx = self;
        let symbol = "scip-test test pkg 1.0.0 crate/one().";
        let doc = document(
            "src/main.rs",
            &[
                module_occurrence("scip-test test pkg 1.0.0 crate/"),
                occurrence(symbol, 1, 1, 3, 6),
                occurrence(symbol, 0, 0, 12, 15),
            ],
            &[symbol_info(symbol, "one")],
        );
        let scip = fx.path("semantic.scip");
        std::fs::write(&scip, index_bytes(&fx.path("one"), &[doc])).unwrap();
        fx.riltra(
            "home",
            &[
                "semantic",
                "import",
                "--repo",
                "one",
                "--scip",
                scip.to_str().unwrap(),
            ],
        );
        symbol
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn semantic_import_with_enclosing_occurrence_exposes_proven_relations_and_map_hubs() {
    let fx = Fixture::new("semantic-map");
    let symbol = fx.import_one();
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    let v = app.loaded("one").await;
    let map = done(&v.map).1;
    let area = map["areas"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["area"] == "src")
        .unwrap();
    assert!(
        area["hubs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|hub| hub["name"] == "one" && hub["inbound_proven"].as_u64().unwrap_or(0) > 0),
        "{area}"
    );
    assert!(area["proven_internal"].as_u64().unwrap_or(0) > 0, "{area}");
    // The app shows no flows, so it does not ask the core to build them.
    assert_eq!(map["flows"].as_array().map(Vec::len), Some(0), "{map}");
    assert!(
        map["omissions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|o| o["section"] == "flows" && o["reason"] == "not_requested"),
        "{map}"
    );
    let v = app.searched("one", Mode::Name).await;
    let v = app.opened(Pick::Results, done(&v.search).0, 0).await;
    let detail = done(&v.detail).0;
    app.send(Cmd::EnsureCodeTab {
        tab: CodeTab::Relations,
        list: detail,
    });
    app.until("relations", |v| {
        matches!(v.callers, Panel::Done { .. }) && matches!(v.callees, Panel::Done { .. })
    })
    .await;
    app.send(Cmd::SetCodeTab {
        tab: CodeTab::Impact,
        list: detail,
    });
    app.send(Cmd::EnsureCodeTab {
        tab: CodeTab::Impact,
        list: detail,
    });
    let v = app
        .until("impact", |v| matches!(v.impact, Panel::Done { .. }))
        .await;
    let callers = done(&v.callers).1;
    assert_eq!(callers["anchor"]["kind"], "semantic");
    assert_eq!(callers["anchor"]["symbol_uri"], symbol);
    assert!(
        callers["edges"]
            .as_array()
            .unwrap()
            .iter()
            .any(|edge| edge["kind"] == "CALLS"),
        "{callers}"
    );
    let impact = done(&v.impact).1;
    assert!(
        impact["paths"]
            .as_array()
            .unwrap()
            .iter()
            .any(|path| path["basis"] == "proven"
                && path["edges"]
                    .as_array()
                    .is_some_and(|edges| edges.iter().any(|edge| edge["kind"] == "CALLS"))),
        "{impact}"
    );
    app.assert_no_foreign_payload();
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn semantic_definition_start_resolves_the_imported_caller() {
    let fx = Fixture::new("semantic-narrow");
    let symbol = "scip-test test pkg 1.0.0 crate/one().";
    let doc = document(
        "src/main.rs",
        &[
            occurrence(symbol, 1, 1, 3, 6),
            occurrence(symbol, 0, 0, 12, 15),
        ],
        &[symbol_info(symbol, "one")],
    );
    let scip = fx.path("semantic.scip");
    std::fs::write(&scip, index_bytes(&fx.path("one"), &[doc])).unwrap();
    fx.riltra(
        "home",
        &[
            "semantic",
            "import",
            "--repo",
            "one",
            "--scip",
            scip.to_str().unwrap(),
        ],
    );
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    let v = app.loaded("one").await;
    let area = done(&v.map).1["areas"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["area"] == "src")
        .unwrap();
    assert!(area["hubs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|h| h["name"] == "one" && h["inbound_proven"].as_u64().unwrap_or(0) > 0));
    let v = app.searched("one", Mode::Name).await;
    app.opened(Pick::Results, done(&v.search).0, 0).await;
    app.send(Cmd::Relations);
    let v = app
        .until("callers", |v| matches!(v.callers, Panel::Done { .. }))
        .await;
    let callers = done(&v.callers).1;
    let cli: Value = serde_json::from_str(&ok(Command::new(core())
        .args([
            "callers",
            "--repo",
            "one",
            "--path",
            "src/main.rs",
            "--line",
            "2",
            "--col",
            "1",
        ])
        .env("RILTRA_HOME", fx.path("home"))))
    .unwrap();
    assert_eq!(
        callers, &cli,
        "desktop must retain the core's caller payload"
    );
    assert_eq!(callers["anchor"]["kind"], "semantic", "{callers}");
    assert_eq!(callers["anchor"]["symbol_uri"], symbol, "{callers}");
    assert!(
        callers["edges"]
            .as_array()
            .unwrap()
            .iter()
            .any(|edge| edge["kind"] == "CALLS" && edge["precision"] == "Exact"),
        "{callers}"
    );
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn relations_and_impact_belong_to_the_open_definition() {
    let fx = Fixture::new("relations");
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;
    let ran = |p: &Panel| matches!(p, Panel::Done { .. });

    // Without a resolved definition there is nothing to relate.
    let v = app.searched("new", Mode::Words).await;
    let (list, _) = done(&v.search);
    app.opened(Pick::Results, list, 0).await;
    app.send(Cmd::Relations);
    app.send(Cmd::Impact);
    assert!(
        tokio::time::timeout(Duration::from_millis(500), app.views.recv())
            .await
            .is_err()
    );

    let v = app.searched("main", Mode::Name).await;
    let (list, _) = done(&v.search);
    app.opened(Pick::Results, list, 0).await;
    app.send(Cmd::Relations);
    let v = app
        .until("relations", |v| ran(&v.callers) && ran(&v.callees))
        .await;
    let (list, callees) = done(&v.callees);
    assert_eq!(callees["edges"][0]["callee_name"], "one");
    assert_eq!(callees["edges"][0]["kind"], "POTENTIAL_CALL");
    assert_eq!(v.impact, Panel::Idle, "impact is asked for on its own");

    // A callee is only a name: it is looked up, and everything of `main` goes.
    let v = app.opened(Pick::Callees, list, 0).await;
    assert_eq!(done(&v.detail).1["snippets"][0]["text"], "fn one() {}");
    assert_eq!((&v.callers, &v.callees), (&Panel::Idle, &Panel::Idle));

    app.send(Cmd::Impact);
    let v = app.until("impact", |v| ran(&v.impact)).await;
    let (_, impact) = done(&v.impact);
    assert_eq!(impact["verdict"], "UNKNOWN");
    assert_eq!(impact["completeness"]["status"], "partial");

    // A running relation request is not waited for once another definition is opened.
    let v = app.searched("main", Mode::Name).await;
    let (list, _) = done(&v.search);
    app.opened(Pick::Results, list, 0).await;
    fx.hold(20_000);
    app.send(Cmd::Relations);
    app.until("running", |v| v.callers == Panel::Loading).await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    fx.hold(0);
    let started = Instant::now();
    let v = app.opened(Pick::Results, list, 0).await;
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "waited for the relations"
    );
    assert_eq!((&v.callers, &v.callees), (&Panel::Idle, &Panel::Idle));
    assert!(
        tokio::time::timeout(Duration::from_secs(3), app.views.recv())
            .await
            .is_err()
    );
    app.assert_no_foreign_payload();
    app.stop().await;
}

/// The folder shown for "Default" is the one the sidecar reads, even though the sidecar
/// gets its own TMP/TEMP, where the core's last fallback would otherwise end up.
#[tokio::test(flavor = "multi_thread")]
async fn the_sidecar_reads_the_default_folder_that_is_shown() {
    let fx = Fixture::new("default");
    fx.riltra(
        "no-appdata/riltra",
        &[
            "init",
            "--name",
            "demo",
            "--repo",
            fx.path("one").to_str().unwrap(),
        ],
    );
    // `base` in the fixture; on other systems the default is below `.config`.
    let mut app = fx.app(None);
    let v = app
        .until("default folder", |v| {
            !matches!(v.folder, FolderState::Queued | FolderState::Checking)
        })
        .await;
    assert_eq!(v.folder, FolderState::Ready, "{}", v.folder_path);
    assert_eq!(v.repos[0].name, "demo");
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_folder_change_and_timeout_apply_while_the_sidecar_starts() {
    let fx = Fixture::new("startup");
    let bin = fx.slow_core(20_000);
    let mut app = fx.app_with(bin, Some("home"));
    app.until("queued", |v| v.folder == FolderState::Queued)
        .await;
    tokio::time::sleep(Duration::from_millis(700)).await;

    let started = Instant::now();
    app.send(Cmd::Cancel(Target::Folder));
    let v = app
        .until("startup ended", |v| v.folder != FolderState::Queued)
        .await;
    assert_eq!(v.folder, FolderState::Cancelled);
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "waited for the handshake"
    );

    // Another folder is chosen while a start hangs: it gets a start of its own.
    app.send(Cmd::Retry);
    app.until("queued again", |v| v.folder == FolderState::Queued)
        .await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    fx.slow_core(0);
    let started = Instant::now();
    app.send(Cmd::Folder(Ok(Some(fx.path("other")))));
    let v = app
        .until("other folder", |v| v.folder == FolderState::Ready)
        .await;
    assert!(
        started.elapsed() < Duration::from_secs(8),
        "waited for the old start"
    );
    assert_eq!(
        v.repos.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
        ["three"]
    );

    // A start that never finishes is a timeout like any other request.
    fx.slow_core(20_000);
    app.send(Cmd::Timeout(Duration::from_secs(2)));
    app.send(Cmd::Retry);
    app.until("start timeout", |v| v.folder == FolderState::TimedOut)
        .await;
    app.stop().await;
    assert_eq!(
        std::fs::read_dir(fx.path("temp")).unwrap().count(),
        0,
        "temp folders left"
    );
}

fn git_in(dir: &Path, args: &[&str]) {
    ok(Command::new(real_git()).arg("-C").arg(dir).args(args));
}

impl Fixture {
    /// One unstaged edit, one staged file and a test file with a matching name.
    fn dirty(&self, repo: &str) {
        let dir = self.path(repo);
        std::fs::write(
            dir.join("src/main.rs"),
            format!("fn main() {{ {repo}(); }}\nfn {repo}() {{ let _ = 1; }}\n"),
        )
        .unwrap();
        std::fs::write(dir.join("src/staged.rs"), "fn staged() {}\n").unwrap();
        git_in(&dir, &["add", "src/staged.rs"]);
    }

    /// Private index copies that the core currently has under the app's temp folder.
    fn index_copies(&self) -> usize {
        std::fs::read_dir(self.path("temp"))
            .into_iter()
            .flatten()
            .flatten()
            .flat_map(|sidecar| std::fs::read_dir(sidecar.path()).into_iter().flatten())
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("riltra-changes-")
            })
            .filter(|e| e.path().join("index").is_file())
            .count()
    }
}

fn changes(scope: Scope, base: Option<&str>) -> Cmd {
    Cmd::Changes {
        scope,
        base: base.map(String::from),
    }
}

fn both_done(v: &View) -> bool {
    matches!(v.changes, Panel::Done { .. }) && matches!(v.checks, Panel::Done { .. })
}

#[tokio::test(flavor = "multi_thread")]
async fn changes_then_checks_by_scope_and_a_definition_opens() {
    let fx = Fixture::new("changes");
    fx.dirty("one");
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    let v = app.loaded("one").await;
    assert_eq!(
        (&v.changes, &v.checks),
        (&Panel::Idle, &Panel::Idle),
        "changes is asked for on its own"
    );

    app.send(changes(Scope::All, None));
    let v = app.until("both", both_done).await;
    assert!(
        app.seen
            .iter()
            .any(|v| matches!(v.changes, Panel::Done { .. })
                && !matches!(v.checks, Panel::Done { .. })),
        "changes is answered before checks"
    );
    let (list, all) = done(&v.changes);
    assert_eq!(all["scope"], "all");
    assert_eq!(all["total_files"], 2);
    let (_, checks) = done(&v.checks);
    assert!(checks["disclaimer"]
        .as_str()
        .unwrap()
        .contains("ran no test"));
    assert_eq!(checks["test_candidates"][0]["basis"], "path-convention");
    assert!(matches!(index_of(&v.changes), IndexState::Stale { .. }));

    // The first definition of the list, in the order of the payload.
    let name = all["files"][0]["definitions"][0]["name"]
        .as_str()
        .map(String::from)
        .or_else(|| {
            all["files"][1]["definitions"][0]["name"]
                .as_str()
                .map(String::from)
        })
        .unwrap();
    let v = app.opened(Pick::Changes, list, 0).await;
    let (_, packet) = done(&v.detail);
    assert_eq!(packet["anchors"][0]["status"], "resolved", "{name}");

    for (scope, base, files) in [
        (Scope::Unstaged, None, 1),
        (Scope::Staged, None, 1),
        (Scope::Compare, Some(" HEAD "), 2),
    ] {
        app.send(changes(scope, base));
        app.until("reset", |v| v.changes == Panel::Queued).await;
        let v = app.until("scope", both_done).await;
        assert_eq!(done(&v.changes).1["total_files"], files, "{scope:?}");
    }

    // An unknown ref is the core's answer; a missing or option-like one is never sent.
    app.send(changes(Scope::Compare, Some("no-such-ref")));
    app.until("bad ref", |v| {
        matches!(&v.changes, Panel::Failed { message, .. } if message.contains("no-such-ref"))
            && matches!(v.checks, Panel::Failed { .. })
    })
    .await;
    for cmd in [
        changes(Scope::Compare, None),
        changes(Scope::Compare, Some("  ")),
        changes(Scope::Compare, Some("-x")),
        changes(Scope::All, Some("HEAD")),
    ] {
        app.send(cmd);
    }
    assert!(
        tokio::time::timeout(Duration::from_millis(500), app.views.recv())
            .await
            .is_err()
    );

    // Without an index, files still come from Git and the state says why callers are missing.
    app.send(Cmd::Select("bare".into()));
    app.loaded("bare").await;
    fx.dirty("bare");
    app.send(changes(Scope::All, None));
    let v = app.until("bare", both_done).await;
    assert_eq!(index_of(&v.changes), &IndexState::NoIndex);
    assert_eq!(done(&v.changes).1["total_files"], 2);

    // The same two requests with an older and a newer index schema (header bytes 60..64).
    fx.dirty("two");
    let db = fx.path("home/index/two.db");
    for (version, expected) in [
        (5u32, IndexState::SchemaOlder),
        (7, IndexState::SchemaNewer),
    ] {
        let mut bytes = std::fs::read(&db).unwrap();
        bytes[60..64].copy_from_slice(&version.to_be_bytes());
        std::fs::write(&db, bytes).unwrap();
        app.send(Cmd::Select("bare".into()));
        app.loaded("bare").await;
        app.send(Cmd::Select("two".into()));
        app.loaded("two").await;
        app.send(changes(Scope::All, None));
        let v = app.until("schema", both_done).await;
        assert_eq!(index_of(&v.changes), &expected);
        assert_eq!(index_of(&v.checks), &expected);
        assert_eq!(done(&v.changes).1["total_files"], 2);
    }
    app.assert_no_foreign_payload();
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_during_changes_leaves_the_index_and_no_copy() {
    let fx = Fixture::new("changes-cancel");
    fx.dirty("one");
    let index = fx.path("one/.git/index");
    let before = (
        std::fs::read(&index).unwrap(),
        std::fs::metadata(&index).unwrap().modified().unwrap(),
    );
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;

    std::fs::write(fx.path("shim/hold_env.txt"), "GIT_INDEX_FILE").unwrap();
    fx.hold(20_000);
    app.send(changes(Scope::All, None));
    app.until("running", |v| v.changes == Panel::Loading).await;
    let deadline = Instant::now() + Duration::from_secs(15);
    while fx.index_copies() == 0 {
        assert!(Instant::now() < deadline, "no private index copy appeared");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    let started = Instant::now();
    app.send(Cmd::Cancel(Target::Checks));
    app.send(Cmd::Cancel(Target::Changes));
    app.until("cancelled", |v| v.changes == Panel::Cancelled)
        .await;
    assert!(started.elapsed() < Duration::from_secs(10));
    assert_eq!(fx.index_copies(), 0, "the copy of the index is removed");
    assert_eq!(
        (
            std::fs::read(&index).unwrap(),
            std::fs::metadata(&index).unwrap().modified().unwrap()
        ),
        before
    );

    // A changes request has six times the base limit, then times out like the others.
    app.send(Cmd::Timeout(Duration::from_millis(500)));
    let started = Instant::now();
    app.send(Cmd::Reload);
    app.send(Cmd::Cancel(Target::Status));
    app.send(Cmd::Cancel(Target::Map));
    app.send(Cmd::Cancel(Target::Checks));
    app.until("timed out", |v| v.changes == Panel::TimedOut)
        .await;
    assert!(
        started.elapsed() > Duration::from_millis(2_500),
        "timed out before six times the base limit"
    );
    assert_eq!(fx.index_copies(), 0);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_oversize_answer_is_refused_and_the_next_request_works() {
    let fx = Fixture::new("payload");
    let many: String = (0..300).map(|i| format!("fn f{i}() {{}}\n")).collect();
    std::fs::write(fx.path("one/src/many.rs"), many).unwrap();
    fx.max_line.set(32 * 1024);
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;

    app.send(changes(Scope::All, None));
    app.send(Cmd::Cancel(Target::Checks));
    app.until(
        "refused",
        |v| matches!(&v.changes, Panel::Failed { error, .. } if error == "payload_too_large"),
    )
    .await;
    app.send(Cmd::Select("two".into()));
    app.loaded("two").await;
    app.stop().await;
}

/// The default folder the adapter shows is the one the core really uses.
#[test]
fn the_default_folder_matches_the_core() {
    let fx = Fixture::new("parity");
    let base = fx.path("base");
    std::fs::create_dir_all(&base).unwrap();
    let key = if cfg!(windows) { "APPDATA" } else { "HOME" };
    ok(Command::new(core())
        .args(["init", "--name", "p", "--repo"])
        .arg(fx.path("one"))
        .env_remove("RILTRA_HOME")
        .env(key, &base));
    let choice = riltra_desktop::folder::resolve(None, None, base.to_str());
    assert!(
        choice.path.join("registry.json").is_file(),
        "{}",
        choice.path.display()
    );
}

impl Fixture {
    /// One `riltra knowledge` write in `home`, its JSON on stdin.
    fn knowledge(&self, args: &[&str], input: Value) {
        let mut child = Command::new(core())
            .arg("knowledge")
            .args(args)
            .args(["--input", "-"])
            .env("RILTRA_HOME", self.path("home"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("run");
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(input.to_string().as_bytes()).unwrap();
        drop(stdin);
        let out = child.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn note(&self, repo: &str, id: &str, title: &str, body: &str, evidence: Value) {
        self.knowledge(
            &["create", "--repo", repo],
            json!({"id": id, "kind": "decision", "title": title, "body": body,
                   "status": "active", "author": "t", "evidence": evidence}),
        );
    }

    fn update(&self, repo: &str, id: &str, revision: &str, input: Value) {
        self.knowledge(
            &[
                "update",
                "--repo",
                repo,
                "--id",
                id,
                "--expected-revision",
                revision,
            ],
            input,
        );
    }

    /// `d1` (bound to `fn <repo>` at revision 1, now at revision 2 without evidence), `d2`
    /// (supports `d1`, then superseded by it) and `d3` with evidence `src/main.rs`.
    fn notes(&self, repo: &str) {
        let main = json!([{"path": "src/main.rs"}]);
        self.note(repo, "d1", "first title", "alpha", main.clone());
        self.knowledge(
            &[
                "bind",
                "--repo",
                repo,
                "--path",
                "src/main.rs",
                "--line",
                "2",
                "--col",
                "4",
            ],
            json!({"record_id": "d1", "record_revision": 1, "relation": "documents",
                   "author": "t", "rationale": "why", "provenance": "test"}),
        );
        self.update(
            repo,
            "d1",
            "1",
            json!({"title": "second title", "body": "alpha", "status": "active",
                   "author": "t", "evidence": []}),
        );
        self.note(repo, "d2", "other", "second thoughts", json!([]));
        self.knowledge(
            &["link", "--repo", repo],
            json!({"relation_id": "r1", "src_id": "d2", "src_revision": 1, "dst_id": "d1",
                   "dst_revision": 1, "kind": "supports", "author": "t", "rationale": "why"}),
        );
        self.update(
            repo,
            "d2",
            "1",
            json!({"title": "other", "body": "second thoughts", "status": "superseded",
                   "author": "t", "evidence": [], "reason": "replaced",
                   "superseded_by": {"id": "d1", "revision": 2}}),
        );
        self.note(repo, "d3", "third", "gamma", main);
    }
}

fn query(text: &str, by: NoteBy) -> NoteQuery {
    NoteQuery {
        text: text.into(),
        by,
        kind: None,
        archived: false,
        superseded: false,
        retracted: false,
    }
}

/// `(id, revision)` of every note on the page shown.
fn hits(v: &View) -> Vec<(String, u64)> {
    done(&v.notes).1["result"]["hits"]
        .as_array()
        .expect("hits")
        .iter()
        .map(|h| {
            (
                h["id"].as_str().unwrap().into(),
                h["revision"].as_u64().unwrap(),
            )
        })
        .collect()
}

fn ids(v: &View) -> Vec<String> {
    let mut ids: Vec<String> = hits(v).into_iter().map(|h| h.0).collect();
    ids.sort();
    ids
}

impl App {
    /// Send a command that asks for notes, and wait for the answer to that request.
    async fn asked_notes(&mut self, cmd: Cmd) -> View {
        self.send(cmd);
        self.until("notes queued", |v| v.notes == Panel::Queued)
            .await;
        self.until("notes", |v| {
            !matches!(v.notes, Panel::Queued | Panel::Loading)
        })
        .await
    }

    async fn noted(&mut self, query: NoteQuery) -> View {
        self.asked_notes(Cmd::SearchNotes(query)).await
    }

    /// No snapshot follows: the command was ignored.
    async fn quiet(&mut self) {
        let got = tokio::time::timeout(Duration::from_millis(500), self.views.recv()).await;
        assert!(got.is_err(), "unexpected view: {got:?}");
    }
}

fn assert_no_notes(v: &View) {
    assert_eq!(v.note_query, None);
    assert_eq!(v.note_binding, None);
    for panel in [&v.notes, &v.note, &v.outbound, &v.inbound] {
        assert_eq!(panel, &Panel::Idle);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn notes_search_by_text_path_and_filters() {
    let fx = Fixture::new("notes-search");
    fx.notes("one");
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;

    // Without a repository there is nothing to search.
    app.send(Cmd::SearchNotes(query("title", NoteBy::Text)));
    app.quiet().await;

    // No knowledge store: an empty answer at generation 0, and no store is made.
    app.send(Cmd::Select("two".into()));
    app.loaded("two").await;
    let v = app.noted(query("title", NoteBy::Text)).await;
    assert_eq!(index_of(&v.notes), &IndexState::NotApplicable);
    assert_eq!(done(&v.notes).1["generation"], 0);
    assert_eq!(hits(&v), []);
    assert!(!fx.path("home/knowledge/two.db").exists());

    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;
    let v = app.noted(query("  title ", NoteBy::Text)).await;
    assert_eq!(v.note_query, Some(query("title", NoteBy::Text)));
    assert_eq!(hits(&v), [("d1".to_string(), 2)]);

    // A path is compared byte for byte: only the returned revision's evidence counts.
    let v = app.noted(query("src/main.rs", NoteBy::Path)).await;
    assert_eq!(ids(&v), ["d3"]);
    let v = app.noted(query(" src/main.rs", NoteBy::Path)).await;
    assert_eq!(ids(&v), [""; 0]);
    assert_eq!(done(&v.notes).1["result"]["path"], " src/main.rs");

    let v = app.noted(query("second", NoteBy::Text)).await;
    assert!(!ids(&v).contains(&"d2".to_string()));
    let mut with = query("second", NoteBy::Text);
    with.superseded = true;
    let v = app.noted(with).await;
    assert!(ids(&v).contains(&"d2".to_string()));

    let mut constraint = query("title", NoteBy::Text);
    constraint.kind = Some("constraint".into());
    let v = app.noted(constraint).await;
    assert_eq!(hits(&v), []);
    assert!(done(&v.notes).1["generation"].as_u64().unwrap() > 0);

    let mut other = query("title", NoteBy::Text);
    other.kind = Some("x".into());
    for refused in [
        query("", NoteBy::Text),
        query("   ", NoteBy::Text),
        query("a\u{7}b", NoteBy::Text),
        query(&"x".repeat(201), NoteBy::Text),
        query("", NoteBy::Path),
        query("a\u{7}b", NoteBy::Path),
        // 4097 bytes in 2049 characters: the limit of a path counts bytes.
        query(&format!("{}a", "\u{e9}".repeat(2048)), NoteBy::Path),
        query(&"p".repeat(4097), NoteBy::Path),
        other,
    ] {
        app.send(Cmd::SearchNotes(refused));
    }
    app.quiet().await;
    for length in [201, 4096] {
        let path = "p".repeat(length);
        let v = app.noted(query(&path, NoteBy::Path)).await;
        assert_eq!(done(&v.notes).1["result"]["path"], path.as_str());
    }

    // Each of the other two filters brings back its own status and no other.
    fx.update(
        "one",
        "d3",
        "1",
        json!({"title": "third", "body": "gamma", "status": "archived", "author": "t",
               "evidence": []}),
    );
    fx.note("one", "d4", "fourth", "gamma", json!([]));
    fx.update(
        "one",
        "d4",
        "1",
        json!({"title": "fourth", "body": "gamma", "status": "retracted", "author": "t",
               "evidence": [], "reason": "wrong"}),
    );
    for (archived, retracted, found) in [(true, false, "d3"), (false, true, "d4")] {
        let mut asked = query("gamma", NoteBy::Text);
        (asked.archived, asked.retracted) = (archived, retracted);
        let v = app.noted(asked).await;
        assert_eq!(ids(&v), [found]);
    }
    app.assert_no_foreign_payload();
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_too_large_is_asked_again_smaller() {
    let fx = Fixture::new("notes-large");
    let body = format!("needle {}", "x".repeat(12_000 - 7));
    for i in 0..10 {
        fx.note("one", &format!("n{i}"), "t", &body, json!([]));
    }
    fx.max_line.set(64 * 1024);
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;

    let v = app.noted(query("needle", NoteBy::Text)).await;
    let (list, first) = done(&v.notes);
    assert_eq!(first["pagination"]["limit"], 1);
    assert_eq!(first["pagination"]["total"], 10);
    assert!(
        app.seen
            .iter()
            .all(|v| !matches!(v.notes, Panel::Failed { .. })),
        "a smaller page is asked for, not a failure shown"
    );
    let generation = first["generation"].clone();
    let v = app.asked_notes(Cmd::MoreNotes { list }).await;
    let (_, next) = done(&v.notes);
    assert_eq!(next["pagination"]["offset"], 1);
    assert_eq!(next["generation"], generation);

    // `Reload` goes back to the largest page: the notes are small now, so it fits.
    for i in 0..10 {
        fx.update(
            "one",
            &format!("n{i}"),
            "1",
            json!({"title": "t", "body": "needle", "status": "active", "author": "t",
                   "evidence": []}),
        );
    }
    let v = app.asked_notes(Cmd::Reload).await;
    assert_eq!(done(&v.notes).1["pagination"]["limit"], 50);
    assert_eq!(done(&v.notes).1["pagination"]["offset"], 0);

    // One note that does not fit on its own is where the ladder ends.
    let huge = format!("huge {}", "x".repeat(64 * 1024 - 5));
    fx.note("one", "huge", "t", &huge, json!([]));
    fx.note("one", "small", "t", "tiny", json!([]));
    let too_large =
        |v: &View| matches!(&v.notes, Panel::Failed { error, .. } if error == "payload_too_large");
    let v = app.noted(query("huge", NoteBy::Text)).await;
    assert!(too_large(&v), "{:?}", v.notes);
    let v = app.asked_notes(Cmd::Again(Target::Notes)).await;
    assert!(too_large(&v), "{:?}", v.notes);

    // A new search starts at the largest page again.
    let v = app.noted(query("tiny", NoteBy::Text)).await;
    assert_eq!(done(&v.notes).1["pagination"]["limit"], 50);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn next_page_keeps_the_generation_and_a_changed_store_conflicts() {
    let fx = Fixture::new("notes-pages");
    for i in 0..51 {
        fx.note("one", &format!("n{i}"), "page", "b", json!([]));
    }
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;

    let v = app.noted(query("page", NoteBy::Text)).await;
    let (first, page) = done(&v.notes);
    assert_eq!(hits(&v).len(), 50);
    assert_eq!(page["pagination"]["next_offset"], 50);
    let generation = page["generation"].clone();

    let v = app.asked_notes(Cmd::MoreNotes { list: first }).await;
    let (second, page) = done(&v.notes);
    assert_eq!(hits(&v).len(), 1, "the next page replaces the list");
    assert_eq!(page["generation"], generation);
    // No further page, a list that is gone, and nothing to retry: all ignored.
    app.send(Cmd::MoreNotes { list: second });
    app.send(Cmd::MoreNotes { list: first });
    app.send(Cmd::Again(Target::Notes));
    app.send(Cmd::Again(Target::Status));
    app.quiet().await;

    let ran = |p: &Panel| matches!(p, Panel::Done { .. });
    app.send(Cmd::Reload);
    app.until("reload queued", |v| v.notes == Panel::Queued)
        .await;
    let v = app
        .until("reloaded", |v| {
            ran(&v.status) && ran(&v.map) && ran(&v.notes)
        })
        .await;
    assert_eq!(hits(&v).len(), 50);
    let (list, _) = done(&v.notes);

    fx.note("one", "late", "page", "b", json!([]));
    let v = app.asked_notes(Cmd::MoreNotes { list }).await;
    assert!(
        matches!(&v.notes, Panel::Failed { error, .. } if error == "conflict"),
        "{:?}",
        v.notes
    );
    let others = (v.status.clone(), v.map.clone());
    let v = app.asked_notes(Cmd::Again(Target::Notes)).await;
    assert_eq!(hits(&v).len(), 50, "a conflict goes back to the first page");
    assert_eq!(done(&v.notes).1["pagination"]["total"], 52);
    assert_eq!((v.status.clone(), v.map.clone()), others);

    // After any other failure the same page is asked for again.
    let (list, _) = done(&v.notes);
    app.send(Cmd::Timeout(Duration::ZERO));
    let v = app.asked_notes(Cmd::MoreNotes { list }).await;
    assert_eq!(v.notes, Panel::TimedOut);
    app.send(Cmd::Timeout(Duration::from_secs(30)));
    let v = app.asked_notes(Cmd::Again(Target::Notes)).await;
    assert_eq!(done(&v.notes).1["pagination"]["offset"], 50);
    assert_eq!(hits(&v).len(), 2);

    // The same after a cancel: the next page waits behind a held change and is given up.
    let v = app.noted(query("page", NoteBy::Text)).await;
    let (list, _) = done(&v.notes);
    fx.hold(20_000);
    app.send(changes(Scope::All, None));
    app.until("held", |v| v.changes == Panel::Loading).await;
    app.send(Cmd::MoreNotes { list });
    app.send(Cmd::Cancel(Target::Notes));
    app.until("cancelled", |v| v.notes == Panel::Cancelled)
        .await;
    fx.hold(0);
    app.send(Cmd::Cancel(Target::Checks));
    app.send(Cmd::Cancel(Target::Changes));
    let v = app.asked_notes(Cmd::Again(Target::Notes)).await;
    assert_eq!(done(&v.notes).1["pagination"]["offset"], 50);
    app.assert_no_foreign_payload();
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn notes_are_dropped_with_the_repository_or_folder() {
    let fx = Fixture::new("notes-drop");
    fx.notes("one");
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;
    app.noted(query("title", NoteBy::Text)).await;

    app.send(Cmd::Select("two".into()));
    assert_no_notes(&app.loaded("two").await);

    // A note search still waiting behind a held request goes with its repository.
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;
    fx.hold(20_000);
    app.send(Cmd::Reload);
    app.until("held", |v| v.status == Panel::Loading).await;
    app.send(Cmd::SearchNotes(query("title", NoteBy::Text)));
    app.until("waiting", |v| v.notes == Panel::Queued).await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    fx.hold(0);
    app.send(Cmd::Select("two".into()));
    let switched = app.seen.len();
    app.loaded("two").await;
    assert!(
        tokio::time::timeout(Duration::from_secs(3), app.views.recv())
            .await
            .is_err()
    );
    for view in &app.seen[switched..] {
        assert_no_notes(view);
    }

    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;
    app.noted(query("title", NoteBy::Text)).await;
    app.send(Cmd::Folder(Ok(Some(fx.path("other")))));
    let v = app
        .until("new folder", |v| {
            v.folder == FolderState::Ready && v.folder_path.ends_with("other")
        })
        .await;
    assert_no_notes(&v);
    app.assert_no_foreign_payload();
    app.stop().await;
}

fn pending(panel: &Panel) -> bool {
    matches!(panel, Panel::Queued | Panel::Loading)
}

fn open_note(from: NoteRef, list: u64, index: usize) -> Cmd {
    Cmd::OpenNote { from, list, index }
}

fn failed_as(panel: &Panel, kind: &str) -> bool {
    matches!(panel, Panel::Failed { error, .. } if error == kind)
}

/// The record of the note shown.
fn record(v: &View) -> &Value {
    &done(&v.note).1["result"]
}

/// `(id, revision)` of the note shown.
fn shown(v: &View) -> (&str, u64) {
    let note = record(v);
    (
        note["id"].as_str().unwrap(),
        note["revision"].as_u64().unwrap(),
    )
}

impl App {
    /// The note and, if it was answered, both relation lists have their answers.
    async fn note_settled(&mut self) -> View {
        self.until("note queued", |v| v.note == Panel::Queued).await;
        self.until("note", |v| {
            ![&v.note, &v.outbound, &v.inbound].into_iter().any(pending)
        })
        .await
    }

    async fn note_opened(&mut self, from: NoteRef, list: u64, index: usize) -> View {
        self.send(open_note(from, list, index));
        self.note_settled().await
    }

    /// Open the definition `one`, whose packet lists the note bound to it.
    async fn linked_list(&mut self) -> u64 {
        let v = self.searched("one", Mode::Name).await;
        let v = self.opened(Pick::Results, done(&v.search).0, 0).await;
        done(&v.detail).0
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn history_restores_area_and_linked_note_binding() {
    let fx = Fixture::new("history-binding");
    fx.notes("one");
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    let v = app.loaded("one").await;
    let map_list = done(&v.map).0;
    app.send(Cmd::SelectArea {
        list: map_list,
        index: 0,
    });
    let v = app.until("area", |v| v.selected_area.is_some()).await;
    let area = v.selected_area.clone();
    app.send(Cmd::SelectArea {
        list: map_list,
        index: 0,
    });
    app.quiet().await;
    let linked = app.linked_list().await;
    let v = app.note_opened(NoteRef::Linked, linked, 0).await;
    let binding = v.note_binding;
    assert!(binding.is_some());
    app.send(Cmd::Navigate(Screen::Overview));
    let v = app
        .until("overview", |v| v.screen == Screen::Overview)
        .await;
    let before = v.history_move;
    app.send(Cmd::Back);
    let v = app
        .until("restored note", |v| {
            v.history_move > before
                && v.screen == Screen::Knowledge
                && matches!(v.note, Panel::Done { .. })
                && matches!(v.detail, Panel::Done { .. })
        })
        .await;
    assert_eq!(v.note_binding, binding);
    assert_eq!(shown(&v), ("d1", 1));
    let detail = done(&v.detail);
    let rows = detail.1["anchors"][0]["context"]["data"]["knowledge"]["bindings"]["bindings"]
        .as_array()
        .unwrap();
    assert!(rows.iter().any(|row| row["binding_id"].as_u64() == binding
        && row["record_id"] == "d1"
        && row["record_revision"] == 1));
    let old_note_list = done(&v.note).0;
    let old_detail_list = detail.0;
    let before = v.history_move;
    app.send(Cmd::Forward);
    let v = app
        .until("restored area", |v| {
            v.history_move > before
                && v.screen == Screen::Overview
                && matches!(v.map, Panel::Done { .. })
        })
        .await;
    assert_eq!(v.selected_area, area);
    assert_ne!(done(&v.map).0, map_list);
    app.send(Cmd::LinkedDefinition {
        note_list: old_note_list,
        detail_list: old_detail_list,
    });
    app.quiet().await;
    let before = v.history_move;
    app.send(Cmd::Back);
    let v = app
        .until("note again", |v| {
            v.screen == Screen::Knowledge
                && v.history_move > before
                && matches!(v.note, Panel::Done { .. })
                && matches!(v.detail, Panel::Done { .. })
        })
        .await;
    app.send(Cmd::LinkedDefinition {
        note_list: done(&v.note).0,
        detail_list: done(&v.detail).0,
    });
    app.until("linked definition", |v| {
        v.screen == Screen::Code && v.history_inspector
    })
    .await;
    app.assert_no_foreign_payload();
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_note_opens_at_the_listed_revision_with_relations() {
    let fx = Fixture::new("note-open");
    fx.notes("one");
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;
    let linked = app.linked_list().await;

    // The bound revision, not the head.
    let v = app.note_opened(NoteRef::Linked, linked, 0).await;
    assert_eq!(index_of(&v.note), &IndexState::NotApplicable);
    assert_eq!(record(&v)["title"], "first title");
    assert_eq!(shown(&v), ("d1", 1));
    assert!(v.note_binding.is_some());
    assert_eq!(done(&v.outbound).1["result"]["direction"], "outbound");
    assert_eq!(done(&v.inbound).1["result"]["direction"], "inbound");

    let v = app.note_opened(NoteRef::Current, done(&v.note).0, 0).await;
    assert_eq!(shown(&v), ("d1", 2));
    assert_eq!(v.note_binding, None);

    let v = app.note_opened(NoteRef::Linked, linked, 0).await;
    assert_eq!(done(&v.inbound).1["result"]["relations"][0]["src_id"], "d2");

    // A list that is not the source's, an index outside it, and a note that is not
    // superseded: nothing happens.
    let (note, inbound) = (done(&v.note).0, done(&v.inbound).0);
    for cmd in [
        open_note(NoteRef::Linked, linked + 1000, 0),
        open_note(NoteRef::Linked, linked, 5),
        open_note(NoteRef::Inbound, note, 0),
        open_note(NoteRef::Inbound, inbound, 1),
        open_note(NoteRef::Outbound, done(&v.outbound).0, 0),
        open_note(NoteRef::Current, inbound, 0),
        open_note(NoteRef::Current, note, 1),
        open_note(NoteRef::Superseded, note, 0),
        open_note(NoteRef::Hits, note, 0),
    ] {
        app.send(cmd);
    }
    app.quiet().await;

    let v = app.note_opened(NoteRef::Inbound, inbound, 0).await;
    assert_eq!(shown(&v), ("d2", 1));
    assert_eq!(v.note_binding, None);
    let v = app
        .note_opened(NoteRef::Outbound, done(&v.outbound).0, 0)
        .await;
    assert_eq!(shown(&v), ("d1", 1));
    let v = app
        .note_opened(NoteRef::Inbound, done(&v.inbound).0, 0)
        .await;
    let v = app.note_opened(NoteRef::Current, done(&v.note).0, 0).await;
    assert_eq!(shown(&v), ("d2", 2));
    assert_eq!(record(&v)["status"], "superseded");
    let v = app
        .note_opened(NoteRef::Superseded, done(&v.note).0, 0)
        .await;
    assert_eq!(shown(&v), ("d1", 2));

    // `Reload` asks for the open note again, at its revision and with its binding.
    let v = app.note_opened(NoteRef::Linked, linked, 0).await;
    let (binding, before) = (v.note_binding, done(&v.note).0);
    app.send(Cmd::Reload);
    let v = app.note_settled().await;
    assert_eq!(shown(&v), ("d1", 1));
    assert_eq!(v.note_binding, binding);
    assert_ne!(done(&v.note).0, before);
    assert!(matches!(v.inbound, Panel::Done { .. }));

    // A new note search closes the note, also for a later `Reload`.
    let v = app.noted(query("title", NoteBy::Text)).await;
    assert_eq!((&v.note, v.note_binding), (&Panel::Idle, None));
    let v = app.asked_notes(Cmd::Reload).await;
    assert_eq!(
        (&v.note, &v.outbound, &v.inbound),
        (&Panel::Idle, &Panel::Idle, &Panel::Idle)
    );

    let list = done(&v.notes).0;
    app.send(open_note(NoteRef::Hits, list, 1));
    app.send(open_note(NoteRef::Hits, list + 1000, 0));
    let v = app.note_opened(NoteRef::Hits, list, 0).await;
    assert_eq!(shown(&v), ("d1", 2));
    assert_eq!(v.note_binding, None);

    app.send(Cmd::Select("two".into()));
    assert_no_notes(&app.loaded("two").await);
    app.send(Cmd::Reload);
    app.loaded("two").await;
    app.assert_no_foreign_payload();
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_removed_store_is_store_missing() {
    let fx = Fixture::new("note-gone");
    fx.notes("one");
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;
    let linked = app.linked_list().await;
    app.note_opened(NoteRef::Linked, linked, 0).await;

    let folder = fx.path("home/knowledge");
    let gone = if std::fs::remove_dir_all(&folder).is_ok() {
        folder
    } else {
        std::fs::rename(folder.join("one.db"), folder.join("one.moved")).unwrap();
        folder.join("one.db")
    };
    app.send(Cmd::Reload);
    app.until("note queued", |v| v.note == Panel::Queued).await;
    let v = app
        .until("all settled", |v| {
            ![
                &v.status,
                &v.map,
                &v.search,
                &v.detail,
                &v.note,
                &v.outbound,
                &v.inbound,
            ]
            .into_iter()
            .any(pending)
        })
        .await;
    assert!(failed_as(&v.note, "store_missing"), "{:?}", v.note);
    assert_eq!((&v.outbound, &v.inbound), (&Panel::Idle, &Panel::Idle));
    app.quiet().await;
    assert!(!gone.exists(), "reading must not create the store");
    app.assert_no_foreign_payload();
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn retry_repeats_only_the_failed_panel() {
    let fx = Fixture::new("note-retry");
    for i in 0..51 {
        fx.note("one", &format!("n{i}"), "page", "b", json!([]));
    }
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;
    app.linked_list().await;
    let v = app.noted(query("page", NoteBy::Text)).await;
    let list = done(&v.notes).0;
    let v = app.asked_notes(Cmd::MoreNotes { list }).await;
    let hits_list = done(&v.notes).0;

    // A held change waits between the note and its relations; outbound is given up there.
    fx.hold(20_000);
    app.send(open_note(NoteRef::Hits, hits_list, 0));
    app.send(changes(Scope::All, None));
    app.until("relations waiting", |v| {
        v.changes == Panel::Loading && v.outbound == Panel::Queued
    })
    .await;
    app.send(Cmd::Cancel(Target::Outbound));
    app.until("cancelled", |v| v.outbound == Panel::Cancelled)
        .await;
    fx.hold(0);
    app.send(Cmd::Cancel(Target::Checks));
    app.send(Cmd::Cancel(Target::Changes));
    let v = app
        .until("inbound", |v| matches!(v.inbound, Panel::Done { .. }))
        .await;
    let kept = |v: &View| {
        (
            done(&v.notes).0,
            done(&v.note).0,
            done(&v.detail).0,
            done(&v.inbound).0,
        )
    };
    let before = kept(&v);

    app.send(Cmd::Timeout(Duration::ZERO));
    app.send(Cmd::Again(Target::Outbound));
    let v = app
        .until("timed out", |v| v.outbound == Panel::TimedOut)
        .await;
    assert_eq!(kept(&v), before);
    app.send(Cmd::Timeout(Duration::from_secs(30)));
    app.send(Cmd::Again(Target::Outbound));
    let v = app
        .until("repeated", |v| matches!(v.outbound, Panel::Done { .. }))
        .await;
    assert_eq!(kept(&v), before);

    // Nothing to repeat on a panel with an answer, or on one that is not a note's.
    for target in [
        Target::Note,
        Target::Outbound,
        Target::Inbound,
        Target::Detail,
    ] {
        app.send(Cmd::Again(target));
    }
    app.quiet().await;

    // The note itself: its relations are asked for once it is back.
    app.send(Cmd::Timeout(Duration::ZERO));
    let v = app.note_opened(NoteRef::Hits, hits_list, 0).await;
    assert_eq!(v.note, Panel::TimedOut);
    assert_eq!((&v.outbound, &v.inbound), (&Panel::Idle, &Panel::Idle));
    app.send(Cmd::Again(Target::Outbound));
    app.quiet().await;
    app.send(Cmd::Timeout(Duration::from_secs(30)));
    app.send(Cmd::Again(Target::Note));
    let v = app.note_settled().await;
    assert!(matches!(v.outbound, Panel::Done { .. }));
    assert!(matches!(v.inbound, Panel::Done { .. }));
    assert_eq!(done(&v.notes).0, hits_list);

    // A later page of the list that timed out is asked for at the same offset.
    let v = app.asked_notes(Cmd::Reload).await;
    let list = done(&v.notes).0;
    app.until("note reloaded", |v| matches!(v.inbound, Panel::Done { .. }))
        .await;
    app.send(Cmd::Timeout(Duration::ZERO));
    let v = app.asked_notes(Cmd::MoreNotes { list }).await;
    assert_eq!(v.notes, Panel::TimedOut);
    app.send(Cmd::Timeout(Duration::from_secs(30)));
    let v = app.asked_notes(Cmd::Again(Target::Notes)).await;
    assert_eq!(done(&v.notes).1["pagination"]["offset"], 50);
    app.assert_no_foreign_payload();
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn relations_too_large_are_asked_again_smaller() {
    let fx = Fixture::new("note-large");
    for id in ["hub", "fan", "other"] {
        fx.note("one", id, id, "b", json!([]));
    }
    let link = |relation: String, src: &str, dst: &str, length: usize| {
        fx.knowledge(
            &["link", "--repo", "one"],
            json!({"relation_id": relation, "src_id": src, "src_revision": 1, "dst_id": dst,
                   "dst_revision": 1, "kind": "supports", "author": "t",
                   "rationale": "x".repeat(length)}),
        );
    };
    for i in 0..10 {
        let id = format!("s{i}");
        fx.note("one", &id, "small", "b", json!([]));
        link(format!("in{i}"), &id, "hub", 12_000);
        link(format!("out{i}"), "fan", &id, 12_000);
    }
    fx.note("one", "huge", "huge", "b", json!([]));
    link("huge".into(), "huge", "other", 64 * 1024);
    fx.max_line.set(64 * 1024);
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;
    let limits = |v: &View| {
        [&v.outbound, &v.inbound].map(|p| done(p).1["pagination"]["limit"].as_u64().unwrap())
    };

    for (word, expected) in [("hub", [50, 1]), ("fan", [1, 50])] {
        let v = app.noted(query(word, NoteBy::Text)).await;
        let v = app.note_opened(NoteRef::Hits, done(&v.notes).0, 0).await;
        assert_eq!(limits(&v), expected, "{word}");
        // The note opened from it starts at the largest page again.
        let (from, list) = match word {
            "hub" => (NoteRef::Inbound, done(&v.inbound).0),
            _ => (NoteRef::Outbound, done(&v.outbound).0),
        };
        let v = app.note_opened(from, list, 0).await;
        assert_eq!(limits(&v), [50, 50], "after {word}");
    }
    assert!(
        app.seen.iter().all(|v| [&v.outbound, &v.inbound]
            .into_iter()
            .all(|p| !matches!(p, Panel::Failed { .. }))),
        "a smaller page is asked for, not a failure shown"
    );

    // One relation that does not fit on its own is where the ladder ends.
    let v = app.noted(query("huge", NoteBy::Text)).await;
    let v = app.note_opened(NoteRef::Hits, done(&v.notes).0, 0).await;
    assert!(
        failed_as(&v.outbound, "payload_too_large"),
        "{:?}",
        v.outbound
    );
    assert!(matches!(v.inbound, Panel::Done { .. }));
    app.send(Cmd::Again(Target::Outbound));
    app.until("again", |v| v.outbound == Panel::Queued).await;
    let v = app.until("answered", |v| !pending(&v.outbound)).await;
    assert!(
        failed_as(&v.outbound, "payload_too_large"),
        "{:?}",
        v.outbound
    );
    app.assert_no_foreign_payload();
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn vault_read_tools_reach_the_core_and_write_tools_are_refused() {
    let root = std::env::temp_dir().join(format!("riltra-flow-vault-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let launch = Launch {
        bin: core(),
        temp_root: root.join("temp"),
        max_line: riltra_desktop::sidecar::MAX_LINE,
        env: Vec::new(),
    };
    // An empty data folder: no vault is configured, so nothing of the user's is read.
    let (_keep, abort) = tokio::sync::oneshot::channel();
    let started = Sidecar::spawn(
        &launch,
        Some(&root.join("home")),
        Duration::from_secs(30),
        abort,
    )
    .await;
    let Ok(sidecar) = started else {
        panic!("the core did not start");
    };
    assert_eq!(sidecar.version, riltra_desktop::CORE_VERSION);

    for (tool, args) in [
        ("riltra_vault_status", json!({})),
        ("riltra_note_list", json!({})),
        ("riltra_note_read", json!({"path": "Scratch/a.md"})),
        ("riltra_note_search", json!({"query": "a"})),
        ("riltra_note_links", json!({"path": "Scratch/a.md"})),
        ("riltra_note_history", json!({"path": "Scratch/a.md"})),
        (
            "riltra_ui_note_create",
            json!({"zone": "Scratch", "name": "a", "content": "a"}),
        ),
        (
            "riltra_ui_note_update",
            json!({"path": "Scratch/a.md", "expected_hash": "0", "content": "a"}),
        ),
        (
            "riltra_ui_note_move",
            json!({"path": "Scratch/a.md", "expected_hash": "0", "to": "Wiki"}),
        ),
    ] {
        let handle = match sidecar.send(tool, args).await {
            Ok(handle) => handle,
            Err(e) => panic!("{e}"),
        };
        // Only the vault tool itself can say that there is no vault.
        match handle.await_response().await {
            Ok(ServerResult::CallToolResult(answer)) => assert_eq!(
                serde_json::to_value(&answer).unwrap()["structuredContent"]["kind"],
                "vault_missing",
                "{tool}"
            ),
            other => panic!("{tool}: {other:?}"),
        }
    }
    // Allowed, and not called here: it would make a vault.
    assert!(riltra_desktop::sidecar::ALLOWLIST.contains(&"riltra_ui_vault_init"));
    assert_eq!(riltra_desktop::sidecar::ALLOWLIST.len(), 24);
    for tool in ["riltra_note_create", "riltra_note_update"] {
        assert_eq!(
            sidecar.send(tool, json!({})).await.err(),
            Some(format!("tool not allowed: {tool}"))
        );
    }
    sidecar.kill().await;
    let _ = std::fs::remove_dir_all(&root);
}

/// A vault set up by hand: the released core ignores the terminal seam, so `vault init`
/// cannot run here. `home` gets the preference, `dir` the marker, the zones and `notes`.
impl Fixture {
    fn vault(&self, home: &str, dir: &str, notes: &[(&str, &str)]) -> PathBuf {
        let id = "0123456789abcdef0123456789abcdef";
        let root = self.path(dir);
        for zone in ["Scratch", "Workspace", "Wiki"] {
            std::fs::create_dir_all(root.join(zone)).unwrap();
        }
        std::fs::write(root.join(".riltra-vault"), format!("{id}\n")).unwrap();
        for (path, text) in notes {
            std::fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
            std::fs::write(root.join(path), text).unwrap();
        }
        let preference = json!({ "id": id, "path": root.to_str().unwrap() });
        std::fs::write(self.path(home).join("vault.json"), preference.to_string()).unwrap();
        root
    }
}

fn answered(p: &Panel) -> bool {
    matches!(p, Panel::Done { .. } | Panel::Failed { .. })
}

impl App {
    /// The vault screen with its status and list answered.
    async fn vault(&mut self) -> View {
        self.until("folder", |v| {
            matches!(v.folder, FolderState::Ready | FolderState::Empty)
        })
        .await;
        self.send(Cmd::Navigate(Screen::Vault));
        self.until("vault", |v| {
            answered(&v.vault_status) && answered(&v.vault_list)
        })
        .await
    }

    /// The next answered list of this query.
    async fn listed(&mut self, what: &str, test: impl Fn(&session::VaultQuery) -> bool) -> View {
        self.until(what, |v| test(&v.vault_query) && answered(&v.vault_list))
            .await
    }
}

fn paths(panel: &Panel) -> Vec<String> {
    done(panel).1["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["path"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn vault_is_reachable_without_a_repository() {
    let fx = Fixture::new("vault-norepo");
    fx.vault("empty", "notes", &[("Wiki/a.md", "# A\n")]);
    let mut app = fx.app(Some("empty"));
    let v = app.vault().await;
    assert_eq!(v.folder, FolderState::Empty);
    assert_eq!((v.screen, v.repo.clone()), (Screen::Vault, None));
    assert_eq!(done(&v.vault_status).1["notes"]["Wiki"], 1);
    assert_eq!(paths(&v.vault_list), ["Wiki/a.md"]);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn vault_missing_message_is_the_cores() {
    let fx = Fixture::new("vault-missing");
    let mut app = fx.app(Some("home"));
    let v = app.vault().await;
    for panel in [&v.vault_status, &v.vault_list] {
        assert_eq!(
            panel,
            &Panel::Failed {
                error: "vault_missing".into(),
                message: "no vault is set up yet; create one in Riltra Desktop or run \
                          'riltra vault init --path <dir>'"
                    .into(),
                command: None,
            }
        );
    }
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn vault_empty_lists_nothing() {
    let fx = Fixture::new("vault-empty");
    fx.vault("home", "notes", &[]);
    let mut app = fx.app(Some("home"));
    let v = app.vault().await;
    assert_eq!(done(&v.vault_list).1["total"], 0);
    assert!(paths(&v.vault_list).is_empty());
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn vault_filters_by_zone_and_project_and_pages() {
    let fx = Fixture::new("vault-pages");
    let many: Vec<String> = (0..60).map(|i| format!("Scratch/n{i:02}.md")).collect();
    let mut notes: Vec<(&str, &str)> = many.iter().map(|p| (p.as_str(), "x\n")).collect();
    notes.push(("Wiki/w.md", "---\nprojects: pilot\n---\n"));
    notes.push(("Workspace/s.md", "---\nprojects: pilot\n---\n"));
    fx.vault("home", "notes", &notes);
    let mut app = fx.app(Some("home"));
    let first = app.vault().await;
    let (status, data) = done(&first.vault_status);
    assert_eq!(data["projects"][0]["name"], "pilot");

    app.send(Cmd::VaultZone(Some("Scratch".into())));
    let v = app.listed("zone", |q| q.zone.is_some()).await;
    assert_eq!(paths(&v.vault_list).len(), 50);
    let list = done(&v.vault_list).0;

    app.send(Cmd::VaultPage {
        list,
        forward: true,
    });
    let v = app.listed("next", |q| q.offset == 50).await;
    assert_eq!(paths(&v.vault_list).len(), 10);

    // A click on the list that is gone does nothing.
    app.send(Cmd::VaultPage {
        list,
        forward: true,
    });
    app.send(Cmd::VaultPage {
        list: done(&v.vault_list).0,
        forward: false,
    });
    let v = app.listed("previous", |q| q.offset == 0).await;
    assert_eq!(paths(&v.vault_list)[0], "Scratch/n00.md");
    assert!(app.seen.iter().all(|v| v.vault_query.offset <= 50));

    // Two filters at once: the last one is what is shown.
    app.send(Cmd::VaultProject(Some((status, 0))));
    app.send(Cmd::VaultZone(Some("Wiki".into())));
    let v = app
        .listed("both", |q| q.zone.as_deref() == Some("Wiki"))
        .await;
    assert_eq!(v.vault_query.project.as_deref(), Some("pilot"));
    assert_eq!(paths(&v.vault_list), ["Wiki/w.md"]);
    app.stop().await;
}

impl App {
    async fn noted_vault(&mut self, path: &str) -> View {
        self.until(path, |v| {
            v.vault_path.as_deref() == Some(path)
                && answered(&v.vault_note)
                && (answered(&v.vault_links) && answered(&v.vault_history)
                    || matches!(v.vault_note, Panel::Failed { .. }))
        })
        .await
    }
}

/// `Wiki/a.md` links to one note, to a name two notes share and to nothing.
fn linked_vault(fx: &Fixture) -> PathBuf {
    fx.vault(
        "home",
        "notes",
        &[
            (
                "Wiki/a.md",
                "# Alpha\n[[Beta]] [[twin]] [[gone]]\n<img src=x onerror=alert(1)>\n",
            ),
            ("Wiki/b.md", "# Beta\n[[Alpha]]\n"),
            ("Scratch/twin.md", "one\n"),
            ("Workspace/twin.md", "two\n"),
        ],
    )
}

fn open_vault(from: VaultRef, list: u64, index: usize, path: usize) -> Cmd {
    Cmd::VaultOpen {
        from,
        list,
        index,
        path,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn vault_search_finds_and_drops_filters() {
    let fx = Fixture::new("vault-search");
    linked_vault(&fx);
    let mut app = fx.app(Some("home"));
    app.vault().await;
    app.send(Cmd::VaultZone(Some("Scratch".into())));
    app.listed("zone", |q| q.zone.is_some()).await;

    for refused in ["   ", "a\u{7}b", &"x".repeat(201)] {
        app.send(Cmd::VaultSearch(refused.into()));
    }
    app.send(Cmd::VaultSearch(" beta ".into()));
    let v = app.listed("search", |q| q.text.is_some()).await;
    assert_eq!(v.vault_query.text.as_deref(), Some("beta"));
    assert_eq!(v.vault_query.zone, None);
    assert_eq!(done(&v.vault_list).1["query"], "beta");
    assert_eq!(paths(&v.vault_list), ["Wiki/b.md", "Wiki/a.md"]);
    assert!(app
        .seen
        .iter()
        .all(|v| v.vault_query.text.as_deref().is_none_or(|t| t == "beta")));
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn vault_note_opens_with_links_and_backlinks() {
    let fx = Fixture::new("vault-open");
    linked_vault(&fx);
    let mut app = fx.app(Some("home"));
    app.vault().await;
    app.send(Cmd::VaultSearch("Alpha".into()));
    let v = app.listed("search", |q| q.text.is_some()).await;
    let list = done(&v.vault_list).0;
    app.send(open_vault(VaultRef::Row, list, 0, 0));
    let v = app.noted_vault("Wiki/a.md").await;

    // The text is the file's, markup and all.
    assert_eq!(
        done(&v.vault_note).1["content"],
        "# Alpha\n[[Beta]] [[twin]] [[gone]]\n<img src=x onerror=alert(1)>\n"
    );
    let (links, data) = done(&v.vault_links);
    let status: Vec<(&str, usize)> = data["links"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| {
            (
                l["status"].as_str().unwrap(),
                l["paths"].as_array().unwrap().len(),
            )
        })
        .collect();
    assert_eq!(status, [("resolved", 1), ("ambiguous", 2), ("broken", 0)]);
    assert_eq!(data["backlinks"], json!(["Wiki/b.md"]));

    // A broken link and a row that is not there open nothing.
    app.send(open_vault(VaultRef::Link, links, 2, 0));
    app.send(open_vault(VaultRef::Link, links, 9, 0));
    app.send(open_vault(VaultRef::Link, links, 1, 1));
    let v = app.noted_vault("Workspace/twin.md").await;
    assert_eq!(done(&v.vault_note).1["content"], "two\n");
    // The links on screen are never those of another note.
    for v in &app.seen {
        if let Panel::Done {
            data: Some(data), ..
        } = &v.vault_links
        {
            assert_eq!(data["path"].as_str(), v.vault_path.as_deref());
        }
    }

    // The old link list names nothing any more.
    app.send(open_vault(VaultRef::Link, links, 0, 0));
    let (now, _) = done(&v.vault_links);
    app.send(open_vault(VaultRef::Backlink, now, 0, 0));
    app.send(open_vault(VaultRef::Row, list, 1, 0));
    let v = app.noted_vault("Wiki/b.md").await;
    assert!(app
        .seen
        .iter()
        .all(|v| v.vault_path.as_deref() != Some("Scratch/twin.md")));
    drop(v);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn vault_note_gone_is_not_found() {
    let fx = Fixture::new("vault-gone");
    let root = linked_vault(&fx);
    let mut app = fx.app(Some("home"));
    let v = app.vault().await;
    let index = paths(&v.vault_list)
        .iter()
        .position(|p| p == "Wiki/b.md")
        .unwrap();
    std::fs::remove_file(root.join("Wiki/b.md")).unwrap();
    app.send(open_vault(VaultRef::Row, done(&v.vault_list).0, index, 0));
    let v = app.noted_vault("Wiki/b.md").await;
    assert!(
        matches!(&v.vault_note, Panel::Failed { error, .. } if error == "not_found"),
        "{:?}",
        v.vault_note
    );
    assert_eq!(v.vault_links, Panel::Idle);
    assert!(matches!(v.vault_list, Panel::Done { .. }));
    app.stop().await;
}

/// Enough notes that a scan is still running when the next command arrives.
fn large_vault(fx: &Fixture, home: &str, dir: &str, prefix: &str) {
    let root = fx.vault(home, dir, &[]);
    for i in 0..3000 {
        std::fs::write(root.join(format!("Scratch/{prefix}{i:04}.md")), "x\n").unwrap();
    }
}

fn loading(v: &View) -> bool {
    v.vault_list == Panel::Loading
}

#[tokio::test(flavor = "multi_thread")]
async fn vault_cancel_and_timeout_can_be_asked_again() {
    let fx = Fixture::new("vault-cancel");
    large_vault(&fx, "home", "notes", "n");
    let mut app = fx.app(Some("home"));
    app.vault().await;

    app.send(Cmd::VaultZone(Some("Scratch".into())));
    app.until("running", loading).await;
    app.send(Cmd::Cancel(Target::VaultList));
    app.until("cancelled", |v| v.vault_list == Panel::Cancelled)
        .await;
    app.send(Cmd::Again(Target::VaultList));
    app.until("again", |v| matches!(v.vault_list, Panel::Done { .. }))
        .await;

    app.send(Cmd::Timeout(Duration::from_millis(1)));
    app.send(Cmd::VaultZone(None));
    app.until("timed out", |v| v.vault_list == Panel::TimedOut)
        .await;
    app.send(Cmd::Timeout(Duration::from_secs(30)));
    app.send(Cmd::Again(Target::VaultList));
    app.until("after timeout", |v| {
        matches!(v.vault_list, Panel::Done { .. })
    })
    .await;
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn vault_answer_too_large() {
    let fx = Fixture::new("vault-large");
    let projects: Vec<String> = (0..10).map(|i| format!("{i}{}", "p".repeat(80))).collect();
    let tagged = format!("---\nprojects: {}\n---\n", projects.join(", "));
    let many: Vec<String> = (0..60).map(|i| format!("Scratch/n{i:02}.md")).collect();
    let big = "y".repeat(40 * 1024);
    let mut notes: Vec<(&str, &str)> = many.iter().map(|p| (p.as_str(), tagged.as_str())).collect();
    notes.push(("Wiki/big.md", &big));
    fx.vault("home", "notes", &notes);
    fx.max_line.set(32 * 1024);
    let mut app = fx.app(Some("home"));
    let v = app.vault().await;
    // A smaller page of the same list fits.
    assert_eq!(done(&v.vault_list).1["limit"], 8);

    app.send(Cmd::VaultZone(Some("Wiki".into())));
    let v = app.listed("wiki", |q| q.zone.is_some()).await;
    app.send(open_vault(VaultRef::Row, done(&v.vault_list).0, 0, 0));
    let v = app.noted_vault("Wiki/big.md").await;
    assert!(
        matches!(&v.vault_note, Panel::Failed { error, .. } if error == "payload_too_large"),
        "{:?}",
        v.vault_note
    );
    app.send(Cmd::VaultZone(None));
    app.listed("still works", |q| q.zone.is_none()).await;
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn repository_change_keeps_a_running_vault_request() {
    let fx = Fixture::new("vault-repo");
    large_vault(&fx, "home", "notes", "n");
    let mut app = fx.app(Some("home"));
    app.vault().await;
    app.send(Cmd::VaultZone(Some("Scratch".into())));
    app.until("running", loading).await;
    let changed = app.seen.len();
    app.send(Cmd::Select("one".into()));
    let v = app
        .until("both", |v| {
            matches!(v.vault_list, Panel::Done { .. }) && matches!(v.map, Panel::Done { .. })
        })
        .await;
    assert_eq!(v.repo.as_deref(), Some("one"));
    assert_eq!(v.vault_query.zone.as_deref(), Some("Scratch"));
    // Never asked anew: the request went on.
    assert!(app.seen[changed..]
        .iter()
        .all(|v| !matches!(v.vault_list, Panel::Idle | Panel::Queued)));
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn folder_change_drops_the_running_vault_request() {
    let fx = Fixture::new("vault-folder");
    large_vault(&fx, "home", "notes", "old");
    fx.vault("other", "others", &[("Wiki/new.md", "n\n")]);
    let mut app = fx.app(Some("home"));
    let v = app.vault().await;
    app.send(open_vault(VaultRef::Row, done(&v.vault_list).0, 0, 0));
    app.noted_vault("Scratch/old0000.md").await;
    app.send(Cmd::VaultZone(Some("Scratch".into())));
    app.until("running", loading).await;
    let switched = app.seen.len();
    app.send(Cmd::Folder(Ok(Some(fx.path("other")))));
    let v = app
        .until("new vault", |v| {
            v.folder_path.ends_with("other") && matches!(v.vault_list, Panel::Done { .. })
        })
        .await;
    assert_eq!(paths(&v.vault_list), ["Wiki/new.md"]);
    assert_eq!((v.vault_path, v.vault_note), (None, Panel::Idle));
    assert_eq!(v.vault_query, session::VaultQuery::default());
    for v in app.seen[switched..]
        .iter()
        .filter(|v| v.folder_path.ends_with("other"))
    {
        if let Panel::Done { .. } = v.vault_list {
            assert_eq!(paths(&v.vault_list), ["Wiki/new.md"]);
        }
    }
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn reload_on_the_vault_screen_asks_the_vault_again() {
    let fx = Fixture::new("vault-reload");
    let root = fx.vault("home", "notes", &[("Wiki/a.md", "a\n")]);
    let mut app = fx.app(Some("home"));
    let v = app.vault().await;
    app.send(open_vault(VaultRef::Row, done(&v.vault_list).0, 0, 0));
    app.noted_vault("Wiki/a.md").await;
    std::fs::write(root.join("Wiki/a.md"), "changed\n").unwrap();
    std::fs::write(root.join("Wiki/b.md"), "b\n").unwrap();
    app.send(Cmd::Reload);
    let v = app
        .until("reloaded", |v| {
            matches!(&v.vault_list, Panel::Done { data: Some(d), .. } if d["total"] == 2)
                && matches!(&v.vault_note, Panel::Done { data: Some(d), .. } if d["content"] == "changed\n")
                && matches!(&v.vault_status, Panel::Done { data: Some(d), .. } if d["notes"]["Wiki"] == 2)
        })
        .await;
    assert_eq!(v.repo, None);
    app.stop().await;
}

/// The tabs as (screen, label), and which one is active.
fn tabs(v: &View) -> (Vec<(Screen, Option<&str>)>, usize) {
    let all = v
        .tabs
        .iter()
        .map(|t| (t.screen, t.label.as_deref()))
        .collect();
    (all, v.active)
}

#[tokio::test(flavor = "multi_thread")]
async fn tabs_keep_their_place_and_reload_when_they_come_back() {
    let fx = Fixture::new("tabs");
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    let v = app.loaded("one").await;
    assert_eq!(tabs(&v), (vec![(Screen::Overview, None)], 0));
    let v = app.searched("one", Mode::Name).await;
    let text = v.query.as_ref().unwrap().text.clone();
    let code = (Screen::Code, Some(text.as_str()));
    assert_eq!(tabs(&v), (vec![code], 0));

    app.send(Cmd::TabNew(Screen::Changes));
    let v = app
        .until("second tab", |v| {
            v.active == 1 && matches!(v.changes, Panel::Done { .. })
        })
        .await;
    assert_eq!(tabs(&v), (vec![code, (Screen::Changes, None)], 1));
    // Nothing of the first tab is left behind in the new one.
    assert_eq!(v.search, Panel::Idle);
    assert!(v.query.is_none() && !v.can_go_back);

    app.send(Cmd::TabSelect(0));
    let v = app
        .until("first tab again", |v| {
            v.active == 0 && matches!(v.search, Panel::Done { .. })
        })
        .await;
    assert_eq!(v.screen, Screen::Code);
    assert_eq!(v.query.as_ref().unwrap().text, text);
    assert_eq!(v.changes, Panel::Idle);

    app.send(Cmd::TabMove { from: 0, to: 1 });
    let v = app.until("moved", |v| v.active == 1).await;
    assert_eq!(tabs(&v), (vec![(Screen::Changes, None), code], 1));

    app.send(Cmd::TabClose(1));
    let v = app
        .until("closed the active tab", |v| {
            v.tabs.len() == 1 && both_done(v) && matches!(v.status, Panel::Done { .. })
        })
        .await;
    assert_eq!(tabs(&v), (vec![(Screen::Changes, None)], 0));
    // The last tab stays, and an index that names none is ignored.
    app.send(Cmd::TabClose(0));
    app.send(Cmd::TabSelect(5));
    app.send(Cmd::TabMove { from: 0, to: 3 });
    app.quiet().await;
    assert_eq!(
        tabs(app.seen.last().unwrap()),
        (vec![(Screen::Changes, None)], 0)
    );
    app.assert_no_foreign_payload();
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn another_repository_keeps_the_tabs_and_forgets_what_they_held() {
    let fx = Fixture::new("tabs-repo");
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;
    app.searched("one", Mode::Name).await;
    app.send(Cmd::TabNew(Screen::Changes));
    app.until("second tab", |v| {
        v.active == 1 && matches!(v.changes, Panel::Done { .. })
    })
    .await;
    app.send(Cmd::Select("two".into()));
    app.loaded("two").await;
    app.send(Cmd::TabSelect(0));
    let v = app
        .until("the code tab", |v| {
            v.active == 0 && matches!(v.status, Panel::Done { .. })
        })
        .await;
    assert_eq!(v.screen, Screen::Code);
    assert!(v.query.is_none() && v.search == Panel::Idle);
    assert!(v.tabs[0].label.is_none());
    app.assert_no_foreign_payload();
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tab_brings_back_its_vault_note() {
    let fx = Fixture::new("tabs-vault");
    fx.vault(
        "empty",
        "notes",
        &[("Wiki/a.md", "# A\n"), ("Wiki/b.md", "# B\n")],
    );
    let mut app = fx.app(Some("empty"));
    let v = app.vault().await;
    app.send(Cmd::VaultOpen {
        from: VaultRef::Row,
        list: done(&v.vault_list).0,
        index: 0,
        path: 0,
    });
    let read = |v: &View| matches!(v.vault_note, Panel::Done { .. });
    app.until("first note", read).await;
    app.send(Cmd::TabNew(Screen::Vault));
    let v = app.until("empty tab", |v| v.active == 1).await;
    assert!(v.vault_path.is_none() && v.vault_note == Panel::Idle);
    app.send(Cmd::TabSelect(0));
    let v = app
        .until("first note again", |v| v.active == 0 && read(v))
        .await;
    assert_eq!(v.vault_path.as_deref(), Some("Wiki/a.md"));
    assert_eq!(v.tabs[0].label.as_deref(), Some("a"));
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_zone_tree_holds_every_path_up_to_the_cap_and_opens_a_note() {
    let fx = Fixture::new("tree");
    let paths: Vec<String> = (0..2100)
        .map(|i| format!("Wiki/deep/sub/n{i:05}.md"))
        .collect();
    let notes: Vec<(&str, &str)> = paths.iter().map(|p| (p.as_str(), "# N\n")).collect();
    fx.vault("empty", "notes", &notes);
    let mut app = fx.app(Some("empty"));
    app.until("ready", |v| v.folder == FolderState::Empty).await;
    app.send(Cmd::VaultShow);
    let v = app
        .until("status", |v| matches!(v.vault_status, Panel::Done { .. }))
        .await;
    assert_eq!(v.screen, Screen::Overview);
    app.send(Cmd::VaultTree("Wiki".into()));
    let v = app
        .until("tree", |v| matches!(v.vault_tree[2], Panel::Done { .. }))
        .await;
    let (list, data) = done(&v.vault_tree[2]);
    let rows = data["notes"].as_array().unwrap();
    assert_eq!(rows.len(), 2000);
    assert_eq!(rows[0]["path"], "Wiki/deep/sub/n00000.md");
    assert_eq!(rows[1999]["path"], "Wiki/deep/sub/n01999.md");
    assert_eq!(data["total"], 2100);
    assert_eq!(data["truncated"], true);
    app.send(Cmd::VaultOpen {
        from: VaultRef::Wiki,
        list,
        index: 1999,
        path: 0,
    });
    let v = app
        .until("note", |v| matches!(v.vault_note, Panel::Done { .. }))
        .await;
    assert_eq!(v.screen, Screen::Vault);
    assert_eq!(v.vault_path.as_deref(), Some("Wiki/deep/sub/n01999.md"));
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_search_from_the_palette_opens_its_own_tab() {
    let fx = Fixture::new("palette");
    fx.vault("home", "notes", &[("Wiki/target.md", "# Target\nbody\n")]);
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;
    app.send(Cmd::TabSearch {
        text: "   ".into(),
        mode: None,
        new_tab: true,
    });
    app.quiet().await;
    app.send(Cmd::TabSearch {
        text: "trim".into(),
        mode: Some(Mode::Name),
        new_tab: true,
    });
    let v = app
        .until("code tab", |v| {
            v.active == 1 && matches!(v.search, Panel::Done { .. })
        })
        .await;
    assert_eq!((v.screen, v.tabs.len()), (Screen::Code, 2));
    assert_eq!(v.query.as_ref().unwrap().text, "trim");
    app.send(Cmd::TabSearch {
        text: "Target".into(),
        mode: None,
        new_tab: true,
    });
    let v = app
        .until("note tab", |v| {
            v.active == 2 && matches!(v.vault_list, Panel::Done { .. })
        })
        .await;
    assert_eq!((v.screen, v.tabs.len()), (Screen::Vault, 3));
    assert_eq!(v.vault_query.text.as_deref(), Some("Target"));
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tab_never_shows_the_note_another_tab_opened() {
    let fx = Fixture::new("tabs-foreign-note");
    fx.vault("home", "notes", &[("Wiki/a.md", "# A\n")]);
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;
    app.send(Cmd::Navigate(Screen::Vault));
    let v = app
        .until("vault", |v| matches!(v.vault_list, Panel::Done { .. }))
        .await;
    app.send(Cmd::VaultOpen {
        from: VaultRef::Row,
        list: done(&v.vault_list).0,
        index: 0,
        path: 0,
    });
    let read = |v: &View| matches!(v.vault_note, Panel::Done { .. });
    app.until("note", read).await;
    app.send(Cmd::TabNew(Screen::Changes));
    app.until("second tab", |v| v.active == 1 && both_done(v))
        .await;
    app.send(Cmd::TabSelect(0));
    app.until("first tab", |v| v.active == 0 && read(v)).await;
    app.send(Cmd::TabSelect(1));
    let v = app
        .until("second tab again", |v| v.active == 1 && both_done(v))
        .await;
    assert!(v.vault_path.is_none() && v.vault_note == Panel::Idle);
    app.send(Cmd::Navigate(Screen::Vault));
    let v = app.until("its vault", |v| v.screen == Screen::Vault).await;
    assert!(v.vault_path.is_none() && v.vault_note == Panel::Idle);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn back_from_the_first_note_returns_to_the_start_page() {
    let fx = Fixture::new("back-to-start");
    fx.vault("empty", "notes", &[("Wiki/a.md", "# A\n")]);
    let mut app = fx.app(Some("empty"));
    app.until("ready", |v| v.folder == FolderState::Empty).await;
    // From the explorer: no screen was navigated to before the note.
    app.send(Cmd::VaultTree("Wiki".into()));
    let v = app
        .until("tree", |v| matches!(v.vault_tree[2], Panel::Done { .. }))
        .await;
    app.send(Cmd::VaultOpen {
        from: VaultRef::Wiki,
        list: done(&v.vault_tree[2]).0,
        index: 0,
        path: 0,
    });
    let v = app
        .until("note", |v| matches!(v.vault_note, Panel::Done { .. }))
        .await;
    assert!(v.can_go_back);
    app.send(Cmd::Back);
    let v = app.until("start page", |v| v.vault_path.is_none()).await;
    assert_eq!(v.screen, Screen::Vault);
    assert_eq!(v.vault_note, Panel::Idle);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn another_repository_keeps_the_vault_history_of_the_tab_on_screen() {
    let fx = Fixture::new("tabs-repo-vault");
    fx.vault(
        "home",
        "notes",
        &[("Wiki/a.md", "# A\n"), ("Wiki/b.md", "# B\n")],
    );
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;
    app.send(Cmd::Navigate(Screen::Vault));
    let v = app
        .until("vault", |v| matches!(v.vault_list, Panel::Done { .. }))
        .await;
    let list = done(&v.vault_list).0;
    for (index, path) in [(0, "Wiki/a.md"), (1, "Wiki/b.md")] {
        app.send(Cmd::VaultOpen {
            from: VaultRef::Row,
            list,
            index,
            path: 0,
        });
        app.until(path, |v| {
            v.vault_path.as_deref() == Some(path) && matches!(v.vault_note, Panel::Done { .. })
        })
        .await;
    }
    app.send(Cmd::Select("two".into()));
    let v = app.loaded("two").await;
    assert_eq!(v.vault_path.as_deref(), Some("Wiki/b.md"));
    assert!(v.can_go_back && !v.can_go_forward);
    app.send(Cmd::Back);
    let v = app
        .until("back to a", |v| {
            v.vault_path.as_deref() == Some("Wiki/a.md")
        })
        .await;
    assert_eq!(v.screen, Screen::Vault);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_palette_search_arrives_with_its_query_and_nothing_behind_it() {
    let fx = Fixture::new("palette-sync");
    fx.vault("home", "notes", &[("Wiki/target.md", "# Target\n")]);
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    let before = app.loaded("one").await.history_move;
    app.send(Cmd::TabSearch {
        text: "trim".into(),
        mode: Some(Mode::Words),
        new_tab: true,
    });
    // The window copies the query into its box when the history move changes, so the first
    // snapshot that carries the move must carry the query too.
    let v = app.until("moved", |v| v.history_move > before).await;
    let query = v.query.as_ref().expect("the query comes with the move");
    assert_eq!((query.text.as_str(), query.mode), ("trim", Mode::Words));
    let v = app
        .until("results", |v| matches!(v.search, Panel::Done { .. }))
        .await;
    assert!(!v.can_go_back);
    let before = v.history_move;
    app.send(Cmd::TabSearch {
        text: "Target".into(),
        mode: None,
        new_tab: true,
    });
    let v = app.until("moved again", |v| v.history_move > before).await;
    assert_eq!(v.vault_query.text.as_deref(), Some("Target"));
    assert!(!v.can_go_back);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn open_project_switches_in_one_step() {
    let fx = Fixture::new("open-project");
    fx.vault("home", "notes", &[("Wiki/a.md", "# A\n")]);
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;
    let open = |repo: &str, screen| Cmd::OpenProject {
        repo: repo.into(),
        screen,
    };
    app.send(open("two", Screen::Changes));
    let v = app
        .until("changes of two", |v| {
            v.repo.as_deref() == Some("two")
                && [&v.status, &v.map, &v.changes, &v.checks]
                    .into_iter()
                    .all(answered)
        })
        .await;
    assert_eq!(v.screen, Screen::Changes);
    assert!(matches!(v.changes, Panel::Done { .. }));
    assert!(!v.can_go_back);
    // Already at the root: nothing.
    app.send(open("two", Screen::Changes));
    app.quiet().await;

    app.send(Cmd::Navigate(Screen::Vault));
    app.until("vault", |v| {
        answered(&v.vault_status) && answered(&v.vault_list)
    })
    .await;
    app.send(open("one", Screen::Changes));
    let v = app
        .until("changes of one", |v| {
            v.repo.as_deref() == Some("one")
                && [&v.status, &v.map, &v.changes, &v.checks]
                    .into_iter()
                    .all(answered)
        })
        .await;
    assert!(v.can_go_back);
    app.send(Cmd::Back);
    let v = app
        .until("the vault place stays", |v| {
            v.screen == Screen::Vault && answered(&v.status) && answered(&v.vault_list)
        })
        .await;

    // The place shown has no map; the tree asks for it from here, once.
    assert_eq!(v.map, Panel::Idle);
    app.send(Cmd::ShowMap);
    app.until("map", |v| matches!(v.map, Panel::Done { .. }))
        .await;
    app.send(Cmd::ShowMap);
    app.quiet().await;

    app.send(open("nope", Screen::Changes));
    app.send(open("one", Screen::Code));
    app.quiet().await;
    app.assert_no_foreign_payload();
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tree_row_opens_the_root() {
    let fx = Fixture::new("tree-root");
    fx.notes("one");
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    let v = app.loaded("one").await;
    app.send(Cmd::SelectArea {
        list: done(&v.map).0,
        index: 0,
    });
    app.until("area", |v| v.selected_area.is_some()).await;
    let root = |screen| Cmd::OpenProject {
        repo: "one".into(),
        screen,
    };
    app.send(root(Screen::Overview));
    let v = app
        .until("overview root", |v| v.selected_area.is_none())
        .await;
    assert!(v.can_go_back);

    app.send(Cmd::Navigate(Screen::Knowledge));
    app.until("records", |v| v.screen == Screen::Knowledge)
        .await;
    let v = app.noted(query("title", NoteBy::Text)).await;
    app.note_opened(NoteRef::Hits, done(&v.notes).0, 0).await;
    app.send(root(Screen::Knowledge));
    let v = app.until("records root", |v| v.note == Panel::Idle).await;
    assert_eq!(v.screen, Screen::Knowledge);
    assert_eq!(v.note_query, Some(query("title", NoteBy::Text)));
    assert!(matches!(v.notes, Panel::Done { .. }));
    app.send(Cmd::Back);
    let v = app
        .until("the note again", |v| matches!(v.note, Panel::Done { .. }))
        .await;
    assert_eq!(shown(&v), ("d1", 2));
    app.assert_no_foreign_payload();
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_tab_opens_at_the_place_named() {
    let fx = Fixture::new("new-tab-at");
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;
    let v = app.searched("one", Mode::Name).await;
    let row = |list| {
        Cmd::NewTabAt(Place::Open {
            from: Pick::Results,
            list,
            index: 0,
        })
    };
    let list = done(&v.search).0;
    app.send(row(list));
    let v = app
        .until("the definition in its own tab", |v| {
            v.tabs.len() == 2 && answered(&v.status) && answered(&v.detail)
        })
        .await;
    assert_eq!((v.active, v.screen), (1, Screen::Code));
    assert!(matches!(v.detail, Panel::Done { .. }));
    assert!(v.history_inspector && !v.can_go_back);
    assert_eq!((v.query, v.search), (None, Panel::Idle));

    app.send(Cmd::TabSelect(0));
    let v = app
        .until("the search again", |v| {
            v.active == 0 && answered(&v.status) && answered(&v.search)
        })
        .await;
    assert_eq!(v.query.as_ref().map(|q| q.text.as_str()), Some("one"));
    assert_eq!(v.detail, Panel::Idle);
    // The list that row was on has been replaced: no tab.
    app.send(row(list));
    app.quiet().await;

    app.send(Cmd::NewTabAt(Place::Project {
        repo: "one".into(),
        screen: Screen::Changes,
    }));
    let v = app
        .until("changes in its own tab", |v| {
            v.tabs.len() == 3 && [&v.status, &v.changes, &v.checks].into_iter().all(answered)
        })
        .await;
    assert_eq!((v.active, v.screen), (1, Screen::Changes));
    assert!(matches!(v.changes, Panel::Done { .. }));
    app.assert_no_foreign_payload();
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_tab_takes_a_note_an_area_a_vault_row_or_another_project() {
    let fx = Fixture::new("new-tab-places");
    fx.notes("one");
    fx.vault("home", "vault", &[("Wiki/a.md", "# A\n")]);
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;

    // A linked note keeps the definition it was reached through.
    let linked = app.linked_list().await;
    app.send(Cmd::NewTabAt(Place::Note {
        from: NoteRef::Linked,
        list: linked,
        index: 0,
    }));
    let v = app
        .until("the note in its own tab", |v| {
            v.tabs.len() == 2
                && [&v.status, &v.detail, &v.note, &v.outbound, &v.inbound]
                    .into_iter()
                    .all(answered)
        })
        .await;
    assert_eq!((v.screen, shown(&v)), (Screen::Knowledge, ("d1", 1)));
    assert!(v.note_binding.is_some() && v.history_inspector);

    // The tree lists areas on any screen.
    app.send(Cmd::ShowMap);
    let v = app.until("map", |v| answered(&v.map)).await;
    app.send(Cmd::NewTabAt(Place::Area {
        list: done(&v.map).0,
        index: 0,
    }));
    let v = app
        .until("the area in its own tab", |v| {
            v.tabs.len() == 3 && answered(&v.status) && answered(&v.map)
        })
        .await;
    assert_eq!((v.active, v.screen), (2, Screen::Overview));
    assert!(v.selected_area.is_some() && v.history_inspector);

    app.send(Cmd::Navigate(Screen::Vault));
    let v = app
        .until("vault", |v| {
            v.screen == Screen::Vault && answered(&v.vault_status) && answered(&v.vault_list)
        })
        .await;
    app.send(Cmd::NewTabAt(Place::Vault {
        from: VaultRef::Row,
        list: done(&v.vault_list).0,
        index: 0,
        path: 0,
    }));
    let v = app
        .until("the vault note in its own tab", |v| {
            v.tabs.len() == 4
                && answered(&v.status)
                && answered(&v.vault_note)
                && answered(&v.vault_links)
                && answered(&v.vault_history)
        })
        .await;
    assert_eq!(v.vault_path.as_deref(), Some("Wiki/a.md"));
    assert_eq!((v.screen, v.can_go_back), (Screen::Vault, false));

    for (repo, screen) in [("nope", Screen::Overview), ("two", Screen::Code)] {
        app.send(Cmd::NewTabAt(Place::Project {
            repo: repo.into(),
            screen,
        }));
    }
    app.quiet().await;
    app.send(Cmd::NewTabAt(Place::Project {
        repo: "two".into(),
        screen: Screen::Overview,
    }));
    let v = app
        .until("another project in its own tab", |v| {
            v.tabs.len() == 5 && answered(&v.status) && answered(&v.map)
        })
        .await;
    assert_eq!(
        (v.repo.as_deref(), v.screen),
        (Some("two"), Screen::Overview)
    );
    assert_eq!(v.tabs[1].label, None);
    app.assert_no_foreign_payload();
    app.stop().await;
}

fn tab_search(text: &str, mode: Option<Mode>) -> Cmd {
    Cmd::TabSearch {
        text: text.into(),
        mode,
        new_tab: false,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_search_stays_in_the_tab_when_asked() {
    let fx = Fixture::new("search-here");
    fx.vault("home", "notes", &[("Wiki/a.md", "# Alpha\n")]);
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;
    app.send(tab_search("one", Some(Mode::Name)));
    let v = app.until("results", |v| answered(&v.search)).await;
    assert_eq!((v.screen, v.tabs.len(), v.active), (Screen::Code, 1, 0));
    assert!(v.can_go_back);

    // A vault search leaves the open note for its list.
    app.send(Cmd::Navigate(Screen::Vault));
    let v = app.until("vault", |v| answered(&v.vault_list)).await;
    app.send(open_vault(VaultRef::Row, done(&v.vault_list).0, 0, 0));
    app.noted_vault("Wiki/a.md").await;
    app.send(tab_search(" Alpha ", None));
    let v = app.listed("search", |q| q.text.is_some()).await;
    assert_eq!(v.vault_query.text.as_deref(), Some("Alpha"));
    assert_eq!((v.vault_path, v.vault_note), (None, Panel::Idle));
    assert_eq!((v.vault_links, v.tabs.len()), (Panel::Idle, 1));
    // One entry: one step back is the note.
    app.send(Cmd::Back);
    app.noted_vault("Wiki/a.md").await;
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_filter_shows_the_list_instead_of_the_note() {
    let fx = Fixture::new("filter-list");
    fx.vault("home", "notes", &[("Wiki/a.md", "# A\n")]);
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;
    app.send(Cmd::Navigate(Screen::Vault));
    let v = app.until("vault", |v| answered(&v.vault_list)).await;
    app.send(open_vault(VaultRef::Row, done(&v.vault_list).0, 0, 0));
    app.noted_vault("Wiki/a.md").await;

    app.send(Cmd::VaultZone(None));
    let v = app
        .until("the list", |v| {
            v.vault_path.is_none() && answered(&v.vault_list)
        })
        .await;
    assert_eq!(v.screen, Screen::Vault);
    assert_eq!((v.vault_note, v.vault_links), (Panel::Idle, Panel::Idle));
    app.send(Cmd::Back);
    app.noted_vault("Wiki/a.md").await;

    // From another screen it is one step there, and one step back.
    app.send(Cmd::Navigate(Screen::Code));
    app.until("code", |v| v.screen == Screen::Code).await;
    app.send(Cmd::VaultZone(None));
    app.until("the list again", |v| {
        v.screen == Screen::Vault && v.vault_path.is_none() && answered(&v.vault_list)
    })
    .await;
    app.send(Cmd::Back);
    let v = app.until("back", |v| v.screen != Screen::Vault).await;
    assert_eq!(v.screen, Screen::Code);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn back_shows_the_list_that_was_there() {
    let fx = Fixture::new("back-list");
    let many: Vec<String> = (0..60).map(|i| format!("Scratch/n{i:02}.md")).collect();
    let mut notes: Vec<(&str, &str)> = many.iter().map(|p| (p.as_str(), "x\n")).collect();
    notes.push(("Wiki/a.md", "# Alpha\n"));
    notes.push(("Wiki/b.md", "# Beta\n"));
    fx.vault("home", "notes", &notes);
    let mut app = fx.app(Some("home"));
    app.vault().await;
    let text = |t: &'static str| move |q: &session::VaultQuery| q.text.as_deref() == Some(t);
    app.send(Cmd::VaultSearch("Alpha".into()));
    app.listed("alpha", text("Alpha")).await;
    app.send(Cmd::VaultSearch("Beta".into()));
    app.listed("beta", text("Beta")).await;
    app.send(Cmd::Back);
    let v = app.listed("alpha again", text("Alpha")).await;
    assert_eq!(paths(&v.vault_list), ["Wiki/a.md"]);

    // A later page is part of the place.
    app.send(Cmd::VaultZone(Some("Scratch".into())));
    let v = app.listed("zone", |q| q.zone.is_some()).await;
    app.send(Cmd::VaultPage {
        list: done(&v.vault_list).0,
        forward: true,
    });
    let v = app.listed("next", |q| q.offset == 50).await;
    app.send(open_vault(VaultRef::Row, done(&v.vault_list).0, 0, 0));
    app.noted_vault("Scratch/n50.md").await;
    app.send(Cmd::Back);
    let v = app
        .until("the page", |v| {
            v.vault_path.is_none() && answered(&v.vault_list)
        })
        .await;
    assert_eq!(v.vault_query.offset, 50);
    app.send(Cmd::VaultSearch("Alpha".into()));
    app.listed("search", text("Alpha")).await;
    app.send(Cmd::Back);
    let v = app.listed("the page asked again", |q| q.offset == 50).await;
    assert_eq!(v.vault_query.zone.as_deref(), Some("Scratch"));
    assert_eq!(paths(&v.vault_list)[0], "Scratch/n50.md");
    assert_eq!(paths(&v.vault_list).len(), 10);
    assert_lists_match_their_query(&app);
    app.stop().await;
}

/// No snapshot ever showed the rows of one query under another.
fn assert_lists_match_their_query(app: &App) {
    for v in &app.seen {
        if let Panel::Done {
            data: Some(data), ..
        } = &v.vault_list
        {
            assert_eq!(data["query"].as_str(), v.vault_query.text.as_deref());
            assert_eq!(data["offset"].as_u64(), Some(v.vault_query.offset));
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn two_tabs_keep_their_own_lists() {
    let fx = Fixture::new("tab-lists");
    fx.vault(
        "home",
        "notes",
        &[("Scratch/s.md", "one\n"), ("Wiki/w.md", "two\n")],
    );
    let mut app = fx.app(Some("home"));
    app.vault().await;
    app.send(Cmd::VaultZone(Some("Wiki".into())));
    app.listed("wiki", |q| q.zone.is_some()).await;

    // A new tab starts with its own, unfiltered list.
    app.send(Cmd::TabNew(Screen::Vault));
    let v = app
        .until("second tab", |v| v.active == 1 && answered(&v.vault_list))
        .await;
    assert_eq!(v.vault_query, session::VaultQuery::default());
    app.send(Cmd::VaultZone(Some("Scratch".into())));
    let v = app.listed("scratch", |q| q.zone.is_some()).await;
    assert_eq!(
        tabs(&v),
        (
            vec![
                (Screen::Vault, Some("Wiki")),
                (Screen::Vault, Some("Scratch"))
            ],
            1
        )
    );

    app.send(Cmd::TabSelect(0));
    let v = app
        .until("first tab", |v| v.active == 0 && answered(&v.vault_list))
        .await;
    assert_eq!(paths(&v.vault_list), ["Wiki/w.md"]);
    app.send(Cmd::TabSelect(1));
    let v = app
        .until("second again", |v| v.active == 1 && answered(&v.vault_list))
        .await;
    assert_eq!(paths(&v.vault_list), ["Scratch/s.md"]);

    // The label of a search is its text.
    app.send(Cmd::VaultSearch("two".into()));
    let v = app.listed("search", |q| q.text.is_some()).await;
    assert_eq!(v.tabs[1].label.as_deref(), Some("two"));
    assert_lists_match_their_query(&app);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn hubs_and_entry_points_open() {
    let fx = Fixture::new("area-rows");
    fx.import_one();
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    let v = app.loaded("one").await;
    let (list, map) = done(&v.map);
    let areas = map["areas"].as_array().unwrap();
    let index = areas.iter().position(|a| a["area"] == "src").unwrap();
    let area = areas[index].clone();
    let open = |from, list, index| Cmd::UiOpen { from, list, index };

    // No area is selected yet: a row names nothing.
    app.send(Cmd::Open {
        from: Pick::Hubs,
        list,
        index: 0,
    });
    app.quiet().await;
    app.send(Cmd::SelectArea { list, index });
    app.until("area", |v| v.selected_area.is_some()).await;
    app.send(open(Pick::Hubs, list + 1000, 0));
    app.send(open(Pick::Hubs, list, 99));
    app.quiet().await;

    let mut list = list;
    for (from, rows) in [(Pick::Hubs, "hubs"), (Pick::Entries, "entry_points")] {
        let row = &area[rows][0];
        app.send(open(from, list, 0));
        let v = app.until(rows, |v| answered(&v.detail)).await;
        assert_eq!(v.screen, Screen::Code);
        let at = &done(&v.detail).1["anchors"][0]["resolved"];
        assert_eq!(
            (&at["path"], &at["line"]),
            (&row["path"], &row["line"]),
            "{rows}: {at}"
        );
        app.send(Cmd::Back);
        let v = app
            .until("the area again", |v| {
                v.screen == Screen::Overview && answered(&v.map)
            })
            .await;
        assert_eq!(v.selected_area.as_deref(), Some("src"));
        list = done(&v.map).0;
    }
    app.assert_no_foreign_payload();
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tabs_search_is_asked_for_on_the_notes_screen() {
    let fx = Fixture::new("tab-list-project");
    fx.vault(
        "home",
        "notes",
        &[("Scratch/s.md", "one\n"), ("Wiki/w.md", "two\n")],
    );
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;
    app.send(Cmd::Navigate(Screen::Code));
    app.until("code", |v| v.screen == Screen::Code).await;
    app.send(Cmd::TabNew(Screen::Vault));
    app.until("second tab", |v| v.active == 1 && answered(&v.vault_list))
        .await;
    app.send(Cmd::VaultZone(Some("Wiki".into())));
    app.listed("wiki", |q| q.zone.is_some()).await;

    // The other tab's filter does not come along.
    app.send(Cmd::TabSelect(0));
    app.until("code again", |v| v.active == 0 && answered(&v.status))
        .await;
    app.send(Cmd::Navigate(Screen::Vault));
    let v = app
        .until("its notes", |v| {
            v.screen == Screen::Vault && answered(&v.vault_list)
        })
        .await;
    assert_eq!(v.vault_query, session::VaultQuery::default());

    // A search stays with its tab. Only the Notes screen lists it, so only it asks.
    app.send(Cmd::VaultSearch("two".into()));
    app.listed("search", |q| q.text.is_some()).await;
    app.send(Cmd::Navigate(Screen::Code));
    app.until("code", |v| v.screen == Screen::Code).await;
    app.send(Cmd::TabSelect(1));
    app.listed("wiki again", |q| q.zone.is_some()).await;
    app.send(Cmd::TabSelect(0));
    let v = app
        .until("the project screen", |v| {
            v.active == 0 && answered(&v.status)
        })
        .await;
    assert_eq!(
        (v.screen, v.vault_query.text.as_deref()),
        (Screen::Code, Some("two"))
    );
    assert_eq!(v.vault_list, Panel::Idle);
    app.send(Cmd::Navigate(Screen::Vault));
    let v = app.listed("the search again", |q| q.text.is_some()).await;
    assert_eq!(paths(&v.vault_list), ["Wiki/w.md"]);
    assert_lists_match_their_query(&app);
    app.stop().await;
}

impl App {
    /// The first snapshot after `cmd`. A reload always publishes, so an ignored command
    /// fails the caller's assertion instead of waiting for nothing.
    async fn first_view_after(&mut self, cmd: Cmd) -> View {
        self.send(cmd);
        self.send(Cmd::Reload);
        self.until("a snapshot", |_| true).await
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_area_opens_from_another_screen_in_one_step() {
    let fx = Fixture::new("area-one-step");
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    let v = app.loaded("one").await;
    let list = done(&v.map).0;
    app.send(Cmd::Navigate(Screen::Changes));
    app.until("changes", |v| v.screen == Screen::Changes && both_done(v))
        .await;

    // The tree's row names the area; no screen change comes before it.
    let v = app
        .first_view_after(Cmd::SelectArea { list, index: 0 })
        .await;
    assert_eq!(v.screen, Screen::Overview);
    let area = v.selected_area.clone();
    assert!(area.is_some());
    app.send(Cmd::Back);
    app.until("one step back", |v| {
        v.screen == Screen::Changes && both_done(v)
    })
    .await;

    // The area stays selected behind another screen: its row still leads to it.
    app.send(Cmd::Forward);
    app.until("the area", |v| {
        v.screen == Screen::Overview && answered(&v.map)
    })
    .await;
    app.send(Cmd::Navigate(Screen::Changes));
    let v = app
        .until("changes again", |v| {
            v.screen == Screen::Changes && both_done(v)
        })
        .await;
    assert_eq!(v.selected_area, area);
    let v = app
        .first_view_after(Cmd::SelectArea {
            list: done(&v.map).0,
            index: 0,
        })
        .await;
    assert_eq!((v.screen, v.selected_area), (Screen::Overview, area));
    app.assert_no_foreign_payload();
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_notes_row_shows_the_list_instead_of_the_note() {
    let fx = Fixture::new("notes-root");
    fx.vault("home", "notes", &[("Wiki/a.md", "# A\n")]);
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;
    app.send(Cmd::Navigate(Screen::Vault));
    let v = app.until("vault", |v| answered(&v.vault_list)).await;
    app.send(open_vault(VaultRef::Row, done(&v.vault_list).0, 0, 0));
    app.noted_vault("Wiki/a.md").await;

    let v = app.first_view_after(Cmd::Navigate(Screen::Vault)).await;
    assert_eq!(v.vault_path, None);
    assert_eq!((v.vault_note, v.vault_links), (Panel::Idle, Panel::Idle));
    app.send(Cmd::Back);
    app.noted_vault("Wiki/a.md").await;

    // From another screen it is one step to the list, and one step back.
    app.send(Cmd::Navigate(Screen::Code));
    app.until("code", |v| v.screen == Screen::Code).await;
    app.send(Cmd::Navigate(Screen::Vault));
    let v = app.until("notes", |v| v.screen == Screen::Vault).await;
    assert_eq!(v.vault_path, None);
    app.send(Cmd::Back);
    app.until("back to code", |v| v.screen == Screen::Code)
        .await;

    // On the list already: nothing to do.
    app.send(Cmd::Navigate(Screen::Vault));
    // The project status that going back to Code asked for can still be on its way.
    app.until("notes again", |v| {
        v.screen == Screen::Vault
            && answered(&v.status)
            && answered(&v.vault_list)
            && answered(&v.vault_status)
    })
    .await;
    app.send(Cmd::Navigate(Screen::Vault));
    app.quiet().await;
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_changes_row_leaves_a_compare_behind() {
    let fx = Fixture::new("changes-root");
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;
    app.send(Cmd::Navigate(Screen::Changes));
    app.until("changes", both_done).await;
    let compared = |v: &View| {
        both_done(v)
            && v.changeset
                .as_ref()
                .is_some_and(|c| c.scope == Scope::Compare)
    };
    let root = Cmd::OpenProject {
        repo: "one".into(),
        screen: Screen::Changes,
    };
    let all = Some(Changeset {
        scope: Scope::All,
        base: None,
    });

    // From another screen of the same project.
    app.send(changes(Scope::Compare, Some("HEAD")));
    app.until("compare", compared).await;
    app.send(Cmd::Navigate(Screen::Code));
    app.until("code", |v| v.screen == Screen::Code).await;
    app.send(root);
    let v = app
        .until("changes again", |v| {
            v.screen == Screen::Changes && both_done(v)
        })
        .await;
    assert_eq!(v.changeset, all);

    // From the Changes screen itself the row is not dead, and Back returns the compare.
    app.send(changes(Scope::Compare, Some("HEAD")));
    app.until("compare", compared).await;
    app.send(Cmd::OpenProject {
        repo: "one".into(),
        screen: Screen::Changes,
    });
    let v = app
        .until("the root", |v| both_done(v) && v.changeset == all)
        .await;
    assert!(v.can_go_back);
    app.send(Cmd::Back);
    app.until("the compare", compared).await;
    app.assert_no_foreign_payload();
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_list_already_shown_adds_no_history() {
    let fx = Fixture::new("same-list");
    fx.vault("home", "notes", &[("Wiki/a.md", "# A\n")]);
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;
    app.send(Cmd::Navigate(Screen::Vault));
    app.until("vault", |v| answered(&v.vault_list)).await;

    // Asked twice, each filter and search is one place to go back over.
    for cmd in [
        || Cmd::VaultZone(Some("Wiki".into())),
        || Cmd::VaultSearch("A".into()),
    ] {
        let mut last = None;
        for _ in 0..2 {
            app.send(cmd());
            let v = app
                .until("the list", |v| {
                    matches!(&v.vault_list, Panel::Done { list, .. } if Some(*list) != last)
                        && (v.vault_query.zone.is_some() || v.vault_query.text.is_some())
                })
                .await;
            last = Some(done(&v.vault_list).0);
        }
    }
    app.send(Cmd::Back);
    let v = app
        .until("one step back", |v| {
            v.history_move > 0 && answered(&v.vault_list)
        })
        .await;
    assert_eq!(
        (v.vault_query.zone.as_deref(), v.vault_query.text.as_deref()),
        (Some("Wiki"), None)
    );
    app.send(Cmd::Back);
    let v = app
        .until("two steps back", |v| {
            v.vault_query.zone.is_none() && answered(&v.vault_list)
        })
        .await;
    assert_eq!(v.vault_query.text, None);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_definition_tab_stays_chosen() {
    let fx = Fixture::new("chosen-tab");
    fx.notes("one");
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    app.send(Cmd::Select("one".into()));
    app.loaded("one").await;
    let v = app.searched("n", Mode::Name).await;
    let (list, found) = done(&v.search);
    let rows = found["results"].as_array().unwrap();
    let main = rows.iter().position(|r| r["name"] == "main").unwrap();
    let one = rows.iter().position(|r| r["name"] == "one").unwrap();
    let choose = |tab, v: &View| Cmd::SetCodeTab {
        tab,
        list: done(&v.detail).0,
    };

    // Results, a definition, Impact, Back, another definition.
    let v = app.opened(Pick::Results, list, main).await;
    app.send(choose(CodeTab::Impact, &v));
    let v = app.until("impact", |v| v.code_tab == CodeTab::Impact).await;
    let before = v.history_move;
    app.send(Cmd::Back);
    let v = app
        .until("results", |v| {
            v.history_move > before && answered(&v.search) && v.detail == Panel::Idle
        })
        .await;
    let v = app.opened(Pick::Results, done(&v.search).0, one).await;
    assert_eq!(
        v.code_tab,
        CodeTab::Impact,
        "the next definition from results"
    );

    app.send(Cmd::NewTabAt(Place::Open {
        from: Pick::Results,
        list: done(&v.search).0,
        index: main,
    }));
    let v = app
        .until("a new tab", |v| v.tabs.len() == 2 && answered(&v.detail))
        .await;
    assert_eq!(v.code_tab, CodeTab::Impact, "a definition in a new tab");
    app.send(choose(CodeTab::Source, &v));
    app.until("details", |v| v.code_tab == CodeTab::Source)
        .await;

    // A place keeps the tab it was left with; the next one opened gets the choice.
    app.send(Cmd::TabSelect(0));
    let v = app
        .until("the first tab", |v| v.active == 0 && answered(&v.detail))
        .await;
    assert_eq!(v.code_tab, CodeTab::Impact, "the place's own tab");
    let detail_list = done(&v.detail).0;
    let v = app.note_opened(NoteRef::Linked, detail_list, 0).await;
    app.send(Cmd::LinkedDefinition {
        note_list: done(&v.note).0,
        detail_list,
    });
    let v = app
        .until("linked definition", |v| v.screen == Screen::Code)
        .await;
    assert_eq!(v.code_tab, CodeTab::Source, "a definition from a note");

    // A search in a new tab, which starts empty, keeps the choice too.
    app.send(Cmd::TabSearch {
        text: "one".into(),
        mode: Some(Mode::Name),
        new_tab: true,
    });
    let v = app
        .until("the search in its tab", |v| {
            v.tabs.len() == 3 && answered(&v.search)
        })
        .await;
    let v = app.opened(Pick::Results, done(&v.search).0, 0).await;
    assert_eq!(
        v.code_tab,
        CodeTab::Source,
        "a definition in a searched tab"
    );
    app.assert_no_foreign_payload();
    app.stop().await;
}

fn create(id: u64, name: &str, content: &str) -> Cmd {
    Cmd::VaultWrite {
        id,
        note: NoteWrite::Create {
            zone: "Scratch".into(),
            name: name.into(),
            content: content.into(),
        },
    }
}

fn update(id: u64, path: &str, hash: &str, content: &str) -> Cmd {
    Cmd::VaultWrite {
        id,
        note: NoteWrite::Update {
            path: path.into(),
            expected_hash: hash.into(),
            content: content.into(),
        },
    }
}

fn waiting(p: &Panel) -> bool {
    matches!(p, Panel::Queued | Panel::Loading)
}

fn hash_of(v: &View) -> String {
    done(&v.vault_note).1["hash"].as_str().unwrap().into()
}

fn refusal(p: &Panel) -> (&str, &str) {
    match p {
        Panel::Failed { error, message, .. } => (error, message),
        other => panic!("not refused: {other:?}"),
    }
}

fn disk(root: &Path, path: &str) -> String {
    std::fs::read_to_string(root.join(path)).unwrap()
}

impl App {
    /// The first snapshot that shows the outcome of write `id`.
    async fn written(&mut self, id: u64) -> View {
        self.until("written", |v| {
            v.vault_write_id == id && v.vault_write != Panel::Idle && !waiting(&v.vault_write)
        })
        .await
    }

    /// Every vault panel that was asked for has its answer.
    async fn settled(&mut self) -> View {
        self.until("settled", |v| {
            let all = [
                &v.vault_status,
                &v.vault_list,
                &v.vault_note,
                &v.vault_links,
                &v.vault_history,
                &v.vault_write,
            ];
            !all.into_iter().chain(&v.vault_tree).any(waiting)
        })
        .await
    }

    /// The vault screen with one note open and the Scratch and Wiki trees loaded.
    async fn editing(&mut self, path: &str) -> View {
        let v = self.vault().await;
        let index = paths(&v.vault_list).iter().position(|p| p == path).unwrap();
        self.send(open_vault(VaultRef::Row, done(&v.vault_list).0, index, 0));
        self.noted_vault(path).await;
        self.send(Cmd::VaultTree("Scratch".into()));
        self.send(Cmd::VaultTree("Wiki".into()));
        self.until("trees", |v| {
            answered(&v.vault_tree[0]) && answered(&v.vault_tree[2])
        })
        .await
    }
}

const NOTE: &str = "# Alpha\nbody\n";

#[tokio::test(flavor = "multi_thread")]
async fn a_created_note_is_opened() {
    let fx = Fixture::new("write-create");
    let root = fx.vault("empty", "notes", &[]);
    let mut app = fx.app(Some("empty"));
    app.vault().await;
    app.send(create(7, "new", NOTE));
    let v = app.written(7).await;
    assert_eq!(done(&v.vault_write).1["path"], "Scratch/new.md");
    let v = app.noted_vault("Scratch/new.md").await;
    assert_eq!(done(&v.vault_note).1["content"], NOTE);
    assert_eq!(disk(&root, "Scratch/new.md"), NOTE);
    // One entry: one step back is the list, and nothing is behind it.
    app.send(Cmd::Back);
    let v = app.until("back", |v| v.vault_path.is_none()).await;
    assert!(!v.can_go_back);
    assert_eq!(v.vault_write, Panel::Idle);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_write_runs_before_waiting_reads() {
    let fx = Fixture::new("write-front");
    fx.vault("empty", "notes", &[("Wiki/a.md", NOTE)]);
    let mut app = fx.app(Some("empty"));
    app.editing("Wiki/a.md").await;
    app.send(Cmd::Reload);
    app.send(create(1, "new", NOTE));
    let v = app
        .until("writing", |v| v.vault_write == Panel::Loading)
        .await;
    assert_eq!(v.vault_status, Panel::Queued);
    assert_eq!(v.vault_note, Panel::Queued);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_saved_note_is_read_again() {
    let fx = Fixture::new("write-update");
    let root = fx.vault("empty", "notes", &[("Wiki/a.md", NOTE)]);
    let mut app = fx.app(Some("empty"));
    let v = app.editing("Wiki/a.md").await;

    // The same title and projects: the counts and the tree stay.
    let from = app.seen.len();
    app.send(update(1, "Wiki/a.md", &hash_of(&v), "# Alpha\nmore\n"));
    let v = app.written(1).await;
    assert_eq!(v.vault_note, Panel::Queued);
    assert_eq!(v.vault_list, Panel::Idle);
    let v = app.noted_vault("Wiki/a.md").await;
    assert_eq!(done(&v.vault_note).1["content"], "# Alpha\nmore\n");
    assert!(app.seen[from..]
        .iter()
        .all(|v| !waiting(&v.vault_status) && !waiting(&v.vault_tree[2])));

    app.send(update(2, "Wiki/a.md", &hash_of(&v), "# Beta\nmore\n"));
    app.written(2).await;
    let v = app
        .until("new title", |v| {
            answered(&v.vault_status)
                && answered(&v.vault_links)
                && matches!(&v.vault_tree[2], Panel::Done { data: Some(d), .. }
                    if d["notes"][0]["title"] == "Beta")
        })
        .await;
    assert!(app.seen[from..].iter().any(|v| waiting(&v.vault_status)));
    assert!(app.seen[from..].iter().all(|v| !waiting(&v.vault_tree[0])));

    // The largest body the core takes, every byte escaped on the way back.
    let big = "\"".repeat(262_144);
    app.send(update(3, "Wiki/a.md", &hash_of(&v), &big));
    app.written(3).await;
    let v = app.noted_vault("Wiki/a.md").await;
    assert_eq!(done(&v.vault_note).1["content"], big.as_str());
    assert_eq!(disk(&root, "Wiki/a.md"), big);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_created_note_is_in_its_tree() {
    let fx = Fixture::new("write-tree");
    fx.vault("empty", "notes", &[("Scratch/old.md", NOTE)]);
    let mut app = fx.app(Some("empty"));
    app.editing("Scratch/old.md").await;
    app.send(create(1, "new", NOTE));
    let v = app.written(1).await;
    assert_eq!(v.vault_tree[0], Panel::Queued);
    assert_eq!(v.vault_status, Panel::Queued);
    let v = app.settled().await;
    assert_eq!(
        paths(&v.vault_tree[0]),
        ["Scratch/new.md", "Scratch/old.md"]
    );
    assert_eq!(done(&v.vault_status).1["notes"]["Scratch"], 2);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_note_on_screen_is_saved() {
    let fx = Fixture::new("write-screen");
    let root = fx.vault(
        "empty",
        "notes",
        &[("Wiki/a.md", NOTE), ("Wiki/b.md", NOTE)],
    );
    let mut app = fx.app(Some("empty"));
    let v = app.editing("Wiki/a.md").await;
    // The two notes hold the same text, so this hash would pass the core.
    app.send(update(1, "Wiki/b.md", &hash_of(&v), "# Other\n"));
    let v = app.written(1).await;
    assert_eq!(refusal(&v.vault_write).0, "not_on_screen");
    app.send(Cmd::Reload);
    app.settled().await;
    assert_eq!(disk(&root, "Wiki/b.md"), NOTE);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn one_write_at_a_time() {
    let fx = Fixture::new("write-one");
    let root = fx.vault("empty", "notes", &[]);
    let mut app = fx.app(Some("empty"));
    app.vault().await;
    app.send(create(1, "first", NOTE));
    app.send(create(2, "second", NOTE));
    app.written(1).await;
    let v = app.settled().await;
    assert_eq!(v.vault_write_id, 1);
    assert!(!root.join("Scratch/second.md").exists());
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_write_is_not_resent() {
    let fx = Fixture::new("write-resend");
    let root = fx.vault("empty", "notes", &[("Scratch/taken.md", "old\n")]);
    let mut app = fx.app(Some("empty"));
    app.vault().await;
    app.send(create(1, "taken", NOTE));
    let v = app.written(1).await;
    assert_eq!(refusal(&v.vault_write).0, "exists");
    app.settled().await;
    // The cause is gone: a second send would now write the file.
    std::fs::remove_file(root.join("Scratch/taken.md")).unwrap();
    app.send(Cmd::Again(Target::VaultWrite));
    app.send(Cmd::Reload);
    let from = app.seen.len();
    let v = app.settled().await;
    assert!(!root.join("Scratch/taken.md").exists());
    assert!(app.seen[from..].iter().all(|v| !waiting(&v.vault_write)));
    assert_eq!(refusal(&v.vault_write).0, "exists");
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn navigation_does_not_stop_a_write() {
    let fx = Fixture::new("write-navigation");
    let root = fx.vault("home", "notes", &[("Wiki/a.md", NOTE)]);
    let mut app = fx.app(Some("home"));
    let v = app.editing("Wiki/a.md").await;
    app.send(update(1, "Wiki/a.md", &hash_of(&v), "# Alpha\nkept\n"));
    app.send(Cmd::Reload);
    app.send(Cmd::Cancel(Target::VaultWrite));
    app.send(Cmd::VaultZone(Some("Scratch".into())));
    app.send(Cmd::Select("one".into()));
    let v = app.written(1).await;
    done(&v.vault_write);
    assert_eq!(disk(&root, "Wiki/a.md"), "# Alpha\nkept\n");
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_write_error_does_not_follow_to_another_note() {
    let fx = Fixture::new("write-follow");
    fx.vault(
        "empty",
        "notes",
        &[("Wiki/a.md", NOTE), ("Wiki/b.md", NOTE)],
    );
    let mut app = fx.app(Some("empty"));
    app.editing("Wiki/a.md").await;
    app.send(update(1, "Wiki/a.md", "0", "x\n"));
    let v = app.written(1).await;
    refusal(&v.vault_write);
    let v = app.settled().await;
    refusal(&v.vault_write);
    app.send(Cmd::VaultZone(None));
    let v = app.until("list", |v| v.vault_path.is_none()).await;
    assert_eq!(v.vault_write, Panel::Idle);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_create_can_be_corrected() {
    let fx = Fixture::new("write-correct");
    let root = fx.vault("empty", "notes", &[("Scratch/taken.md", NOTE)]);
    let mut app = fx.app(Some("empty"));
    app.editing("Scratch/taken.md").await;
    app.send(Cmd::VaultZone(None));
    app.settled().await;
    app.send(create(1, "taken", "new\n"));
    let v = app.written(1).await;
    assert_eq!(refusal(&v.vault_write).0, "exists");
    assert_eq!(v.vault_list, Panel::Queued);
    assert_eq!(v.vault_tree[0], Panel::Queued);
    app.settled().await;
    app.send(create(2, "free", "new\n"));
    let v = app.written(2).await;
    done(&v.vault_write);
    assert_eq!(disk(&root, "Scratch/free.md"), "new\n");
    assert_eq!(disk(&root, "Scratch/taken.md"), NOTE);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_save_can_be_redone_on_the_current_text() {
    let fx = Fixture::new("write-redo");
    let root = fx.vault("empty", "notes", &[("Wiki/a.md", NOTE)]);
    let mut app = fx.app(Some("empty"));
    let v = app.editing("Wiki/a.md").await;
    std::fs::write(root.join("Wiki/a.md"), "# Alpha\noutside\n").unwrap();
    app.send(update(1, "Wiki/a.md", &hash_of(&v), "# Alpha\nmine\n"));
    let v = app.written(1).await;
    assert_eq!(
        refusal(&v.vault_write),
        (
            "hash_mismatch",
            "'Wiki/a.md' was changed somewhere else; load the latest version first"
        )
    );
    assert_eq!(v.vault_note, Panel::Queued);
    let v = app.noted_vault("Wiki/a.md").await;
    assert_eq!(done(&v.vault_note).1["content"], "# Alpha\noutside\n");
    assert_eq!(disk(&root, "Wiki/a.md"), "# Alpha\noutside\n");
    app.send(update(2, "Wiki/a.md", &hash_of(&v), "# Alpha\nmine\n"));
    let v = app.written(2).await;
    done(&v.vault_write);
    assert_eq!(disk(&root, "Wiki/a.md"), "# Alpha\nmine\n");
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_write_keeps_nothing_hidden() {
    let fx = Fixture::new("write-lost");
    let root = fx.vault("empty", "notes", &[("Wiki/a.md", NOTE)]);
    let mut app = fx.app(Some("empty"));
    let v = app.editing("Wiki/a.md").await;
    let new = "y".repeat(200_000);
    app.send(Cmd::Timeout(Duration::from_millis(1)));
    app.send(update(1, "Wiki/a.md", &hash_of(&v), &new));
    app.until("sent", |v| {
        !matches!(v.vault_write, Panel::Idle | Panel::Queued)
    })
    .await;
    app.send(Cmd::Timeout(Duration::from_secs(30)));
    let v = match app.seen.last() {
        Some(v) if !waiting(&v.vault_write) => v.clone(),
        _ => app.written(1).await,
    };
    // Whatever happened, what it may have changed is asked for again.
    assert!(
        matches!(
            v.vault_write,
            Panel::Done { .. } | Panel::TimedOut | Panel::Failed { .. }
        ),
        "{:?}",
        v.vault_write
    );
    assert_eq!(v.vault_note, Panel::Queued);
    if !matches!(v.vault_write, Panel::Done { .. }) {
        assert!(waiting(&v.vault_status));
        assert!(waiting(&v.vault_tree[2]));
    }
    app.settled().await;
    app.send(Cmd::Reload);
    let v = app.settled().await;
    let text = disk(&root, "Wiki/a.md");
    assert!(text == NOTE || text == new, "a torn file");
    assert_eq!(done(&v.vault_note).1["content"], text.as_str());
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_write_ends_when_the_folder_is_reopened() {
    let fx = Fixture::new("write-reopen");
    fx.vault("empty", "notes", &[]);
    let mut app = fx.app(Some("empty"));
    app.vault().await;
    app.send(create(1, "new", NOTE));
    app.send(Cmd::Retry);
    let v = app.written(1).await;
    assert_eq!(v.vault_write, Panel::Cancelled);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_first_vault_is_created_from_the_app() {
    let fx = Fixture::new("write-init");
    std::fs::create_dir_all(fx.path("full")).unwrap();
    std::fs::write(fx.path("full/x.bin"), "x").unwrap();
    std::fs::create_dir_all(fx.path("notes")).unwrap();
    let mut app = fx.app(Some("empty"));
    app.vault().await;
    app.send(Cmd::VaultInit {
        id: 1,
        path: fx.path("full"),
    });
    let v = app.written(1).await;
    assert_eq!(
        refusal(&v.vault_write),
        (
            "not_a_folder",
            "choose an empty folder or one with only Markdown notes; found: x.bin"
        )
    );
    assert_eq!(v.vault_status, Panel::Queued);
    assert_eq!(v.vault_list, Panel::Queued);
    app.settled().await;
    app.send(Cmd::VaultInit {
        id: 2,
        path: fx.path("notes"),
    });
    let v = app.written(2).await;
    done(&v.vault_write);
    let v = app.settled().await;
    assert_eq!(done(&v.vault_status).1["notes"]["Wiki"], 0);
    assert!(paths(&v.vault_list).is_empty());
    assert!(fx.path("notes/Wiki").is_dir());
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_created_note_does_not_take_over_a_new_place() {
    let fx = Fixture::new("write-moved");
    let root = fx.vault("empty", "notes", &[]);
    let mut app = fx.app(Some("empty"));
    app.vault().await;
    app.send(create(1, "new", NOTE));
    app.send(Cmd::VaultZone(Some("Wiki".into())));
    let v = app.written(1).await;
    done(&v.vault_write);
    assert_eq!(v.vault_path, None);
    assert_eq!(disk(&root, "Scratch/new.md"), NOTE);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_write_without_a_data_folder_is_answered() {
    let fx = Fixture::new("write-unready");
    let mut app = fx.app(Some("nowhere"));
    app.until("unavailable", |v| {
        matches!(v.folder, FolderState::Unavailable { .. })
    })
    .await;
    app.send(create(1, "new", NOTE));
    let v = app.written(1).await;
    assert_eq!(refusal(&v.vault_write).0, "not_ready");
    app.send(Cmd::VaultInit {
        id: 2,
        path: fx.path("notes"),
    });
    let v = app.written(2).await;
    assert_eq!(refusal(&v.vault_write).0, "not_ready");
    assert!(!fx.path("nowhere").exists());
    app.stop().await;
}

fn move_note(id: u64, path: &str, hash: &str, to: &str) -> Cmd {
    Cmd::VaultWrite {
        id,
        note: NoteWrite::Move {
            path: path.into(),
            expected_hash: hash.into(),
            to: to.into(),
        },
    }
}

/// The actions of the history on screen, newest first.
fn actions(v: &View) -> Vec<String> {
    done(&v.vault_history).1["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["action"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_of_unseen_text_is_refused() {
    let fx = Fixture::new("move-unseen");
    let root = fx.vault(
        "empty",
        "notes",
        &[("Wiki/a.md", NOTE), ("Wiki/b.md", NOTE)],
    );
    let mut app = fx.app(Some("empty"));
    let v = app.editing("Wiki/a.md").await;
    // The two notes hold the same text, so this hash would pass the core.
    app.send(move_note(1, "Wiki/b.md", &hash_of(&v), "Scratch"));
    assert_eq!(
        refusal(&app.written(1).await.vault_write).0,
        "not_on_screen"
    );
    // A hash other than that of the text shown.
    app.send(move_note(2, "Wiki/a.md", "0", "Scratch"));
    assert_eq!(
        refusal(&app.written(2).await.vault_write).0,
        "not_on_screen"
    );
    app.send(Cmd::Reload);
    app.settled().await;
    assert_eq!(disk(&root, "Wiki/a.md"), NOTE);
    assert_eq!(disk(&root, "Wiki/b.md"), NOTE);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn back_and_tabs_follow_a_moved_note() {
    let fx = Fixture::new("move-places");
    fx.vault("empty", "notes", &[("Wiki/a.md", NOTE)]);
    let mut app = fx.app(Some("empty"));
    let v = app.editing("Wiki/a.md").await;
    app.send(Cmd::NewTabAt(Place::Vault {
        from: VaultRef::Wiki,
        list: done(&v.vault_tree[2]).0,
        index: 0,
        path: 0,
    }));
    app.noted_vault("Wiki/a.md").await;
    // Back in the first tab, the note is left and opened again.
    app.send(Cmd::TabSelect(0));
    app.noted_vault("Wiki/a.md").await;
    app.send(Cmd::VaultZone(None));
    let v = app.settled().await;
    app.send(open_vault(VaultRef::Row, done(&v.vault_list).0, 0, 0));
    let v = app.noted_vault("Wiki/a.md").await;
    app.send(move_note(1, "Wiki/a.md", &hash_of(&v), "Scratch"));
    done(&app.written(1).await.vault_write);
    let v = app.noted_vault("Scratch/a.md").await;
    assert_eq!(v.tabs[1].label.as_deref(), Some("a"));
    app.send(Cmd::Back);
    app.until("list", |v| v.vault_path.is_none()).await;
    app.send(Cmd::Back);
    let v = app.noted_vault("Scratch/a.md").await;
    assert_eq!(done(&v.vault_note).1["content"], NOTE);
    app.send(Cmd::TabSelect(1));
    let v = app
        .until("the other tab", |v| {
            v.active == 1 && answered(&v.vault_note)
        })
        .await;
    assert_eq!(v.vault_path.as_deref(), Some("Scratch/a.md"));
    assert_eq!(done(&v.vault_note).1["content"], NOTE);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_moved_note_is_in_its_new_zone() {
    let fx = Fixture::new("move-zone");
    let root = fx.vault("empty", "notes", &[("Wiki/a.md", NOTE)]);
    let mut app = fx.app(Some("empty"));
    let v = app.editing("Wiki/a.md").await;
    app.send(move_note(1, "Wiki/a.md", &hash_of(&v), "Scratch"));
    let v = app.written(1).await;
    assert_eq!(done(&v.vault_write).1["path"], "Scratch/a.md");
    assert_eq!(v.vault_path.as_deref(), Some("Scratch/a.md"));
    assert_eq!(v.vault_list, Panel::Idle);
    for panel in [
        &v.vault_status,
        &v.vault_note,
        &v.vault_tree[0],
        &v.vault_tree[2],
    ] {
        assert!(waiting(panel), "{panel:?}");
    }
    let v = app.settled().await;
    assert_eq!(paths(&v.vault_tree[0]), ["Scratch/a.md"]);
    assert!(paths(&v.vault_tree[2]).is_empty());
    assert_eq!(done(&v.vault_status).1["notes"]["Scratch"], 1);
    assert_eq!(done(&v.vault_status).1["notes"]["Wiki"], 0);
    assert_eq!(done(&v.vault_links).1["path"], "Scratch/a.md");
    assert_eq!(done(&v.vault_history).1["path"], "Scratch/a.md");
    assert_eq!(disk(&root, "Scratch/a.md"), NOTE);
    assert!(!root.join("Wiki/a.md").exists());
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_move_can_be_fixed_and_repeated() {
    let fx = Fixture::new("move-refused");
    let root = fx.vault("empty", "notes", &[("Scratch/a.md", "body\n")]);
    let mut app = fx.app(Some("empty"));
    let v = app.editing("Scratch/a.md").await;
    app.send(move_note(1, "Scratch/a.md", &hash_of(&v), "Workspace"));
    let v = app.written(1).await;
    assert_eq!(
        refusal(&v.vault_write),
        (
            "requirement_unmet",
            "'Scratch/a.md' cannot move to Workspace yet: add a title line (# Title); add a project (projects: name)"
        )
    );
    assert_eq!(v.vault_note, Panel::Queued);
    let v = app.settled().await;
    let fixed = "---\nprojects: p\n---\n\n# Alpha\n";
    app.send(update(2, "Scratch/a.md", &hash_of(&v), fixed));
    app.written(2).await;
    let v = app.settled().await;
    app.send(move_note(3, "Scratch/a.md", &hash_of(&v), "Workspace"));
    done(&app.written(3).await.vault_write);
    assert_eq!(disk(&root, "Workspace/a.md"), fixed);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_onto_a_taken_name_changes_nothing() {
    let fx = Fixture::new("move-taken");
    let root = fx.vault(
        "empty",
        "notes",
        &[("Wiki/a.md", NOTE), ("Scratch/a.md", "other\n")],
    );
    let mut app = fx.app(Some("empty"));
    let v = app.editing("Wiki/a.md").await;
    app.send(move_note(1, "Wiki/a.md", &hash_of(&v), "Scratch"));
    let v = app.written(1).await;
    assert_eq!(refusal(&v.vault_write).0, "target_exists");
    let v = app.settled().await;
    assert_eq!(v.vault_path.as_deref(), Some("Wiki/a.md"));
    assert_eq!(done(&v.vault_note).1["content"], NOTE);
    assert_eq!(disk(&root, "Wiki/a.md"), NOTE);
    assert_eq!(disk(&root, "Scratch/a.md"), "other\n");
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn history_is_shown_for_the_open_note() {
    let fx = Fixture::new("move-history");
    fx.vault("empty", "notes", &[("Wiki/old.md", NOTE)]);
    let mut app = fx.app(Some("empty"));
    app.vault().await;
    app.send(create(1, "new", NOTE));
    app.written(1).await;
    let v = app.settled().await;
    assert_eq!(actions(&v), ["create"]);
    assert_eq!(done(&v.vault_history).1["entries"][0]["writer"], "ui");

    app.send(update(2, "Scratch/new.md", &hash_of(&v), "# Alpha\nmore\n"));
    app.written(2).await;
    let v = app.settled().await;
    assert_eq!(actions(&v), ["update", "create"]);

    app.send(move_note(3, "Scratch/new.md", &hash_of(&v), "Wiki"));
    app.written(3).await;
    let v = app.settled().await;
    // Scratch to Wiki is refused; the history stands as it was.
    assert_eq!(actions(&v), ["update", "create"]);
    app.send(update(
        4,
        "Scratch/new.md",
        &hash_of(&v),
        "---\nprojects: p\n---\n\n# Alpha\n",
    ));
    app.written(4).await;
    let v = app.settled().await;
    app.send(move_note(5, "Scratch/new.md", &hash_of(&v), "Workspace"));
    app.written(5).await;
    let v = app.settled().await;
    assert_eq!(actions(&v)[0], "move");
    let entry = &done(&v.vault_history).1["entries"][0];
    assert_eq!(entry["from_path"], "Scratch/new.md");

    app.send(Cmd::VaultZone(None));
    let v = app.settled().await;
    assert_eq!(v.vault_history, Panel::Idle);
    let index = paths(&v.vault_list)
        .iter()
        .position(|p| p == "Wiki/old.md")
        .unwrap();
    app.send(open_vault(VaultRef::Row, done(&v.vault_list).0, index, 0));
    let v = app.noted_vault("Wiki/old.md").await;
    assert!(actions(&v).is_empty());
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_move_ends_on_the_note_wherever_it_is() {
    let fx = Fixture::new("move-lost");
    let root = fx.vault("empty", "notes", &[("Wiki/a.md", NOTE)]);
    let mut app = fx.app(Some("empty"));
    let v = app.editing("Wiki/a.md").await;
    app.send(Cmd::Timeout(Duration::from_millis(1)));
    app.send(move_note(1, "Wiki/a.md", &hash_of(&v), "Scratch"));
    app.until("sent", |v| {
        !matches!(v.vault_write, Panel::Idle | Panel::Queued)
    })
    .await;
    app.send(Cmd::Timeout(Duration::from_secs(30)));
    // Whichever way it went, the note on screen is the one on disk.
    let v = app
        .until("the note where it is", |v| {
            let path = v.vault_path.clone().unwrap_or_default();
            root.join(&path).exists()
                && matches!(v.vault_note, Panel::Done { .. })
                && !waiting(&v.vault_write)
        })
        .await;
    assert_eq!(done(&v.vault_note).1["content"], NOTE);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_write_given_up_on_is_not_cut_off() {
    let fx = Fixture::new("move-given-up");
    let root = fx.vault("empty", "notes", &[("Wiki/a.md", NOTE)]);
    let mut app = fx.app(Some("empty"));
    let v = app.editing("Wiki/a.md").await;
    // Due as soon as it is sent: a core killed at the deadline has not made the move.
    app.send(Cmd::Timeout(Duration::ZERO));
    app.send(move_note(1, "Wiki/a.md", &hash_of(&v), "Scratch"));
    app.until("sent", |v| {
        !matches!(v.vault_write, Panel::Idle | Panel::Queued)
    })
    .await;
    app.send(Cmd::Timeout(Duration::from_secs(30)));
    let v = app
        .until("the note read again", |v| {
            answered(&v.vault_note) && !waiting(&v.vault_write)
        })
        .await;
    assert_eq!(v.vault_path.as_deref(), Some("Scratch/a.md"));
    assert_eq!(done(&v.vault_note).1["content"], NOTE);
    assert!(!root.join("Wiki/a.md").exists());
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_move_does_not_follow_to_another_page() {
    let fx = Fixture::new("move-left");
    fx.vault("empty", "notes", &[("Scratch/a.md", "body\n")]);
    let mut app = fx.app(Some("empty"));
    let v = app.editing("Scratch/a.md").await;
    app.send(move_note(1, "Scratch/a.md", &hash_of(&v), "Workspace"));
    app.send(Cmd::VaultZone(None));
    let v = app
        .until("the list, the write over", |v| {
            v.vault_write_id == 1 && v.vault_path.is_none() && !waiting(&v.vault_write)
        })
        .await;
    assert_eq!(v.vault_write, Panel::Idle);
    app.stop().await;
}

/// The rollup depth the core says the map on screen was grouped at.
fn grouped_at(panel: &Panel) -> u64 {
    done(panel).1["grouping"]["depth"].as_u64().expect("depth")
}

impl App {
    async fn mapped_at(&mut self, depth: u64) -> View {
        self.until(&format!("a map at depth {depth}"), |v| {
            matches!(&v.map, Panel::Done { data: Some(d), .. } if d["grouping"]["depth"] == depth)
        })
        .await
    }

    /// The window on project `one`, its status and map answered.
    async fn on_one(fx: &Fixture) -> (App, View) {
        let mut app = fx.app(Some("home"));
        app.until("ready", |v| v.folder == FolderState::Ready).await;
        app.send(Cmd::Select("one".into()));
        let v = app.loaded("one").await;
        (app, v)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_map_is_asked_at_depth_4_by_default() {
    let fx = Fixture::new("depth-default");
    let (app, v) = App::on_one(&fx).await;
    assert_eq!((v.depth, grouped_at(&v.map)), (4, 4));
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_depth_asks_for_the_map_again() {
    let fx = Fixture::new("depth-new");
    let (mut app, _) = App::on_one(&fx).await;
    app.send(Cmd::SetDepth { depth: 1 });
    let v = app.mapped_at(1).await;
    assert_eq!(v.depth, 1);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_depth_outside_1_to_4_or_unchanged_does_nothing() {
    let fx = Fixture::new("depth-ignored");
    let mut app = fx.app(Some("home"));
    app.until("ready", |v| v.folder == FolderState::Ready).await;
    // Without a project there is no map to ask for.
    app.send(Cmd::SetDepth { depth: 2 });
    app.quiet().await;
    app.send(Cmd::Select("one".into()));
    assert_eq!(app.loaded("one").await.depth, 4);
    for depth in [0, 5, 4] {
        app.send(Cmd::SetDepth { depth });
        app.quiet().await;
    }
    app.send(Cmd::SetDepth { depth: 3 });
    app.mapped_at(3).await;
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn two_depth_changes_show_only_the_last() {
    let fx = Fixture::new("depth-twice");
    let (mut app, _) = App::on_one(&fx).await;
    // Git is slow, so the map of depth 2 is still on its way when 3 is chosen.
    fx.hold(1500);
    app.send(Cmd::SetDepth { depth: 2 });
    app.until("the map of depth 2 on its way", |v| {
        v.depth == 2 && v.map == Panel::Loading
    })
    .await;
    app.send(Cmd::SetDepth { depth: 3 });
    let v = app.mapped_at(3).await;
    assert_eq!(v.depth, 3);
    // No snapshot pairs a depth with the map of another one.
    for view in &app.seen {
        if matches!(view.map, Panel::Done { .. }) {
            assert_eq!(grouped_at(&view.map), u64::from(view.depth), "{view:?}");
        }
    }
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn each_project_keeps_the_depth_chosen_for_it() {
    let fx = Fixture::new("depth-switch");
    let (mut app, _) = App::on_one(&fx).await;
    app.send(Cmd::SetDepth { depth: 2 });
    app.mapped_at(2).await;
    app.send(Cmd::Select("two".into()));
    let v = app.loaded("two").await;
    assert_eq!((v.depth, grouped_at(&v.map)), (4, 4));
    app.send(Cmd::Select("one".into()));
    let v = app.loaded("one").await;
    assert_eq!((v.depth, grouped_at(&v.map)), (2, 2));
    // Another data folder forgets the depths.
    app.send(Cmd::Folder(Ok(Some(fx.path("other")))));
    let v = app
        .until("the other folder", |v| {
            v.folder == FolderState::Ready && v.repos.iter().any(|r| r.name == "three")
        })
        .await;
    assert_eq!(v.depth, 4);
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_map_with_cut_folders_opens_at_depth_2() {
    let fx = Fixture::new("depth-cut");
    // More folders at depth 4 than the core lists, and one folder at depth 2.
    for n in 0..60 {
        let dir = fx.path(&format!("one/p/q/d{n:02}"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("x.rs"), "fn x() {}\n").unwrap();
    }
    fx.commit("one");
    fx.riltra("home", &["index", "--repo", "one"]);
    let (mut app, v) = App::on_one(&fx).await;
    assert_eq!((v.depth, grouped_at(&v.map)), (2, 2));
    app.send(Cmd::Reload);
    app.until("the reload asked", |v| v.map == Panel::Queued)
        .await;
    let v = app.mapped_at(2).await;
    assert_eq!(v.depth, 2);
    // No snapshot shows a map of another depth than the one it names: the cut map never
    // reaches the window.
    for view in &app.seen {
        for panel in [Some(&view.map), view.last_map.as_ref()]
            .into_iter()
            .flatten()
        {
            if matches!(panel, Panel::Done { .. }) {
                assert_eq!(grouped_at(panel), u64::from(view.depth), "{view:?}");
            }
        }
    }
    // By hand, depth 4 is shown as the core cuts it, and kept.
    app.send(Cmd::SetDepth { depth: 4 });
    let v = app.mapped_at(4).await;
    assert!(done(&v.map).1["omissions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|o| o["section"] == "areas" && o["reason"] == "item_limit"));
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_tab_of_the_same_project_keeps_the_depth() {
    let fx = Fixture::new("depth-tab");
    let (mut app, _) = App::on_one(&fx).await;
    app.send(Cmd::SetDepth { depth: 2 });
    app.mapped_at(2).await;
    app.send(Cmd::TabNew(Screen::Overview));
    let v = app
        .until("the new tab's map", |v| {
            v.active == 1 && matches!(v.map, Panel::Done { .. })
        })
        .await;
    assert_eq!((v.depth, grouped_at(&v.map)), (2, 2));
    app.send(Cmd::TabSelect(0));
    let v = app
        .until("the first tab's map", |v| {
            v.active == 0 && matches!(v.map, Panel::Done { .. })
        })
        .await;
    assert_eq!((v.depth, grouped_at(&v.map)), (2, 2));
    app.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_area_the_new_map_lacks_is_no_longer_picked() {
    let fx = Fixture::new("depth-picked");
    // A folder that depth 1 folds into its parent.
    std::fs::create_dir_all(fx.path("one/deep/inner")).unwrap();
    std::fs::write(fx.path("one/deep/inner/x.rs"), "fn x() {}\n").unwrap();
    fx.commit("one");
    fx.riltra("home", &["index", "--repo", "one"]);
    let (mut app, v) = App::on_one(&fx).await;
    let pick = |v: &View, name: &str| {
        let (list, data) = done(&v.map);
        let areas = data["areas"].as_array().unwrap();
        let index = areas.iter().position(|a| a["area"] == name).expect(name);
        Cmd::SelectArea { list, index }
    };

    // A folder the new depth still lists stays picked.
    app.send(pick(&v, "src"));
    app.until("src picked", |v| v.selected_area.is_some()).await;
    app.send(Cmd::SetDepth { depth: 3 });
    let v = app.mapped_at(3).await;
    assert_eq!(v.selected_area.as_deref(), Some("src"));

    app.send(pick(&v, "deep/inner"));
    app.until("inner picked", |v| {
        v.selected_area.as_deref() == Some("deep/inner")
    })
    .await;
    app.send(Cmd::Back);
    app.until("back on src", |v| {
        v.selected_area.as_deref() == Some("src") && matches!(v.map, Panel::Done { .. })
    })
    .await;
    app.send(Cmd::SetDepth { depth: 1 });
    app.mapped_at(1).await;
    app.send(Cmd::Forward);
    let v = app
        .until("forward, the map answered", |v| {
            !v.can_go_forward && matches!(v.map, Panel::Done { .. })
        })
        .await;
    assert_eq!(v.selected_area, None);
    app.stop().await;
}
