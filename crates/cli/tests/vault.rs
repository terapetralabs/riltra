// SPDX-License-Identifier: Apache-2.0
//! `riltra vault` through the binary: output contract, the terminal gate and
//! crashes at every write step.

use std::io::{BufRead as _, Write as _};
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

/// A minimal MCP stdio client against `riltra mcp`.
struct Mcp {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    stdout: std::io::BufReader<std::process::ChildStdout>,
    next: i64,
}

impl Mcp {
    fn start(s: &Sandbox, flags: &[&str]) -> Mcp {
        let mut child = Command::new(env!("CARGO_BIN_EXE_riltra"))
            .arg("mcp")
            .args(flags)
            .env("RILTRA_HOME", s.base.join("home"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = std::io::BufReader::new(child.stdout.take().unwrap());
        let mut mcp = Mcp {
            child,
            stdin,
            stdout,
            next: 1,
        };
        mcp.request(
            "initialize",
            serde_json::json!({"protocolVersion": "2025-11-25", "capabilities": {},
                "clientInfo": {"name": "vault-test", "version": "0"}}),
        );
        let ready = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
        writeln!(mcp.stdin, "{ready}").unwrap();
        mcp
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        let line = serde_json::json!({"jsonrpc": "2.0", "id": id, "method": method,
            "params": params});
        writeln!(self.stdin, "{line}").unwrap();
        self.stdin.flush().unwrap();
        let mut answer = String::new();
        self.stdout.read_line(&mut answer).unwrap();
        let value: Value = serde_json::from_str(&answer).unwrap();
        assert_eq!(value["id"], id, "{value}");
        value
    }

    fn tools(&mut self) -> Vec<String> {
        let v = self.request("tools/list", serde_json::json!({}));
        v["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect()
    }

    /// The whole response: a protocol error has `error`, a refusal has
    /// `result.isError`.
    fn call(&mut self, name: &str, arguments: Value) -> Value {
        self.request(
            "tools/call",
            serde_json::json!({"name": name, "arguments": arguments}),
        )
    }

    fn refusal(&mut self, name: &str, arguments: Value) -> String {
        let v = self.call(name, arguments);
        assert_eq!(v["result"]["isError"], true, "{v}");
        v["result"]["structuredContent"]["kind"]
            .as_str()
            .unwrap()
            .to_string()
    }

    fn text(&mut self, name: &str, arguments: Value) -> String {
        let v = self.call(name, arguments);
        assert_ne!(v["result"]["isError"], true, "{v}");
        v["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string()
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

const READS: [&str; 6] = [
    "riltra_note_history",
    "riltra_note_links",
    "riltra_note_list",
    "riltra_note_read",
    "riltra_note_search",
    "riltra_vault_status",
];
const WRITES: [&str; 2] = ["riltra_note_create", "riltra_note_update"];

fn listed(tools: &[String], names: &[&str]) -> usize {
    names
        .iter()
        .filter(|n| tools.iter().any(|t| t == *n))
        .count()
}

#[test]
fn write_tools_are_listed_and_callable_only_with_the_flag() {
    let s = Sandbox::init("mcp-list");
    let mut default = Mcp::start(&s, &[]);
    let core = default.tools();
    assert_eq!(core.len(), 9, "the default list is unchanged: {core:?}");
    assert_eq!(listed(&core, &READS) + listed(&core, &WRITES), 0);

    let mut all = Mcp::start(&s, &["--all-tools"]);
    let tools = all.tools();
    assert_eq!((listed(&tools, &READS), listed(&tools, &WRITES)), (6, 0));
    let note = serde_json::json!({"name": "n", "content": "x"});
    assert_eq!(
        all.refusal("riltra_note_create", note.clone()),
        "write_disabled"
    );
    assert_eq!(
        all.refusal(
            "riltra_note_update",
            serde_json::json!({"path": "Scratch/n.md", "expected_hash": "0", "content": "x"}),
        ),
        "write_disabled"
    );
    assert!(!s.base.join("notes/Scratch/n.md").exists());

    let mut writing = Mcp::start(&s, &["--all-tools", "--vault-write"]);
    let tools = writing.tools();
    assert_eq!((listed(&tools, &READS), listed(&tools, &WRITES)), (6, 2));
    let mut only_writes = Mcp::start(&s, &["--vault-write"]);
    let tools = only_writes.tools();
    assert_eq!((listed(&tools, &READS), listed(&tools, &WRITES)), (6, 2));
    assert_eq!(tools.len(), 17, "{tools:?}");

    // Health names the same tools that tools/list offers.
    for (mcp, writes) in [(&mut all, 0), (&mut writing, 2)] {
        let health = mcp.text("riltra_health", serde_json::json!({}));
        let health: Value = serde_json::from_str(&health).unwrap();
        let tools: Vec<String> =
            serde_json::from_value(health["capabilities"]["tools"].clone()).unwrap();
        assert_eq!(tools.len(), 28 + writes, "{tools:?}");
        assert_eq!(
            (listed(&tools, &READS), listed(&tools, &WRITES)),
            (6, writes)
        );
    }

    for extra in ["writer", "zone"] {
        let mut arguments = note.clone();
        arguments[extra] = "Wiki".into();
        let v = writing.call("riltra_note_create", arguments);
        let refused = v["error"].is_object() || v["result"]["isError"] == true;
        assert!(refused, "{extra}: {v}");
    }
    assert!(!s.base.join("notes/Scratch/n.md").exists());
}

#[test]
fn agent_writes_in_scratch_and_reads_match_the_cli() {
    let s = Sandbox::init("mcp-write");
    let mut mcp = Mcp::start(&s, &["--vault-write"]);
    let made: Value = serde_json::from_str(&mcp.text(
        "riltra_note_create",
        serde_json::json!({"name": "a", "content": "see [[a]]\n"}),
    ))
    .unwrap();
    assert_eq!(made["path"], "Scratch/a.md");
    let update = serde_json::json!({"path": "Scratch/a.md",
        "expected_hash": made["hash"], "content": "again\n"});
    mcp.text("riltra_note_update", update.clone());
    assert_eq!(mcp.refusal("riltra_note_update", update), "hash_mismatch");

    let cli = s.read("Scratch/a.md");
    assert_eq!(
        (&cli["origin"], &cli["writer"]),
        (&"agent".into(), &"mcp-agent".into())
    );
    let read = mcp.text(
        "riltra_note_read",
        serde_json::json!({"path": "Scratch/a.md"}),
    );
    assert_eq!(serde_json::from_str::<Value>(&read).unwrap(), cli);
    let list = mcp.text("riltra_note_list", serde_json::json!({"zone": "Scratch"}));
    assert_eq!(
        serde_json::from_str::<Value>(&list).unwrap(),
        s.ok(&["list", "--zone", "Scratch"], None)
    );
    let found = mcp.text("riltra_note_search", serde_json::json!({"query": "again"}));
    assert_eq!(
        serde_json::from_str::<Value>(&found).unwrap(),
        s.ok(&["search", "again"], None)
    );
    let links = mcp.text(
        "riltra_note_links",
        serde_json::json!({"path": "Scratch/a.md"}),
    );
    let links: Value = serde_json::from_str(&links).unwrap();
    assert_eq!(links["backlinks"], serde_json::json!([]));
    assert_eq!(links["links"], serde_json::json!([]));
    let status = mcp.text("riltra_vault_status", serde_json::json!({}));
    assert_eq!(
        serde_json::from_str::<Value>(&status).unwrap(),
        s.ok(&["status"], None)
    );
    assert_eq!(
        mcp.refusal("riltra_note_read", serde_json::json!({"path": "../x.md"})),
        "path_outside_vault"
    );
}

#[test]
fn mcp_reads_without_a_vault_create_nothing() {
    let s = Sandbox::new("mcp-novault");
    let mut mcp = Mcp::start(&s, &["--vault-write"]);
    assert_eq!(
        mcp.refusal("riltra_vault_status", serde_json::json!({})),
        "vault_missing"
    );
    assert_eq!(
        mcp.refusal("riltra_note_list", serde_json::json!({})),
        "vault_missing"
    );
    let note = serde_json::json!({"name": "n", "content": "x"});
    assert_eq!(mcp.refusal("riltra_note_create", note), "vault_missing");
    assert!(!s.base.join("home").join("vault.json").exists());
    assert!(!s.base.join("home").join("vault").exists());
}

#[test]
fn list_and_search_are_paged_and_say_when_cut() {
    let s = Sandbox::init("page");
    for i in 0..51 {
        let path = s.base.join(format!("notes/Scratch/n{i:02}.md"));
        std::fs::write(path, "needle\n").unwrap();
    }
    let count = |v: &Value| v["notes"].as_array().unwrap().len();
    for command in [vec!["list"], vec!["search", "needle"]] {
        let with = |extra: &[&'static str]| [command.as_slice(), extra].concat();
        let first = s.ok(&with(&[]), None);
        assert_eq!(
            (count(&first), &first["total"]),
            (50, &51.into()),
            "{command:?}"
        );
        assert_eq!(
            (&first["limit"], &first["truncated"]),
            (&50.into(), &true.into())
        );
        let last = s.ok(&with(&["--offset", "50"]), None);
        assert_eq!((count(&last), &last["truncated"]), (1, &false.into()));
        assert_eq!(last["notes"][0]["path"], "Scratch/n50.md");
        let two = s.ok(&with(&["--limit", "2", "--offset", "1"]), None);
        assert_eq!((count(&two), &two["offset"]), (2, &1.into()));
        let past = s.ok(&with(&["--offset", "99"]), None);
        assert_eq!((count(&past), &past["truncated"]), (0, &false.into()));
        for bad in ["0", "1001"] {
            s.refused(&with(&["--limit", bad]), None, 2, "invalid_limit");
        }
    }
    let mut mcp = Mcp::start(&s, &["--all-tools"]);
    for (tool, arguments, cli) in [
        (
            "riltra_note_list",
            serde_json::json!({"limit": 2, "offset": 1}),
            vec!["list", "--limit", "2", "--offset", "1"],
        ),
        (
            "riltra_note_search",
            serde_json::json!({"query": "needle", "limit": 3}),
            vec!["search", "needle", "--limit", "3"],
        ),
    ] {
        let text = mcp.text(tool, arguments);
        assert_eq!(
            serde_json::from_str::<Value>(&text).unwrap(),
            s.ok(&cli, None)
        );
    }
    assert_eq!(
        mcp.refusal("riltra_note_list", serde_json::json!({"limit": 1001})),
        "invalid_limit"
    );
}

#[test]
fn files_outside_the_zones_are_counted_and_capped() {
    let s = Sandbox::init("outside");
    for i in 0..60 {
        let path = s.base.join(format!("notes/root{i:02}.md"));
        std::fs::write(path, "x\n").unwrap();
    }
    let shown = |v: &Value| v["outside_zones"].as_array().unwrap().len();
    for command in [&["list"][..], &["status"]] {
        let v = s.ok(command, None);
        assert_eq!(
            (shown(&v), &v["outside_zones_total"]),
            (50, &60.into()),
            "{command:?}"
        );
    }
    let small = s.ok(&["list", "--limit", "2"], None);
    assert_eq!(
        (shown(&small), &small["outside_zones_total"]),
        (2, &60.into())
    );
}

#[test]
fn status_counts_notes_per_project() {
    let s = Sandbox::init("projects");
    let status = s.ok(&["status"], None);
    assert_eq!(
        (&status["projects"], &status["projects_total"]),
        (&serde_json::json!([]), &0.into())
    );
    for (path, projects) in [
        ("Scratch/a.md", "pilot, semantic, pilot"),
        ("Workspace/b.md", "pilot"),
        ("Wiki/c.md", "Pilot, zeta"),
        ("Wiki/d.md", ""),
        ("root.md", "outside"),
    ] {
        let text = format!("---\nprojects: {projects}\n---\n");
        std::fs::write(s.base.join("notes").join(path), text).unwrap();
    }
    let status = s.ok(&["status"], None);
    // Exact and case-sensitive, like `list --project`; sorted by name.
    assert_eq!(
        status["projects"],
        serde_json::json!([
            {"name": "Pilot", "notes": 1},
            {"name": "pilot", "notes": 2},
            {"name": "semantic", "notes": 1},
            {"name": "zeta", "notes": 1},
        ])
    );
    assert_eq!(status["projects_total"], 4);
    let mut mcp = Mcp::start(&s, &["--all-tools"]);
    let text = mcp.text("riltra_vault_status", serde_json::json!({}));
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), status);
}

#[test]
fn status_caps_the_project_names_and_keeps_the_total() {
    let s = Sandbox::init("project-cap");
    for i in 0..60 {
        let path = s.base.join(format!("notes/Scratch/n{i:02}.md"));
        std::fs::write(path, format!("---\nprojects: p{i:02}\n---\n")).unwrap();
    }
    let status = s.ok(&["status"], None);
    let shown = status["projects"].as_array().unwrap();
    assert_eq!((shown.len(), &status["projects_total"]), (50, &60.into()));
    assert_eq!(shown[49], serde_json::json!({"name": "p49", "notes": 1}));
}

/// The `action` of every history entry, newest first.
fn actions(history: &Value) -> Vec<&str> {
    history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["action"].as_str().unwrap())
        .collect()
}

#[test]
fn history_follows_moves_back_to_create() {
    let s = Sandbox::init("history-moves");
    let made = s.create("Scratch", "a", "---\nprojects: p\n---\n# A\n", None);
    let file = s.file("---\nprojects: p\n---\n# A2\n");
    let hash = made["hash"].as_str().unwrap();
    s.ok(
        &[
            "update",
            "Scratch/a.md",
            "--expected-hash",
            hash,
            "--file",
            &file,
        ],
        None,
    );
    s.ok(
        &["move", "Scratch/a.md", "--to", "Workspace"],
        Some("Scratch/a.md"),
    );

    let h = s.ok(&["history", "Workspace/a.md"], None);
    assert_eq!(actions(&h), ["move", "update", "create"]);
    assert_eq!(h["path"], "Workspace/a.md");
    assert_eq!(h["hash"], s.read("Workspace/a.md")["hash"]);
    assert_eq!(h["latest_matches"], true);
    assert_eq!(h["truncated"], false);
    let moved = &h["entries"][0];
    assert_eq!(moved["from_path"], "Scratch/a.md");
    assert_eq!(moved["path"], "Workspace/a.md");
    assert_eq!(moved["origin"], Value::Null);
    assert_eq!(moved["writer"], "cli-tty");
    assert_eq!(moved["hash"], h["hash"]);
    assert!(moved["at_unix"].as_u64().unwrap() > 0);
    let created = &h["entries"][2];
    assert_eq!(created["from_path"], Value::Null);
    assert_eq!(created["writer"], "cli-pipe");
    assert_eq!(created["origin"], "unknown");
    assert!(created["revision"].as_i64().unwrap() < moved["revision"].as_i64().unwrap());

    let cut = s.ok(&["history", "Workspace/a.md", "--limit", "1"], None);
    assert_eq!(
        (actions(&cut), &cut["truncated"]),
        (vec!["move"], &true.into())
    );
    for bad in ["0", "1001"] {
        s.refused(
            &["history", "Workspace/a.md", "--limit", bad],
            None,
            2,
            "invalid_limit",
        );
    }
    s.refused(&["history", "Scratch/a.md"], None, 2, "not_found");
    s.refused(&["history", "../a.md"], None, 2, "path_outside_vault");

    let mut mcp = Mcp::start(&s, &["--all-tools"]);
    let text = mcp.text(
        "riltra_note_history",
        serde_json::json!({"path": "Workspace/a.md"}),
    );
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), h);
}

#[test]
fn a_reused_name_does_not_inherit_history() {
    let s = Sandbox::init("history-reused");
    s.create("Scratch", "a", "---\nprojects: p\n---\n# A\n", None);
    s.ok(
        &["move", "Scratch/a.md", "--to", "Workspace"],
        Some("Scratch/a.md"),
    );
    s.create("Scratch", "a", "second\n", None);
    let h = s.ok(&["history", "Scratch/a.md"], None);
    assert_eq!(actions(&h), ["create"]);

    s.ok(&["delete", "Scratch/a.md"], Some("Scratch/a.md"));
    std::fs::write(s.base.join("notes/Scratch/a.md"), "by hand\n").unwrap();
    let h = s.ok(&["history", "Scratch/a.md"], None);
    assert_eq!(actions(&h), Vec::<&str>::new());
    assert_eq!(h["latest_matches"], false);
}

#[test]
fn history_says_when_the_text_changed_outside() {
    let s = Sandbox::init("history-outside");
    s.create("Scratch", "a", "one\n", None);
    std::fs::write(s.base.join("notes/Scratch/a.md"), "edited\n").unwrap();
    let h = s.ok(&["history", "Scratch/a.md"], None);
    assert_eq!(actions(&h), ["create"]);
    assert_eq!(h["latest_matches"], false);
}

#[test]
fn history_says_when_older_text_was_restored() {
    let s = Sandbox::init("history-restored");
    let made = s.create("Scratch", "a", "one\n", None);
    let file = s.file("two\n");
    let hash = made["hash"].as_str().unwrap();
    s.ok(
        &[
            "update",
            "Scratch/a.md",
            "--expected-hash",
            hash,
            "--file",
            &file,
        ],
        None,
    );
    std::fs::write(s.base.join("notes/Scratch/a.md"), "one\n").unwrap();
    let h = s.ok(&["history", "Scratch/a.md"], None);
    assert_eq!(actions(&h), ["update", "create"]);
    assert_eq!(h["latest_matches"], false);
}

#[test]
fn history_of_a_note_moved_outside_is_empty_and_not_matching() {
    let s = Sandbox::init("history-moved");
    s.create("Scratch", "a", "one\n", None);
    let notes = s.base.join("notes/Scratch");
    std::fs::rename(notes.join("a.md"), notes.join("b.md")).unwrap();
    let h = s.ok(&["history", "Scratch/b.md"], None);
    assert_eq!(
        (&h["entries"], &h["latest_matches"]),
        (&serde_json::json!([]), &false.into())
    );
}

#[test]
fn history_of_an_unrecorded_note_is_empty() {
    let s = Sandbox::init("history-unrecorded");
    s.create("Scratch", "other", "x\n", None);
    std::fs::write(s.base.join("notes/Wiki/a.md"), "hand\n").unwrap();
    let h = s.ok(&["history", "Wiki/a.md"], None);
    assert_eq!(
        (&h["entries"], &h["latest_matches"], &h["truncated"]),
        (&serde_json::json!([]), &false.into(), &false.into())
    );
}

#[test]
fn history_reads_create_nothing() {
    let s = Sandbox::init("history-read-only");
    std::fs::write(s.base.join("notes/Wiki/a.md"), "hand\n").unwrap();
    let h = s.ok(&["history", "Wiki/a.md"], None);
    assert_eq!(h["entries"], serde_json::json!([]));
    assert!(!s.base.join("home").join("vault").exists());
}

const UI: [&str; 4] = [
    "riltra_ui_note_create",
    "riltra_ui_note_move",
    "riltra_ui_note_update",
    "riltra_ui_vault_init",
];

fn ui_arguments(tool: &str) -> Value {
    match tool {
        "riltra_ui_note_create" => {
            serde_json::json!({"zone": "Scratch", "name": "n", "content": "x"})
        }
        "riltra_ui_note_update" => {
            serde_json::json!({"path": "Scratch/n.md", "expected_hash": "0", "content": "x"})
        }
        "riltra_ui_note_move" => {
            serde_json::json!({"path": "Scratch/n.md", "expected_hash": "0", "to": "Wiki"})
        }
        _ => serde_json::json!({"path": "unused"}),
    }
}

fn health_tools(mcp: &mut Mcp) -> Vec<String> {
    let health: Value =
        serde_json::from_str(&mcp.text("riltra_health", serde_json::json!({}))).unwrap();
    serde_json::from_value(health["capabilities"]["tools"].clone()).unwrap()
}

#[test]
fn ui_tools_need_their_own_flag() {
    let s = Sandbox::init("ui-flag");
    for flags in [&[][..], &["--all-tools"], &["--vault-write"]] {
        let mut mcp = Mcp::start(&s, flags);
        assert_eq!(listed(&mcp.tools(), &UI), 0, "{flags:?}");
        for tool in UI {
            assert_eq!(
                mcp.refusal(tool, ui_arguments(tool)),
                "write_disabled",
                "{flags:?} {tool}"
            );
        }
    }
    assert!(!s.base.join("notes/Scratch/n.md").exists());

    let mut all = Mcp::start(&s, &["--all-tools", "--vault-ui"]);
    let tools = all.tools();
    assert_eq!(
        (listed(&tools, &UI), listed(&tools, &WRITES), tools.len()),
        (4, 0, 32),
        "{tools:?}"
    );
    let health = health_tools(&mut all);
    assert_eq!((listed(&health, &UI), health.len()), (4, 32), "{health:?}");

    let mut alone = Mcp::start(&s, &["--vault-ui"]);
    let tools = alone.tools();
    assert_eq!(
        (listed(&tools, &UI), listed(&tools, &READS), tools.len()),
        (4, 6, 19),
        "{tools:?}"
    );
}

#[test]
fn vault_write_and_vault_ui_are_exclusive() {
    let s = Sandbox::new("ui-exclusive");
    let status = Command::new(env!("CARGO_BIN_EXE_riltra"))
        .args(["mcp", "--vault-write", "--vault-ui"])
        .env("RILTRA_HOME", s.base.join("home"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(2));
}

#[test]
fn ui_tools_write_move_and_report() {
    let s = Sandbox::init("ui-write");
    let mut mcp = Mcp::start(&s, &["--vault-ui"]);
    let parse = |text: String| serde_json::from_str::<Value>(&text).unwrap();
    let create = serde_json::json!({"zone": "Scratch", "name": "a", "content": "one\n"});
    let made = parse(mcp.text("riltra_ui_note_create", create.clone()));
    assert_eq!(made["path"], "Scratch/a.md");
    assert_eq!(mcp.refusal("riltra_ui_note_create", create), "exists");

    let update = serde_json::json!({"path": "Scratch/a.md", "expected_hash": made["hash"],
        "content": "---\nprojects: p\n---\ntwo\n"});
    let saved = parse(mcp.text("riltra_ui_note_update", update.clone()));
    assert_eq!(
        mcp.refusal("riltra_ui_note_update", update),
        "hash_mismatch"
    );

    let to_workspace = |hash: &Value| serde_json::json!({"path": "Scratch/a.md", "expected_hash": hash, "to": "Workspace"});
    assert_eq!(
        mcp.refusal("riltra_ui_note_move", to_workspace(&saved["hash"])),
        "requirement_unmet"
    );
    let update = serde_json::json!({"path": "Scratch/a.md", "expected_hash": saved["hash"],
        "content": "---\nprojects: p\n---\n# A\n"});
    let saved = parse(mcp.text("riltra_ui_note_update", update));
    let moved = parse(mcp.text("riltra_ui_note_move", to_workspace(&saved["hash"])));
    assert_eq!(moved["path"], "Workspace/a.md");

    let history = parse(mcp.text(
        "riltra_note_history",
        serde_json::json!({"path": "Workspace/a.md"}),
    ));
    assert_eq!(actions(&history), ["move", "update", "update", "create"]);
    for entry in history["entries"].as_array().unwrap() {
        assert_eq!(entry["writer"], "ui");
    }
    assert_eq!(s.read("Workspace/a.md")["origin"], "human");

    let unknown_zone = serde_json::json!({"zone": "Trash", "name": "b", "content": "x"});
    assert_eq!(
        mcp.refusal("riltra_ui_note_create", unknown_zone),
        "zone_forbidden"
    );
    let extra = serde_json::json!({"zone": "Scratch", "name": "b", "content": "x",
        "writer": "cli-tty"});
    let v = mcp.call("riltra_ui_note_create", extra);
    assert!(
        v["error"].is_object() || v["result"]["isError"] == true,
        "{v}"
    );
    assert!(!s.base.join("notes/Scratch/b.md").exists());
}

#[test]
fn ui_init_is_first_time_only() {
    let s = Sandbox::new("ui-init");
    let mut mcp = Mcp::start(&s, &["--vault-ui"]);
    assert_eq!(
        mcp.refusal("riltra_vault_status", serde_json::json!({})),
        "vault_missing"
    );
    let first = serde_json::json!({"path": s.path("notes")});
    let made: Value =
        serde_json::from_str(&mcp.text("riltra_ui_vault_init", first.clone())).unwrap();
    assert_eq!(made["vault_id"].as_str().unwrap().len(), 32);
    assert!(s.base.join("notes/Wiki").is_dir());

    std::fs::create_dir_all(s.base.join("other")).unwrap();
    let saved = std::fs::read(s.base.join("home/vault.json")).unwrap();
    for again in [first, serde_json::json!({"path": s.path("other")})] {
        assert_eq!(mcp.refusal("riltra_ui_vault_init", again), "exists");
    }
    assert_eq!(
        std::fs::read(s.base.join("home/vault.json")).unwrap(),
        saved
    );
    assert!(!s.base.join("other/Scratch").exists());
}

#[test]
fn ui_takes_a_note_of_the_limit() {
    let s = Sandbox::init("ui-limit");
    let mut mcp = Mcp::start(&s, &["--vault-ui"]);
    let note = |name: &str, len: usize| serde_json::json!({"zone": "Scratch", "name": name, "content": "\"".repeat(len)});
    let made: Value =
        serde_json::from_str(&mcp.text("riltra_ui_note_create", note("full", 262_144))).unwrap();
    assert_eq!(
        mcp.refusal("riltra_ui_note_create", note("over", 262_145)),
        "too_large"
    );
    let read: Value = serde_json::from_str(&mcp.text(
        "riltra_note_read",
        serde_json::json!({"path": "Scratch/full.md"}),
    ))
    .unwrap();
    assert_eq!(read["hash"], made["hash"]);
    assert_eq!(read["content"].as_str().unwrap().len(), 262_144);
    assert!(!s.base.join("notes/Scratch/over.md").exists());
}
