// SPDX-License-Identifier: Apache-2.0
//! `riltra vault` through the binary: output contract, the terminal gate and
//! crashes at every write step.

use std::io::Write as _;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::Value;

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct Sandbox {
    base: PathBuf,
}

impl Sandbox {
    fn new(tag: &str) -> Sandbox {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let base =
            std::env::temp_dir().join(format!("riltra-vaultit-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("notes")).unwrap();
        Sandbox { base }
    }

    fn path(&self, name: &str) -> String {
        self.base.join(name).to_string_lossy().into_owned()
    }

    fn file(&self, content: &str) -> String {
        std::fs::write(self.base.join("body.md"), content).unwrap();
        self.path("body.md")
    }

    /// Runs `riltra vault ...`. `typed` is what the user types at the prompt;
    /// with it the debug seam reports a terminal.
    fn run(&self, args: &[&str], typed: Option<&str>, fault: Option<&str>) -> (i32, Value) {
        let mut command = Command::new(env!("CARGO_BIN_EXE_riltra"));
        command
            .arg("vault")
            .args(args)
            .env("RILTRA_HOME", self.base.join("home"))
            .env_remove("RILTRA_VAULT_ASSUME_TTY")
            .env_remove("RILTRA_VAULT_FAULT")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if typed.is_some() {
            command.env("RILTRA_VAULT_ASSUME_TTY", "1");
        }
        if let Some(point) = fault {
            command.env("RILTRA_VAULT_FAULT", point);
        }
        let mut child = command.spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        // The command may exit without reading it.
        let _ = writeln!(stdin, "{}", typed.unwrap_or(""));
        drop(stdin);
        let out = child.wait_with_output().unwrap();
        let text = String::from_utf8(out.stdout).unwrap();
        let value = serde_json::from_str(&text).unwrap_or(Value::Null);
        (out.status.code().unwrap_or(-1), value)
    }

    fn ok(&self, args: &[&str], typed: Option<&str>) -> Value {
        let (code, value) = self.run(args, typed, None);
        assert_eq!(code, 0, "{args:?}: {value}");
        value
    }

    fn refused(&self, args: &[&str], typed: Option<&str>, exit: i32, code: &str) -> Value {
        let (got, value) = self.run(args, typed, None);
        assert_eq!(
            (got, value["error"]["code"].as_str()),
            (exit, Some(code)),
            "{args:?}: {value}"
        );
        value
    }

    fn init(tag: &str) -> Sandbox {
        let s = Sandbox::new(tag);
        let folder = s.path("notes");
        s.ok(&["init", "--path", &folder], Some(&folder));
        s
    }

    fn create(&self, zone: &str, name: &str, content: &str, typed: Option<&str>) -> Value {
        let file = self.file(content);
        self.ok(
            &["create", "--zone", zone, "--name", name, "--file", &file],
            typed,
        )
    }

    fn read(&self, path: &str) -> Value {
        self.ok(&["read", path], None)
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

#[test]
fn gated_commands_refuse_a_pipe_and_a_wrong_confirmation() {
    let s = Sandbox::new("gate");
    let folder = s.path("notes");
    let init = ["init", "--path", folder.as_str()];
    s.refused(&init, None, 2, "non_interactive");
    s.refused(&init, Some("yes"), 2, "non_interactive");
    assert!(!s.base.join("notes").join("Scratch").exists());
    s.ok(&init, Some(&folder));

    let file = s.file("x");
    let wiki = [
        "create",
        "--zone",
        "Wiki",
        "--name",
        "w",
        "--file",
        file.as_str(),
    ];
    s.refused(&wiki, None, 2, "non_interactive");
    s.refused(&wiki, Some("w"), 2, "non_interactive");
    let made = s.ok(&wiki, Some("Wiki/w.md"));
    let hash = made["hash"].as_str().unwrap();
    let update = [
        "update",
        "Wiki/w.md",
        "--expected-hash",
        hash,
        "--file",
        file.as_str(),
    ];
    s.refused(&update, None, 2, "non_interactive");
    for args in [
        vec!["move", "Wiki/w.md", "--to", "Scratch"],
        vec!["delete", "Wiki/w.md"],
    ] {
        s.refused(&args, None, 2, "non_interactive");
    }
    let out = s.path("backup");
    s.refused(&["backup", "--out", &out], None, 2, "non_interactive");
    let target = s.path("restored");
    s.refused(
        &["restore", "--from", &out, "--path", &target],
        None,
        2,
        "non_interactive",
    );
    assert!(!s.base.join("backup").exists() && !s.base.join("restored").exists());
}

#[test]
fn reads_without_a_vault_create_nothing() {
    let s = Sandbox::new("novault");
    for args in [
        vec!["status"],
        vec!["list"],
        vec!["read", "Wiki/a.md"],
        vec!["search", "a"],
        vec!["links", "Wiki/a.md"],
        vec!["backlinks", "Wiki/a.md"],
    ] {
        s.refused(&args, None, 3, "vault_missing");
    }
    assert!(!s.base.join("home").join("vault.json").exists());
    assert!(!s.base.join("home").join("vault").exists());
}

#[test]
fn write_read_list_search_and_links() {
    let s = Sandbox::init("cycle");
    let piped = s.create(
        "Scratch",
        "idea",
        "---\nprojects: pilot\n---\nSee [[Index]].\n",
        None,
    );
    assert_eq!(piped["path"], "Scratch/idea.md");
    s.create("Wiki", "Index", "# Index\n", Some("Wiki/Index.md"));

    let note = s.read("Scratch/idea.md");
    assert_eq!(note["origin"], "unknown");
    assert_eq!(note["writer"], "cli-pipe");
    assert_eq!(note["zone"], "Scratch");
    assert_eq!(note["title"], "idea");
    assert_eq!(note["changed_outside"], false);
    assert!(note["content"]
        .as_str()
        .unwrap()
        .ends_with("See [[Index]].\n"));
    let index = s.read("Wiki/Index.md");
    assert_eq!(
        (&index["origin"], &index["writer"]),
        (&"human".into(), &"cli-tty".into())
    );

    let list = s.ok(&["list", "--project", "pilot"], None);
    assert_eq!(list["notes"].as_array().unwrap().len(), 1);
    assert_eq!(list["complete"], true);
    assert_eq!(
        s.ok(&["list", "--zone", "Wiki"], None)["notes"][0]["path"],
        "Wiki/Index.md"
    );
    assert_eq!(
        s.ok(&["search", "index"], None)["notes"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let links = s.ok(&["links", "Scratch/idea.md"], None);
    assert_eq!(links["links"][0]["status"], "resolved");
    assert_eq!(links["links"][0]["paths"][0], "Wiki/Index.md");
    let back = s.ok(&["backlinks", "Wiki/Index.md"], None);
    assert_eq!(back["backlinks"][0], "Scratch/idea.md");

    std::fs::write(
        s.base.join("notes/Wiki/Index.md"),
        "---\norigin: human\n---\nhand\n",
    )
    .unwrap();
    let edited = s.read("Wiki/Index.md");
    assert_eq!(edited["origin"], "unknown");
    assert_eq!(edited["changed_outside"], true);
    assert_eq!(edited["origin_mismatch"], true);
    assert_eq!(edited["writer"], Value::Null);
    let status = s.ok(&["status"], None);
    assert_eq!(status["notes"]["Scratch"], 1);
    assert_eq!(status["conflicts"].as_array().unwrap().len(), 0);
    s.refused(&["read", "Wiki/none.md"], None, 2, "not_found");
    s.refused(&["read", "../x.md"], None, 2, "path_outside_vault");
}

#[test]
fn promotion_backup_and_restore() {
    let s = Sandbox::init("promote");
    s.create("Scratch", "a", "text\n", None);
    let move_args = ["move", "Scratch/a.md", "--to", "Workspace"];
    let refused = s.refused(&move_args, Some("Scratch/a.md"), 2, "requirement_unmet");
    assert_eq!(
        refused["error"]["items"],
        serde_json::json!(["title", "project"])
    );

    s.create("Scratch", "b", "---\nprojects: p\n---\n# B\n", None);
    let moved = s.ok(
        &["move", "Scratch/b.md", "--to", "Workspace"],
        Some("Scratch/b.md"),
    );
    assert_eq!(moved["path"], "Workspace/b.md");
    s.ok(&["delete", "Workspace/b.md"], Some("Workspace/b.md"));

    let out = s.path("backup");
    let report = s.ok(&["backup", "--out", &out], Some(&out));
    assert_eq!(report["matched"], 2);
    assert_eq!(s.ok(&["verify", "--from", &out], None), report);
    let target = s.path("restored");
    let restore = ["restore", "--from", out.as_str(), "--path", target.as_str()];
    s.refused(&restore, Some(&target), 2, "exists");
}

/// The note's content and origin as a reader sees them, `None` when absent.
fn seen(s: &Sandbox, path: &str) -> Option<(String, String)> {
    let (code, value) = s.run(&["read", path], None, None);
    (code == 0).then(|| {
        (
            value["content"].as_str().unwrap().to_string(),
            value["origin"].as_str().unwrap().to_string(),
        )
    })
}

#[test]
fn a_crash_at_any_write_step_keeps_origin_true() {
    for point in ["after-temp", "after-pending", "after-rename"] {
        let s = Sandbox::init(&format!("crash-{point}"));
        let renamed = point == "after-rename";
        let file = s.file("new\n");
        let args = [
            "create",
            "--zone",
            "Scratch",
            "--name",
            "c",
            "--file",
            file.as_str(),
        ];
        let (code, _) = s.run(&args, Some(""), Some(point));
        assert_ne!(code, 0, "{point}: the fault must fire");
        let expected = renamed.then(|| ("new\n".to_string(), "human".to_string()));
        assert_eq!(seen(&s, "Scratch/c.md"), expected, "create {point}");

        let made = s.create("Scratch", "u", "old\n", None);
        let hash = made["hash"].as_str().unwrap();
        let file = s.file("new\n");
        let args = [
            "update",
            "Scratch/u.md",
            "--expected-hash",
            hash,
            "--file",
            file.as_str(),
        ];
        let (code, _) = s.run(&args, Some(""), Some(point));
        assert_ne!(code, 0, "{point}: the fault must fire");
        let (content, origin) = if renamed {
            ("new\n", "human")
        } else {
            ("old\n", "unknown")
        };
        let expected = Some((content.to_string(), origin.to_string()));
        assert_eq!(seen(&s, "Scratch/u.md"), expected, "update {point}");

        // The next write settles what was pending.
        s.create("Scratch", "next", "n", None);
        assert_eq!(
            seen(&s, "Scratch/u.md").map(|x| x.1),
            Some(origin.to_string())
        );
        assert_eq!(s.ok(&["status"], None)["conflicts"], serde_json::json!([]));
    }
}

#[test]
fn a_crash_during_a_move_never_claims_a_promotion() {
    for point in ["after-pending", "after-rename"] {
        let s = Sandbox::init(&format!("move-{point}"));
        s.create("Scratch", "m", "---\nprojects: p\n---\n# M\n", None);
        let args = ["move", "Scratch/m.md", "--to", "Workspace"];
        let (code, _) = s.run(&args, Some("Scratch/m.md"), Some(point));
        assert_ne!(code, 0, "{point}: the fault must fire");
        let renamed = point == "after-rename";
        assert_eq!(seen(&s, "Workspace/m.md").is_some(), renamed, "{point}");
        assert_eq!(seen(&s, "Scratch/m.md").is_some(), !renamed, "{point}");
        s.create("Scratch", "next", "n", None);
        let path = if renamed {
            "Workspace/m.md"
        } else {
            "Scratch/m.md"
        };
        let note = s.read(path);
        assert_eq!(note["moved_outside"], false, "{point}");
        assert_eq!(note["changed_outside"], false, "{point}");
    }
}
