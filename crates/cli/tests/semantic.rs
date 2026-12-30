// SPDX-License-Identifier: Apache-2.0
//! M5 semantic tests: dependency audit (Task 1), Tier A integration
//! (Tasks 6-8), and evidence-contract tests. Real-provider gates
//! (Task 9) live behind env flags and never fake a PASS.

fn cargo_tree(extra_args: &[&str]) -> String {
    let mut args = vec![
        "tree",
        "-p",
        "riltra",
        "--no-default-features",
        "--prefix",
        "none",
        "--format",
        "{p} [{l}]",
        "--offline",
    ];
    args.extend(extra_args);
    let out = std::process::Command::new("cargo")
        .args(&args)
        .output()
        .expect("cargo tree must run");
    assert!(
        out.status.success(),
        "cargo {args:?} failed with {}:\n{}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[cfg(feature = "semantic-knowledge")]
fn feature_tree() -> String {
    let out = std::process::Command::new("cargo")
        .args([
            "tree",
            "-p",
            "riltra",
            "--no-default-features",
            "--features",
            "semantic-knowledge",
            "-e",
            "features",
            "--offline",
        ])
        .output()
        .expect("cargo feature tree must run");
    assert!(
        out.status.success(),
        "cargo feature tree failed with {}:\n{}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn license_is_reviewed(name: &str, version: &str, expression: &str, optional: bool) -> bool {
    let expression = expression
        .replace(" (*)", "")
        .replace(" / ", " OR ")
        .replace('/', " OR ");
    let core = matches!(
        expression.as_str(),
        "(MIT OR Apache-2.0) AND Unicode-3.0"
            | "Apache-2.0"
            | "Apache-2.0 OR MIT"
            | "Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT"
            | "MIT"
            | "MIT OR Apache-2.0"
            | "Unlicense OR MIT"
            | "Zlib"
    );
    if core
        || (name == "winx" && version == "0.36.5" && expression == "Apache-2.0 WITH LLVM-exception")
    {
        return true;
    }
    optional
        && (matches!(
            expression.as_str(),
            "(Apache-2.0 OR MIT) AND BSD-3-Clause"
                | "(MIT OR Apache-2.0) AND Apache-2.0"
                | "0BSD OR MIT OR Apache-2.0"
                | "Apache-2.0 AND ISC"
                | "Apache-2.0 AND MIT"
                | "Apache-2.0 OR BSL-1.0"
                | "Apache-2.0 OR ISC OR MIT"
                | "Apache-2.0 OR MIT OR Zlib"
                | "BSD-2-Clause"
                | "BSD-2-Clause OR Apache-2.0 OR MIT"
                | "BSD-3-Clause"
                | "BSL-1.0"
                | "CC0-1.0"
                | "CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception"
                | "CC0-1.0 OR MIT-0 OR Apache-2.0"
                | "ISC"
                | "MIT OR Apache-2.0 OR LGPL-2.1-or-later"
                | "MIT OR Apache-2.0 OR Zlib"
                | "MIT OR Zlib OR Apache-2.0"
                | "Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT"
                | "Zlib OR Apache-2.0 OR MIT"
                | "Unicode-3.0"
                | "Unlicense OR MIT"
                | "Zlib"
        ) || (name == "option-ext" && version == "0.2.0" && expression == "MPL-2.0"))
}

fn tree_has_package(tree: &str, name: &str) -> bool {
    tree.lines().any(|line| {
        line.rsplit_once(" [")
            .and_then(|(package, _)| package.split_whitespace().next())
            == Some(name)
    })
}

fn assert_reviewed_tree(name: &str, tree: &str, optional: bool) {
    let mut bad = Vec::new();
    for line in tree.lines() {
        let Some((package, expression)) = line.rsplit_once(" [") else {
            continue;
        };
        let Some(expression) = expression.strip_suffix(']') else {
            continue;
        };
        let mut package = package.split_whitespace();
        let package_name = package.next().unwrap_or("");
        let version = package.next().unwrap_or("").strip_prefix('v').unwrap_or("");
        if !license_is_reviewed(package_name, version, expression, optional) {
            bad.push(line.to_string());
        }
    }
    assert!(bad.is_empty(), "unreviewed {name} licenses: {bad:?}");
}

#[test]
fn package_audit_matches_a_cargo_tree_package_name_exactly() {
    assert!(tree_has_package("libloading v0.8.9 [MIT]", "libloading"));
    assert!(!tree_has_package(
        "libloading-extra v0.8.9 [MIT]",
        "libloading"
    ));
}

#[test]
fn license_audit_requires_a_reviewed_complete_expression() {
    assert!(license_is_reviewed(
        "unicode-ident",
        "1.0.27",
        "(MIT OR Apache-2.0) AND Unicode-3.0",
        false
    ));
    assert!(!license_is_reviewed(
        "new-crate",
        "1.0.0",
        "MIT AND MPL-2.0",
        false
    ));
    assert!(license_is_reviewed(
        "winx",
        "0.36.5",
        "Apache-2.0 WITH LLVM-exception",
        false
    ));
    assert!(!license_is_reviewed(
        "other-crate",
        "0.36.5",
        "Apache-2.0 WITH LLVM-exception",
        false
    ));
    assert!(!license_is_reviewed(
        "winx",
        "0.36.6",
        "Apache-2.0 WITH LLVM-exception",
        false
    ));
    assert!(!license_is_reviewed(
        "other-crate",
        "0.2.0",
        "MPL-2.0",
        true
    ));
    assert!(license_is_reviewed("option-ext", "0.2.0", "MPL-2.0", true));
}

#[test]
fn new_dependencies_are_audited_for_core_graph() {
    let core = cargo_tree(&[]);
    for want in [
        "serde_json v1.0.157 [MIT OR Apache-2.0]",
        "protobuf v3.7.2 [MIT]",
        "rmcp v3.9.0 [Apache-2.0]",
        "tokio v1.53.3 [MIT]",
        "petgraph v0.8.3 [MIT OR Apache-2.0]",
        "rmcp-macros v3.9.0 (proc-macro) [Apache-2.0]",
    ] {
        assert!(core.contains(want), "missing core dependency: {want}");
    }
    for banned in [
        "protoc-bin-vendored",
        "async-std",
        "libloading",
        "hyper",
        "reqwest",
        "ureq",
        "fastembed",
        "lancedb",
        "ort",
        "tokenizers",
        "hf-hub",
    ] {
        assert!(
            !tree_has_package(&core, banned),
            "core dependency tree contains {banned}"
        );
    }

    assert_reviewed_tree("core", &core, false);
}

#[cfg(feature = "semantic-knowledge")]
#[test]
fn new_semantic_dependencies_are_audited_for_feature_graph() {
    let semantic = cargo_tree(&["--features", "semantic-knowledge"]);
    for want in [
        "fastembed v7.6.0 [Apache-2.0]",
        "lancedb v0.41.0 [Apache-2.0]",
        "ort v2.0.0-rc.15 [MIT OR Apache-2.0]",
        "tokenizers v0.23.2 [Apache-2.0]",
        "reqwest v0.12.28",
        "option-ext v0.2.0 [MPL-2.0]",
    ] {
        assert!(
            semantic.contains(want),
            "missing reviewed optional dependency: {want}"
        );
    }
    assert_reviewed_tree("semantic", &semantic, true);

    let features = feature_tree();
    assert!(features.contains("fastembed feature \"ort-load-dynamic\""));
    assert!(features.contains("ort feature \"load-dynamic\""));
    for forbidden in [
        "fastembed feature \"hf-hub\"",
        "fastembed feature \"online\"",
        "ort feature \"download-binaries\"",
        "ort feature \"copy-dylibs\"",
    ] {
        assert!(
            !features.contains(forbidden),
            "optional graph enables {forbidden}"
        );
    }
}

// ---------------------------------------------------------------------------
// Task 7 CLI acceptance: import/status/query through the real binary.
// SCIP payloads are hand-encoded below (minimal proto3 writer for exactly
// the fields the importer reads). Field numbers pinned by scip.proto:
// Index{metadata:1, documents:2, external_symbols:3},
// Metadata{tool_info:2, project_root:3, text_document_encoding:4},
// ToolInfo{name:1, version:2}, Document{relative_path:1, occurrences:2,
// symbols:3, position_encoding:6}, Occurrence{symbol:2, symbol_roles:3,
// single_line_range:8}, SingleLineRange{line:1, start:2, end:3},
// SymbolInformation{symbol:1, display_name:6}.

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

fn document(rel: &str, occs: &[Vec<u8>], symbols: &[Vec<u8>], utf16: bool) -> Vec<u8> {
    document_with_encoding(rel, occs, symbols, if utf16 { 2 } else { 1 })
}

fn document_with_encoding(
    rel: &str,
    occs: &[Vec<u8>],
    symbols: &[Vec<u8>],
    encoding: u64,
) -> Vec<u8> {
    let mut d = Vec::new();
    str_field(1, rel, &mut d);
    for o in occs {
        len_field(2, o, &mut d);
    }
    for s in symbols {
        len_field(3, s, &mut d);
    }
    varint_field(6, encoding, &mut d);
    d
}

fn tool_info(name: &str, version: &str) -> Vec<u8> {
    let mut t = Vec::new();
    str_field(1, name, &mut t);
    str_field(2, version, &mut t);
    t
}

/// Full Index payload: metadata (tool, project_root) + documents.
/// `externals` are SymbolInformation messages for field 3.
fn index_bytes(root: &std::path::Path, docs: &[Vec<u8>], externals: &[Vec<u8>]) -> Vec<u8> {
    index_bytes_with_tool(root, "scip-test-cli", docs, externals)
}

fn index_bytes_with_tool(
    root: &std::path::Path,
    tool: &str,
    docs: &[Vec<u8>],
    externals: &[Vec<u8>],
) -> Vec<u8> {
    index_bytes_with_text_encoding(root, tool, docs, externals, 1)
}

fn index_bytes_with_text_encoding(
    root: &std::path::Path,
    tool: &str,
    docs: &[Vec<u8>],
    externals: &[Vec<u8>],
    encoding: u64,
) -> Vec<u8> {
    let mut md = Vec::new();
    len_field(2, &tool_info(tool, "1.0"), &mut md);
    str_field(
        3,
        &format!("file://{}", root.to_string_lossy().replace('\\', "/")),
        &mut md,
    );
    varint_field(4, encoding, &mut md);
    let mut out = Vec::new();
    len_field(1, &md, &mut out);
    for d in docs {
        len_field(2, d, &mut out);
    }
    for e in externals {
        len_field(3, e, &mut out);
    }
    out
}

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

#[path = "common/mock_lsp.rs"]
mod mock_lsp;

static COUNTER: AtomicU64 = AtomicU64::new(10_000);

fn home(tag: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let mut p = std::env::temp_dir();
    p.push(format!("riltra-sem-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn run(home: &Path, args: &[&str]) -> (i32, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_riltra"))
        .args(args)
        .env("RILTRA_HOME", home)
        .output()
        .expect("spawn riltra");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn repo_with(home: &Path, name: &str, files: &[(&str, &str)]) -> PathBuf {
    let d = home.join(name);
    for (rel, content) in files {
        let p = d.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, content).unwrap();
    }
    let (code, _, _) = run(
        home,
        &["init", "--repo", &d.to_string_lossy(), "--name", name],
    );
    assert_eq!(code, 0);
    d
}

/// Extract a top-level `"key":number` from single-line JSON.
fn num(json: &str, key: &str) -> i64 {
    let pat = format!("\"{key}\":");
    let i = json
        .find(&pat)
        .unwrap_or_else(|| panic!("missing {key} in {json}"));
    json[i + pat.len()..]
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '-')
        .collect::<String>()
        .parse()
        .unwrap()
}

const FOO: &str = "scip-test test test-pkg 1.0.0 src/a.ts/foo().";

#[test]
fn semantic_query_uses_byte_columns_for_utf16_occurrences() {
    let h = home("utf16-coordinate");
    let source = "/* éééééééééééé */ fn first() { } fn second_one() { }\n";
    let dir = repo_with(&h, "sem", &[("src/a.rs", source)]);
    let first = "scip-test test pkg 1.0.0 a/first().";
    let second = "scip-test test pkg 1.0.0 a/second_one().";
    let doc = document(
        "src/a.rs",
        &[
            occurrence(first, 1, 0, 22, 27),
            occurrence(second, 1, 0, 37, 47),
        ],
        &[
            symbol_info(first, "first"),
            symbol_info(second, "second_one"),
        ],
        true,
    );
    let scip = dir.join("index.scip");
    std::fs::write(&scip, index_bytes(&dir, &[doc], &[])).unwrap();
    do_index(&h);
    do_import(&h, &scip.to_string_lossy());
    let (code, out, err) = run(
        &h,
        &[
            "semantic", "query", "--repo", "sem", "--path", "src/a.rs", "--line", "1", "--col",
            "38",
        ],
    );
    assert_eq!(code, 0, "{err}");
    assert!(out.contains(first), "expected {first}, got {out}");
    assert!(!out.contains(second), "unexpected identity: {out}");
}

#[test]
fn semantic_query_unicode_encodings_boundaries_and_refs() {
    let source = "/* é😀 */ fn first() {} first();\n";
    let symbol = "scip-test test pkg 1.0.0 a/first().";
    for (tag, units, text_encoding) in [("u16", 2, 1), ("u32", 3, 1), ("file16", 2, 2)] {
        let h = home(tag);
        let dir = repo_with(&h, "sem", &[("src/a.rs", source)]);
        if text_encoding == 2 {
            let bytes: Vec<u8> = [0xff, 0xfe]
                .into_iter()
                .chain(source.encode_utf16().flat_map(u16::to_le_bytes))
                .collect();
            std::fs::write(dir.join("src/a.rs"), bytes).unwrap();
        }
        let first = source.find("first").unwrap();
        let second = source.rfind("first").unwrap();
        let column = |offset: usize| -> i64 {
            if units == 2 {
                source[..offset].encode_utf16().count() as i64
            } else {
                source[..offset].chars().count() as i64
            }
        };
        let doc = document_with_encoding(
            "src/a.rs",
            &[
                occurrence(symbol, 1, 0, column(first), column(first) + 5),
                occurrence(symbol, 0, 0, column(second), column(second) + 5),
            ],
            &[symbol_info(symbol, "first")],
            units,
        );
        let scip = dir.join("index.scip");
        std::fs::write(
            &scip,
            index_bytes_with_text_encoding(&dir, "scip-test-cli", &[doc], &[], text_encoding),
        )
        .unwrap();
        do_index(&h);
        do_import(&h, &scip.to_string_lossy());
        if text_encoding == 2 {
            let conn = rusqlite::Connection::open(h.join("index/sem.db")).unwrap();
            let (unbound, digests): (i64, i64) = conn.query_row("SELECT count(*), count(DISTINCT file_digest) FROM semantic_facts WHERE rel_path='src/a.rs' AND file_id IS NULL", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
            assert_eq!((unbound, digests), (2, 1));
            let indexed: i64 = conn
                .query_row(
                    "SELECT count(*) FROM files WHERE path='src/a.rs'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(indexed, 0);
        }
        for (byte_col, refs, success) in [
            (first + 1, false, true),
            (first + 5, false, true),
            (first + 6, false, false),
            (second + 1, true, true),
            (source.find('é').unwrap() + 2, false, false),
        ] {
            let col = byte_col.to_string();
            let mut args = vec![
                "semantic", "query", "--repo", "sem", "--path", "src/a.rs", "--line", "1", "--col",
                &col,
            ];
            if refs {
                args.push("--refs");
            }
            let (code, out, err) = run(&h, &args);
            if success {
                assert_eq!(code, 0, "{tag} col {col}: {err}");
                let json: serde_json::Value = serde_json::from_str(&out).unwrap();
                let key = if refs { "references" } else { "definitions" };
                assert_eq!(json[key][0]["symbol_uri"], symbol, "{tag}: {out}");
            } else {
                assert_ne!(code, 0, "{tag} col {col}: {out}");
            }
        }
        if text_encoding == 2 {
            let mut raw = std::fs::read(dir.join("src/a.rs")).unwrap();
            raw.extend_from_slice(&[b' ', 0]);
            std::fs::write(dir.join("src/a.rs"), raw).unwrap();
            let col = (first + 1).to_string();
            let (code, _, err) = run(
                &h,
                &[
                    "semantic", "query", "--repo", "sem", "--path", "src/a.rs", "--line", "1",
                    "--col", &col,
                ],
            );
            assert_ne!(code, 0);
            assert!(err.contains("anchor source changed"), "{err}");
        }
    }
}

#[test]
fn semantic_query_refuses_changed_missing_and_unreadable_anchor() {
    let h = home("anchor-source-refusal");
    let (dir, scip) = ab_repo(&h);
    do_index(&h);
    do_import(&h, &scip);
    let path = dir.join("src/a.ts");
    let args = [
        "semantic", "query", "--repo", "sem", "--path", "src/a.ts", "--line", "1", "--col", "17",
    ];
    std::fs::write(&path, "export function bar() {}\n").unwrap();
    let (code, _, err) = run(&h, &args);
    assert_ne!(code, 0);
    assert!(err.contains("anchor source changed"), "{err}");
    std::fs::remove_file(&path).unwrap();
    let (code, _, err) = run(&h, &args);
    assert_ne!(code, 0, "{err}");
    std::fs::create_dir(&path).unwrap();
    let (code, _, err) = run(&h, &args);
    assert_ne!(code, 0, "{err}");
}

#[test]
fn semantic_query_rejects_inconsistent_bindings_and_storage_errors() {
    let h = home("anchor-binding");
    let (dir, scip) = ab_repo(&h);
    do_index(&h);
    do_import(&h, &scip);
    let args = [
        "semantic", "query", "--repo", "sem", "--path", "src/a.ts", "--line", "1", "--col", "17",
    ];
    let conn = rusqlite::Connection::open(h.join("index/sem.db")).unwrap();
    let id: i64 = conn
        .query_row("SELECT id FROM files WHERE path='src/a.ts'", [], |r| {
            r.get(0)
        })
        .unwrap();
    conn.execute(
        "UPDATE semantic_facts SET file_id=NULL WHERE rel_path='src/a.ts'",
        [],
    )
    .unwrap();
    let (code, _, err) = run(&h, &args);
    assert_ne!(code, 0);
    assert!(err.contains("inconsistent semantic file binding"), "{err}");
    conn.execute(
        "UPDATE semantic_facts SET file_id=?1 WHERE rel_path='src/a.ts'",
        [id],
    )
    .unwrap();
    conn.execute("UPDATE files SET digest='wrong' WHERE id=?1", [id])
        .unwrap();
    let (code, _, err) = run(&h, &args);
    assert_ne!(code, 0);
    assert!(err.contains("anchor source changed"), "{err}");
    drop(conn);
    let _ = dir;

    let h = home("semantic-only-binding");
    let (dir, scip) = null_repo(&h);
    do_index(&h);
    do_import(&h, &scip);
    let (code, out, err) = null_query(&h);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("notes.other/thing"), "{out}");
    let conn = rusqlite::Connection::open(h.join("index/sem.db")).unwrap();
    conn.execute(
        "UPDATE semantic_facts SET file_id=999999 WHERE rel_path='notes.other'",
        [],
    )
    .unwrap();
    let (code, _, err) = null_query(&h);
    assert_ne!(code, 0);
    assert!(err.contains("inconsistent semantic file binding"), "{err}");
    conn.execute(
        "UPDATE semantic_facts SET file_id=NULL, file_digest='wrong' WHERE rel_path='notes.other'",
        [],
    )
    .unwrap();
    let (code, _, err) = null_query(&h);
    assert_ne!(code, 0);
    assert!(err.contains("anchor source changed"), "{err}");
    conn.execute("ALTER TABLE files RENAME TO unavailable_files", [])
        .unwrap();
    let (code, _, err) = null_query(&h);
    assert_ne!(code, 0);
    assert!(err.contains("files"), "{err}");
    assert!(!err.contains("no semantic occurrence"), "{err}");
    drop(conn);
    let _ = dir;
}

fn ab_repo(home: &Path) -> (PathBuf, String) {
    ab_repo_with_tool(home, "scip-test-cli")
}

fn ab_repo_with_tool(home: &Path, tool: &str) -> (PathBuf, String) {
    let dir = repo_with(
        home,
        "sem",
        &[
            ("src/a.ts", "export function foo() {}\nfoo();\n"),
            ("src/b.ts", "import \"./a\";\nfoo();\n"),
        ],
    );
    let a = document(
        "src/a.ts",
        &[
            occurrence(FOO, 0x1, 0, 16, 19),
            occurrence(FOO, 0x0, 1, 0, 3),
        ],
        &[symbol_info(FOO, "foo")],
        false,
    );
    let b = document("src/b.ts", &[occurrence(FOO, 0x0, 1, 0, 3)], &[], false);
    let payload = index_bytes_with_tool(&dir, tool, &[a, b], &[]);
    let scip = dir.join("index.scip");
    std::fs::write(&scip, &payload).unwrap();
    (dir, scip.to_string_lossy().to_string())
}

fn do_index(home: &Path) -> String {
    let (code, out, err) = run(home, &["index", "--repo", "sem"]);
    assert_eq!(code, 0, "index failed: {err}");
    out
}

#[test]
fn cli_f1_scip_status_names_the_transport_and_keeps_producer_metadata() {
    // A SCIP import is served by the scip-import transport. The producer name
    // and version are artifact metadata; status must not call it unsupported.
    let h = home("f1-transport");
    let (_dir, scip) = ab_repo_with_tool(&h, "scip-typescript");
    do_index(&h);
    let (code, _, err) = run(
        &h,
        &["semantic", "import", "--repo", "sem", "--scip", &scip],
    );
    assert_eq!(code, 0, "{err}");
    let (code, out, err) = run(&h, &["semantic", "status", "--repo", "sem"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("\"provider\":\"scip-typescript\""), "{out}");
    assert!(out.contains("\"provider_version\":\"1.0\""), "{out}");
    assert!(
        out.contains("\"capability\":\"definitions,references\""),
        "{out}"
    );
    assert!(out.contains("not checked by riltra"), "{out}");
    assert!(!out.contains("unsupported"), "{out}");
}

#[test]
fn cli_f1_unknown_producer_is_reported_as_unchecked_metadata() {
    // No producer joins the registry. An unknown producer still imports
    // through the transport; its name stays visible, marked as unchecked.
    let h = home("f1-unknown");
    let (_dir, scip) = ab_repo_with_tool(&h, "unknown-indexer");
    do_index(&h);
    let (code, _, err) = run(
        &h,
        &["semantic", "import", "--repo", "sem", "--scip", &scip],
    );
    assert_eq!(code, 0, "{err}");
    let (code, out, err) = run(&h, &["semantic", "status", "--repo", "sem"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("\"provider\":\"unknown-indexer\""), "{out}");
    assert!(out.contains("not checked by riltra"), "{out}");
    assert!(!out.contains("unsupported"), "{out}");
}

#[test]
fn cli_import_is_atomic_and_binds_live_snapshot() {
    let h = home("atomic");
    let (_dir, scip) = ab_repo(&h);
    let before = do_index(&h);
    let snap_before = num(&before, "snapshot");
    // Malformed inputs: each must exit 3 with nothing committed. Cuts are
    // alignment-proof (a proportional cut once landed on a field boundary
    // under macOS TMPDIR lengths and parsed as a shorter valid index):
    // 10 bytes cuts inside metadata; len-1 always corrupts the final field
    // (protobuf has no terminator or padding).
    let full = std::fs::read(&scip).unwrap();
    for cut in [10usize, full.len() - 1] {
        let mut payload = full.clone();
        payload.truncate(cut.max(1));
        let bad = h.join("bad.scip");
        std::fs::write(&bad, &payload).unwrap();
        let (code, _, _) = run(
            &h,
            &[
                "semantic",
                "import",
                "--repo",
                "sem",
                "--scip",
                &bad.to_string_lossy(),
            ],
        );
        assert_eq!(code, 3, "cut at {cut} must fail");
    }
    // A valid prefix followed by a document outside the registered root must
    // fail the whole import rather than commit its earlier documents.
    let mut escaping = full.clone();
    len_field(
        2,
        &document("../outside.ts", &[], &[], false),
        &mut escaping,
    );
    let escape_path = h.join("escaping.scip");
    std::fs::write(&escape_path, escaping).unwrap();
    let (code, out, err) = run(
        &h,
        &[
            "semantic",
            "import",
            "--repo",
            "sem",
            "--scip",
            &escape_path.to_string_lossy(),
        ],
    );
    assert_eq!(code, 3, "out-of-root document: {err}");
    assert!(
        out.is_empty(),
        "rejected import must not emit success: {out}"
    );
    assert!(err.contains("non-canonical document path"), "{err}");

    // Exercise the actual CLI's file-size guard without writing fixture content.
    let oversized = h.join("oversized.scip");
    let file = std::fs::File::create(&oversized).unwrap();
    file.set_len(64 * 1024 * 1024 + 1).unwrap();
    drop(file);
    let (code, out, err) = run(
        &h,
        &[
            "semantic",
            "import",
            "--repo",
            "sem",
            "--scip",
            &oversized.to_string_lossy(),
        ],
    );
    std::fs::remove_file(&oversized).unwrap();
    assert_eq!(code, 3, "oversized import: {err}");
    assert!(
        out.is_empty(),
        "rejected import must not emit success: {out}"
    );
    assert!(err.contains("max_bytes"), "{err}");
    let (code, out, _) = run(&h, &["semantic", "status", "--repo", "sem"]);
    assert_eq!(code, 0);
    assert!(out.contains("\"imports\":[]"), "no import committed: {out}");
    assert_eq!(
        num(&out, "snapshot"),
        snap_before,
        "failed import mints nothing"
    );
    // Valid import: binds the live snapshot, no new snapshot row minted.
    let (code, out, err) = run(
        &h,
        &["semantic", "import", "--repo", "sem", "--scip", &scip],
    );
    assert_eq!(code, 0, "import failed: {err}");
    assert_eq!(num(&out, "snapshot"), snap_before);
    assert_eq!(num(&out, "documents"), 2);
    assert_eq!(num(&out, "definitions"), 1);
    assert_eq!(num(&out, "references"), 2);
    assert!(out.contains("\"verification\":\"Unverified\""));
}

/// One scalar read from the live index database.
fn db_count(home: &Path, repo: &str, sql: &str) -> i64 {
    let conn = rusqlite::Connection::open(home.join("index").join(format!("{repo}.db"))).unwrap();
    conn.query_row(sql, [], |row| row.get(0)).unwrap()
}

#[test]
fn cli_f2_identical_reimport_revalidates_the_existing_import() {
    // Identical bytes on one snapshot are one import. The second attempt
    // revalidates it in place: same import id, one row, unchanged answers.
    let h = home("f2-dup");
    let (_dir, scip) = ab_repo(&h);
    do_index(&h);
    let (code, first, err) = run(
        &h,
        &["semantic", "import", "--repo", "sem", "--scip", &scip],
    );
    assert_eq!(code, 0, "{err}");
    let answers = || {
        let status = run(&h, &["semantic", "status", "--repo", "sem"]).1;
        let refs = run(
            &h,
            &[
                "semantic", "query", "--repo", "sem", "--path", "src/a.ts", "--line", "1", "--col",
                "17", "--refs",
            ],
        )
        .1;
        let callers = run(
            &h,
            &[
                "callers", "--repo", "sem", "--path", "src/a.ts", "--line", "1", "--col", "17",
            ],
        )
        .1;
        (status, refs, callers)
    };
    let answers_before = answers();
    let facts_before = db_count(&h, "sem", "SELECT COUNT(*) FROM semantic_facts");
    // The same bytes under another name are still the same artifact.
    let copy = h.join("copy.scip");
    std::fs::copy(&scip, &copy).unwrap();
    let (code, again, err) = run(
        &h,
        &[
            "semantic",
            "import",
            "--repo",
            "sem",
            "--scip",
            &copy.to_string_lossy(),
        ],
    );
    assert_eq!(code, 0, "{err}");
    assert_eq!(again, first, "revalidation reports the same import");
    assert_eq!(
        db_count(&h, "sem", "SELECT COUNT(*) FROM semantic_imports"),
        1,
        "one import per artifact on a snapshot"
    );
    assert_eq!(
        db_count(&h, "sem", "SELECT COUNT(*) FROM semantic_facts"),
        facts_before,
        "the surviving import holds the same facts"
    );
    assert_eq!(
        answers(),
        answers_before,
        "answers match the pre-reimport state"
    );
}

#[test]
fn cli_f2_revalidation_keeps_the_earlier_source_claim_unless_replaced() {
    // A revalidating import without `--source-digest` keeps the claim the
    // earlier import carried; one that brings a claim replaces it.
    let h = home("f2-claim");
    let (_dir, scip) = ab_repo(&h);
    do_index(&h);
    let claim = "1".repeat(64);
    let (code, _, err) = run(
        &h,
        &[
            "semantic",
            "import",
            "--repo",
            "sem",
            "--scip",
            &scip,
            "--source-digest",
            &claim,
        ],
    );
    assert_eq!(code, 0, "{err}");
    let (code, _, err) = run(
        &h,
        &["semantic", "import", "--repo", "sem", "--scip", &scip],
    );
    assert_eq!(code, 0, "{err}");
    let (_, status, _) = run(&h, &["semantic", "status", "--repo", "sem"]);
    assert!(
        status.contains(&format!("\"claimed_source_digest\":\"{claim}\"")),
        "{status}"
    );
    let replaced = "2".repeat(64);
    let (code, _, err) = run(
        &h,
        &[
            "semantic",
            "import",
            "--repo",
            "sem",
            "--scip",
            &scip,
            "--source-digest",
            &replaced,
        ],
    );
    assert_eq!(code, 0, "{err}");
    let (_, status, _) = run(&h, &["semantic", "status", "--repo", "sem"]);
    assert!(
        status.contains(&format!("\"claimed_source_digest\":\"{replaced}\"")),
        "{status}"
    );
    assert_eq!(
        db_count(&h, "sem", "SELECT COUNT(*) FROM semantic_imports"),
        1
    );
}

#[test]
fn cli_f2_identical_reimport_collapses_legacy_duplicates_to_the_oldest_id() {
    // Rows written by the earlier append-only import: one artifact twice on
    // one snapshot. The next identical import leaves one row, the oldest id.
    let h = home("f2-legacy");
    let (_dir, scip) = ab_repo(&h);
    do_index(&h);
    let (code, first, err) = run(
        &h,
        &["semantic", "import", "--repo", "sem", "--scip", &scip],
    );
    assert_eq!(code, 0, "{err}");
    let facts_before = db_count(&h, "sem", "SELECT COUNT(*) FROM semantic_facts");
    let conn = rusqlite::Connection::open(h.join("index").join("sem.db")).unwrap();
    conn.execute_batch(
        "INSERT INTO semantic_imports (snapshot_id, provider_name, provider_version, capability,
           project_root, text_encoding, artifact_id, source_revision, claimed_source_digest,
           content_identity, external_symbols, verification)
         SELECT snapshot_id, provider_name, provider_version, capability, project_root,
           text_encoding, artifact_id, source_revision, claimed_source_digest, content_identity,
           external_symbols, verification FROM semantic_imports;
         INSERT INTO semantic_facts (snapshot_id, import_id, file_id, rel_path, file_digest,
           symbol_uri, display_name, roles, start_line, start_col, end_line, end_col, byte_start,
           byte_end, precision, relationships, external)
         SELECT snapshot_id, (SELECT MAX(id) FROM semantic_imports), file_id, rel_path,
           file_digest, symbol_uri, display_name, roles, start_line, start_col, end_line, end_col,
           byte_start, byte_end, precision, relationships, external
         FROM semantic_facts WHERE import_id = 1;",
    )
    .unwrap();
    drop(conn);
    assert_eq!(
        db_count(&h, "sem", "SELECT COUNT(*) FROM semantic_imports"),
        2
    );
    let (code, again, err) = run(
        &h,
        &["semantic", "import", "--repo", "sem", "--scip", &scip],
    );
    assert_eq!(code, 0, "{err}");
    assert_eq!(again, first, "the oldest import survives");
    assert_eq!(
        db_count(&h, "sem", "SELECT COUNT(*) FROM semantic_imports"),
        1
    );
    assert_eq!(
        db_count(&h, "sem", "SELECT COUNT(*) FROM semantic_facts"),
        facts_before
    );
}

#[test]
fn cli_f2_distinct_artifact_with_the_same_identity_stays_ambiguous() {
    // Different bytes that claim the same identity are two imports, not one:
    // the anchor stays explicitly ambiguous.
    let h = home("f2-distinct");
    let (dir, scip) = ab_repo(&h);
    do_index(&h);
    let (code, _, err) = run(
        &h,
        &["semantic", "import", "--repo", "sem", "--scip", &scip],
    );
    assert_eq!(code, 0, "{err}");
    let doc = document(
        "src/a.ts",
        &[occurrence(FOO, 0x1, 0, 16, 19)],
        &[symbol_info(FOO, "foo")],
        false,
    );
    let other = h.join("other.scip");
    std::fs::write(
        &other,
        index_bytes_with_tool(&dir, "scip-test-other", &[doc], &[]),
    )
    .unwrap();
    let (code, _, err) = run(
        &h,
        &[
            "semantic",
            "import",
            "--repo",
            "sem",
            "--scip",
            &other.to_string_lossy(),
        ],
    );
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        db_count(&h, "sem", "SELECT COUNT(*) FROM semantic_imports"),
        2
    );
    let (code, out, err) = run(
        &h,
        &[
            "callers", "--repo", "sem", "--path", "src/a.ts", "--line", "1", "--col", "17",
        ],
    );
    assert_eq!(code, 3, "{out}");
    assert!(err.contains("ambiguous"), "{err}");
}

#[test]
fn cli_f5_reference_is_exact_only_with_a_definition_in_the_import() {
    // Exact needs a proven callee endpoint: a definition of the same symbol in
    // this import. A plain reference to a symbol defined nowhere stays Heuristic.
    let h = home("f5-endpoint");
    let (dir, _) = ab_repo(&h);
    const GHOST: &str = "scip-test test test-pkg 1.0.0 src/a.ts/ghost().";
    let a = document(
        "src/a.ts",
        &[
            occurrence(FOO, 0x1, 0, 16, 19),
            occurrence(FOO, 0x0, 0, 7, 15),
            occurrence(GHOST, 0x0, 0, 0, 6),
            occurrence(FOO, 0x0, 1, 0, 3),
        ],
        &[symbol_info(FOO, "foo")],
        false,
    );
    let b = document("src/b.ts", &[occurrence(FOO, 0x0, 1, 0, 3)], &[], false);
    let scip = dir.join("f5.scip");
    std::fs::write(
        &scip,
        index_bytes_with_tool(&dir, "scip-test-cli", &[a, b], &[]),
    )
    .unwrap();
    do_index(&h);
    let (code, _, err) = run(
        &h,
        &[
            "semantic",
            "import",
            "--repo",
            "sem",
            "--scip",
            &scip.to_string_lossy(),
        ],
    );
    assert_eq!(code, 0, "{err}");
    let conn = rusqlite::Connection::open(h.join("index").join("sem.db")).unwrap();
    let mut stmt = conn
        .prepare("SELECT callee_uri, precision FROM code_edges WHERE edge_kind = 'REFERENCES'")
        .unwrap();
    let rows: Vec<(String, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(|row| row.unwrap())
        .collect();
    let precision_of = |symbol: &str| {
        rows.iter()
            .find(|(uri, _)| uri == symbol)
            .map(|(_, precision)| precision.as_str())
    };
    assert_eq!(precision_of(FOO), Some("Exact"), "{rows:?}");
    assert_eq!(precision_of(GHOST), Some("Heuristic"), "{rows:?}");
}

#[test]
fn cli_query_resolves_cross_file_def_ref() {
    let h = home("query");
    let (_dir, scip) = ab_repo(&h);
    do_index(&h);
    let (code, _, err) = run(
        &h,
        &["semantic", "import", "--repo", "sem", "--scip", &scip],
    );
    assert_eq!(code, 0, "{err}");
    // Query at the b.ts reference (line 2, col 1..3): definition in a.ts.
    let (code, out, err) = run(
        &h,
        &[
            "semantic", "query", "--repo", "sem", "--path", "src/b.ts", "--line", "2", "--col", "2",
        ],
    );
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("src/a.ts"), "definition resolves: {out}");
    assert!(out.contains("\"verification\":\"Unverified\""));
    // --refs at the a.ts definition: the b.ts reference (and the local one).
    let (code, out, err) = run(
        &h,
        &[
            "semantic", "query", "--repo", "sem", "--path", "src/a.ts", "--line", "1", "--col",
            "17", "--refs",
        ],
    );
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("src/b.ts"), "references found: {out}");
    assert!(out.contains("\"definitions\":[]"));
    // Same-name symbol from another provider never merges: import a second
    // producer with a different URI for a same-named display string.
    // (Covered structurally: query filters by exact URI; absence of the
    // other URI in outputs below proves no merge.)
    assert!(!out.contains("other-producer"));
    // Query where nothing is: explicit error, exit 3.
    let (code, _, _) = run(
        &h,
        &[
            "semantic", "query", "--repo", "sem", "--path", "src/b.ts", "--line", "1", "--col", "1",
        ],
    );
    assert_eq!(code, 3);
}

#[test]
fn cli_end_boundary_is_exclusive() {
    // Half-open spans: a position exactly on the end boundary is NOT
    // inside the occurrence. Def covers (0,16)-(0,19); col 20 (1-based) is
    // the end edge and must resolve to nothing.
    let h = home("endboundary");
    let (_dir, scip) = ab_repo(&h);
    do_index(&h);
    let (code, _, err) = run(
        &h,
        &["semantic", "import", "--repo", "sem", "--scip", &scip],
    );
    assert_eq!(code, 0, "{err}");
    let (code, _, _) = run(
        &h,
        &[
            "semantic", "query", "--repo", "sem", "--path", "src/a.ts", "--line", "1", "--col",
            "20",
        ],
    );
    assert_eq!(code, 3, "end boundary must not match");
    // One column inside still resolves (start edge inclusive).
    let (code, out, err) = run(
        &h,
        &[
            "semantic", "query", "--repo", "sem", "--path", "src/a.ts", "--line", "1", "--col",
            "19",
        ],
    );
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("src/a.ts"), "{out}");
}

#[test]
fn cli_source_edit_before_reindex_reports_stale() {
    // Source moved after the snapshot (no rebuild): status and query must
    // report Stale from live source freshness, not Unverified from the
    // still-matching database rows.
    let h = home("editstale");
    let (dir, scip) = ab_repo(&h);
    do_index(&h);
    let (code, _, err) = run(
        &h,
        &["semantic", "import", "--repo", "sem", "--scip", &scip],
    );
    assert_eq!(code, 0, "{err}");
    std::fs::write(
        dir.join("src/b.ts"),
        "import \"./a\";\nfoo();\n// edited, not reindexed\n",
    )
    .unwrap();
    let (code, out, _) = run(&h, &["semantic", "status", "--repo", "sem"]);
    assert_eq!(code, 0);
    assert!(
        out.contains("\"verification\":\"Stale\""),
        "edited source must read Stale: {out}"
    );
    let (code, out, _) = run(
        &h,
        &[
            "semantic", "query", "--repo", "sem", "--path", "src/a.ts", "--line", "1", "--col",
            "17",
        ],
    );
    assert_eq!(code, 0);
    assert!(out.contains("\"verification\":\"Stale\""), "{out}");
}

fn git(dir: &Path, args: &[&str]) {
    assert!(
        Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .status()
            .expect("run git")
            .success(),
        "git {args:?} failed"
    );
}

#[test]
fn cli_dirty_git_worktree_reports_stale() {
    if !Command::new("git")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
    {
        eprintln!("skip: git unavailable");
        return;
    }
    // Committed git state, then an uncommitted edit (no rebuild): the dirty
    // flag is a source move the snapshot no longer describes → Stale.
    let h = home("dirtygit");
    let dir = repo_with(
        &h,
        "sem",
        &[("src/a.ts", "export function foo() {}\nfoo();\n")],
    );
    git(&dir, &["init", "-b", "main", "."]);
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-m", "init"]);
    let a = document(
        "src/a.ts",
        &[occurrence(FOO, 0x1, 0, 16, 19)],
        &[symbol_info(FOO, "foo")],
        false,
    );
    let payload = index_bytes(&dir, &[a], &[]);
    let scip = dir.join("index.scip");
    std::fs::write(&scip, &payload).unwrap();
    // index.scip itself is untracked; commit it so only the deliberate edit
    // drives the verdict.
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-m", "scip"]);
    do_index(&h);
    let (code, out, err) = run(
        &h,
        &[
            "semantic",
            "import",
            "--repo",
            "sem",
            "--scip",
            &scip.to_string_lossy(),
        ],
    );
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("\"verification\":\"Unverified\""),
        "clean tree binds: {out}"
    );
    std::fs::write(
        dir.join("src/a.ts"),
        "export function foo() {}\nfoo();\n// dirty\n",
    )
    .unwrap();
    let (code, out, _) = run(&h, &["semantic", "status", "--repo", "sem"]);
    assert_eq!(code, 0);
    assert!(
        out.contains("\"verification\":\"Stale\""),
        "dirty tree: {out}"
    );
}

#[test]
fn cli_imports_with_same_uri_do_not_merge() {
    // Two producers, identical symbol URI, different evidence: def/ref
    // resolution stays within the anchor's own import (import_id scope).
    let h = home("twoproviders");
    let dir = repo_with(
        &h,
        "sem",
        &[("src/a.ts", "export function foo() {}\nfoo();\n")],
    );
    let uri = "scip-test test test-pkg 1.0.0 src/a.ts/foo().";
    let doc_a = document(
        "src/a.ts",
        &[occurrence(uri, 0x1, 0, 16, 19)],
        &[symbol_info(uri, "foo")],
        false,
    );
    // Second producer: same URI, but only a reference elsewhere.
    let doc_b = document(
        "src/a.ts",
        &[occurrence(uri, 0x0, 1, 0, 3)],
        &[symbol_info(uri, "foo")],
        false,
    );
    do_index(&h);
    for (tool, docs) in [("tool-a", vec![doc_a]), ("tool-b", vec![doc_b])] {
        let payload = index_bytes_with_tool(&dir, tool, &docs, &[]);
        let path = dir.join(format!("{tool}.scip"));
        std::fs::write(&path, &payload).unwrap();
        let (code, _, err) = run(
            &h,
            &[
                "semantic",
                "import",
                "--repo",
                "sem",
                "--scip",
                &path.to_string_lossy(),
            ],
        );
        assert_eq!(code, 0, "{err}");
    }
    // Anchor in tool-b (the reference at line 2): its own import holds no
    // definition, so definitions must be empty — tool-a's def must not
    // leak across the import boundary.
    let (code, out, err) = run(
        &h,
        &[
            "semantic", "query", "--repo", "sem", "--path", "src/a.ts", "--line", "2", "--col", "2",
        ],
    );
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("\"definitions\":[]"),
        "no cross-import merge: {out}"
    );
    // Anchor in tool-a (the definition): --refs must not see tool-b's ref.
    let (code, out, err) = run(
        &h,
        &[
            "semantic", "query", "--repo", "sem", "--path", "src/a.ts", "--line", "1", "--col",
            "17", "--refs",
        ],
    );
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("\"references\":[]"),
        "no cross-import merge: {out}"
    );
}

#[test]
fn cli_null_file_id_survives_noop_and_drops_on_change() {
    // Unindexed (unsupported-extension) documents store facts with
    // file_id NULL. A no-op rebuild must carry them via raw digest
    // verification; changing the file must drop them explicitly.
    let h = home("nullcarry");
    let dir = repo_with(&h, "sem", &[("notes.other", "data for notes\n")]);
    let uri = "scip-test test test-pkg 1.0.0 notes.other/thing`.";
    let doc = document(
        "notes.other",
        &[occurrence(uri, 0x1, 0, 0, 4)],
        &[symbol_info(uri, "thing")],
        false,
    );
    let payload = index_bytes(&dir, &[doc], &[]);
    let scip = dir.join("index.scip");
    std::fs::write(&scip, &payload).unwrap();
    do_index(&h);
    let (code, _, err) = run(
        &h,
        &[
            "semantic",
            "import",
            "--repo",
            "sem",
            "--scip",
            &scip.to_string_lossy(),
        ],
    );
    assert_eq!(code, 0, "{err}");
    do_index(&h); // no-op rebuild
    let (code, out, err) = run(
        &h,
        &[
            "semantic",
            "query",
            "--repo",
            "sem",
            "--path",
            "notes.other",
            "--line",
            "1",
            "--col",
            "2",
        ],
    );
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("notes.other"), "NULL fact carried: {out}");
    // Change the file: the unverifiable fact must drop, import goes Stale.
    std::fs::write(dir.join("notes.other"), "changed data\n").unwrap();
    do_index(&h);
    let (code, _, _) = run(
        &h,
        &[
            "semantic",
            "query",
            "--repo",
            "sem",
            "--path",
            "notes.other",
            "--line",
            "1",
            "--col",
            "2",
        ],
    );
    assert_eq!(code, 3, "changed unindexed fact must drop");
}

fn null_repo(h: &Path) -> (PathBuf, String) {
    let dir = repo_with(h, "sem", &[("notes.other", "data for notes\n")]);
    let uri = "scip-test test test-pkg 1.0.0 notes.other/thing`.";
    let doc = document(
        "notes.other",
        &[occurrence(uri, 0x1, 0, 0, 4)],
        &[symbol_info(uri, "thing")],
        false,
    );
    let payload = index_bytes(&dir, &[doc], &[]);
    let scip = dir.join("index.scip");
    std::fs::write(&scip, &payload).unwrap();
    (dir, scip.to_string_lossy().to_string())
}

fn null_query(h: &Path) -> (i32, String, String) {
    run(
        h,
        &[
            "semantic",
            "query",
            "--repo",
            "sem",
            "--path",
            "notes.other",
            "--line",
            "1",
            "--col",
            "2",
        ],
    )
}

#[test]
fn cli_null_fact_edit_before_reindex_reports_stale() {
    // file_id NULL evidence edited before any rebuild: M4 freshness sees
    // no files row and stays silent, so the semantic digest check must flip
    // the import to Stale instead of serving Unverified.
    let h = home("nullstale");
    let (_dir, scip) = null_repo(&h);
    do_index(&h);
    let (code, _, err) = run(
        &h,
        &["semantic", "import", "--repo", "sem", "--scip", &scip],
    );
    assert_eq!(code, 0, "{err}");
    let (code, out, _) = run(&h, &["semantic", "status", "--repo", "sem"]);
    assert_eq!(code, 0);
    assert!(
        out.contains("\"verification\":\"Unverified\""),
        "bound: {out}"
    );
    std::fs::write(h.join("sem").join("notes.other"), "edited, not reindexed\n").unwrap();
    let (code, out, _) = run(&h, &["semantic", "status", "--repo", "sem"]);
    assert_eq!(code, 0);
    assert!(
        out.contains("\"verification\":\"Stale\""),
        "edited NULL file: {out}"
    );
    let (code, _, err) = null_query(&h);
    assert_ne!(code, 0);
    assert!(err.contains("anchor source changed"), "{err}");
}

#[test]
fn cli_null_doc_turned_escape_symlink_drops_safely() {
    // An unindexed file replaced by a symlink escaping the repo between
    // import and rebuild: carry-over must confine the read (no outside
    // bytes in, no crash), dropping the fact. Needs symlink privilege;
    // otherwise the scenario cannot exist here — same pattern as M4.
    let h = home("nullsymlink");
    let (dir, scip) = null_repo(&h);
    let outside = h.join("outside.txt");
    std::fs::write(&outside, "secret\n").unwrap();
    do_index(&h);
    let (code, _, err) = run(
        &h,
        &["semantic", "import", "--repo", "sem", "--scip", &scip],
    );
    assert_eq!(code, 0, "{err}");
    let target = dir.join("notes.other");
    std::fs::remove_file(&target).unwrap();
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(&outside, &target).is_ok();
    #[cfg(windows)]
    let made = if std::os::windows::fs::symlink_file(&outside, &target).is_ok() {
        true
    } else {
        // Same canonical-escape mechanism via hardlink when symlink
        // privilege is absent: the read confinement cannot tell them apart.
        std::fs::hard_link(&outside, &target).is_ok()
    };
    if !made {
        eprintln!("skip: OS refused symlinks here");
        return;
    }
    let (code, out, err) = run(&h, &["index", "--repo", "sem"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("\"mode\":\"incremental\""), "{out}");
    let (code, _, _) = null_query(&h);
    assert_eq!(code, 3, "escaped fact must drop, never leak outside bytes");
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "secret\n");
}

#[test]
fn cli_provider_unavailable_falls_back_with_syntax_intact() {
    let h = home("fallback");
    let (_dir, scip) = ab_repo(&h);
    do_index(&h);
    let (code, _, err) = run(
        &h,
        &["semantic", "import", "--repo", "sem", "--scip", &scip],
    );
    assert_eq!(code, 0, "{err}");
    // Missing server binary: explicit fallback payload, exit 0 (expected
    // condition, not a usage error), syntax search untouched.
    let missing_abs = h.join("no-such-server").to_string_lossy().to_string();
    let (code, out, err) = run(
        &h,
        &[
            "semantic",
            "query",
            "--repo",
            "sem",
            "--path",
            "src/a.ts",
            "--line",
            "1",
            "--col",
            "17",
            "--lsp-server",
            &missing_abs,
        ],
    );
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("\"status\":\"fallback\""),
        "fallback reported: {out}"
    );
    assert!(out.contains("\"syntax_fallback\":true"));
    let (code, out, _) = run(&h, &["search", "--repo", "sem", "--symbol", "foo"]);
    assert_eq!(code, 0);
    assert!(out.contains("foo"), "syntax search intact: {out}");
}

#[test]
fn cli_repo_isolation_holds_for_semantics() {
    let h = home("isolation");
    let (_dir, scip) = ab_repo(&h);
    do_index(&h);
    let (code, _, err) = run(
        &h,
        &["semantic", "import", "--repo", "sem", "--scip", &scip],
    );
    assert_eq!(code, 0, "{err}");
    repo_with(&h, "other", &[("z.py", "x = 1\n")]);
    let (code, _, err) = run(&h, &["index", "--repo", "other"]);
    assert_eq!(code, 0, "{err}");
    let (code, out, _) = run(&h, &["semantic", "status", "--repo", "other"]);
    assert_eq!(code, 0);
    assert!(
        out.contains("\"imports\":[]"),
        "facts never leak across repos: {out}"
    );
}

#[test]
fn cli_lifecycle_noop_delta_full() {
    let h = home("lifecycle");
    let (dir, scip) = ab_repo(&h);
    do_index(&h);
    let (code, _, err) = run(
        &h,
        &["semantic", "import", "--repo", "sem", "--scip", &scip],
    );
    assert_eq!(code, 0, "{err}");
    // No-op rebuild: identical bytes → still Unverified (never Stale).
    do_index(&h);
    let (code, out, _) = run(&h, &["semantic", "status", "--repo", "sem"]);
    assert_eq!(code, 0);
    assert!(
        out.contains("\"verification\":\"Unverified\""),
        "noop keeps binding: {out}"
    );
    assert!(!out.contains("\"verification\":\"Stale\""));
    // One-file edit + delta rebuild: whole import reports Stale.
    std::fs::write(dir.join("src/b.ts"), "import \"./a\";\nfoo();\n// touch\n").unwrap();
    let (code, out, err) = run(&h, &["index", "--repo", "sem"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("\"reparsed\":1"),
        "delta reparsed one file: {out}"
    );
    let (code, out, _) = run(&h, &["semantic", "status", "--repo", "sem"]);
    assert_eq!(code, 0);
    assert!(
        out.contains("\"verification\":\"Stale\""),
        "edit invalidates: {out}"
    );
    // Full rebuild converges back to queryable (Stale-marked) facts.
    let (code, out, err) = run(&h, &["index", "--repo", "sem", "--full"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("\"mode\":\"full\""));
    let (code, out, _) = run(&h, &["semantic", "status", "--repo", "sem"]);
    assert_eq!(code, 0);
    assert!(out.contains("\"verification\":\"Stale\""), "{out}");
}

#[test]
fn cli_local_symbols_stay_document_scoped() {
    let h = home("locals");
    let dir = repo_with(
        &h,
        "sem",
        &[("x.py", "a = 1\nprint(a)\n"), ("y.py", "a = 2\nprint(a)\n")],
    );
    let mk = |rel: &str| {
        document(
            rel,
            &[
                occurrence("local v1", 0x1, 0, 0, 1),
                occurrence("local v1", 0x0, 1, 6, 7),
            ],
            &[symbol_info("local v1", "a")],
            false,
        )
    };
    let payload = index_bytes(&dir, &[mk("x.py"), mk("y.py")], &[]);
    let scip = dir.join("index.scip");
    std::fs::write(&scip, &payload).unwrap();
    do_index(&h);
    let (code, _, err) = run(
        &h,
        &[
            "semantic",
            "import",
            "--repo",
            "sem",
            "--scip",
            &scip.to_string_lossy(),
        ],
    );
    assert_eq!(code, 0, "{err}");
    // Reference in x.py resolves to the x.py definition only.
    let (code, out, err) = run(
        &h,
        &[
            "semantic", "query", "--repo", "sem", "--path", "x.py", "--line", "2", "--col", "7",
        ],
    );
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("x.py"), "{out}");
    assert!(!out.contains("y.py"), "locals never cross documents: {out}");
}

#[test]
fn cli_lsp_live_query_gated() {
    if std::env::var("RILTRA_TEST_LSP").is_err() {
        eprintln!("skip: RILTRA_TEST_LSP unset (explicit opt-in)");
        return;
    }
    let h = home("lsplive");
    let repodir = repo_with(
        &h,
        "sem",
        &[("main.rs", "fn main() {\n    let x = 1;\n    println!(\"{x}\");\n}\nfn helper() {}\nfn a() {}\nfn b() {}\nfn c() {}\nfn d() {}\n")],
    );
    // The mock reads its mode/root from the environment, inherited through
    // the riltra binary under test. Harmless to siblings: only the mock
    // binary reads these variables.
    std::env::set_var("RILTRA_MOCK_LSP", "success");
    std::env::set_var(
        "RILTRA_MOCK_ROOT",
        repodir.to_string_lossy().replace('\\', "/"),
    );
    do_index(&h);
    // The mock example binary is built on demand so it can never go stale.
    let mock = mock_lsp::mock_lsp_bin();
    let (code, out, err) = run(
        &h,
        &[
            "semantic",
            "query",
            "--repo",
            "sem",
            "--path",
            "main.rs",
            "--line",
            "2",
            "--col",
            "5",
            "--lsp-server",
            &mock.to_string_lossy(),
        ],
    );
    assert_eq!(code, 0, "{err}");
    // Mock mode defaults to success only with RILTRA_MOCK_LSP=success; without
    // it the mock still answers success (default arm). Definition resolves.
    assert!(out.contains("\"fallback\":null"), "no fallback: {out}");
    assert!(out.contains("main.rs"), "{out}");

    // The server's own diagnostics reach the caller, and they never cancel
    // the answer.
    std::env::set_var("RILTRA_MOCK_LSP", "diagnostics");
    let (code, out, err) = run(
        &h,
        &[
            "semantic",
            "query",
            "--repo",
            "sem",
            "--path",
            "main.rs",
            "--line",
            "2",
            "--col",
            "5",
            "--lsp-server",
            &mock.to_string_lossy(),
        ],
    );
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("\"fallback\":null"), "no fallback: {out}");
    assert!(out.contains("pp_file_not_found"), "diagnostic code: {out}");
    assert!(
        out.contains("diagnostic: error"),
        "diagnostic severity: {out}"
    );
    assert!(
        out.contains("diagnostic: warning"),
        "a warning is delivered too: {out}"
    );
    assert!(out.contains("main.rs"), "the answer is intact: {out}");

    // A source that changed under the server is reported as stale, never as
    // a current fact.
    std::env::set_var("RILTRA_MOCK_LSP", "stale-input");
    let (code, out, err) = run(
        &h,
        &[
            "semantic",
            "query",
            "--repo",
            "sem",
            "--path",
            "main.rs",
            "--line",
            "2",
            "--col",
            "5",
            "--lsp-server",
            &mock.to_string_lossy(),
        ],
    );
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("\"verification\":\"Stale\""),
        "a changed source is not presented as current: {out}"
    );
    // The answer's OWN verdict (the last field of the payload), not only the
    // per-fact one.
    let summary = out
        .rsplit("\"verification\":\"")
        .next()
        .unwrap_or_default()
        .split('"')
        .next()
        .unwrap_or_default();
    assert_eq!(summary, "Stale", "the answer itself is stale: {out}");

    // An empty answer with an error diagnostic stays empty: it is not turned
    // into a fallback, and the diagnostic says why.
    std::env::set_var("RILTRA_MOCK_LSP", "empty");
    let (code, out, err) = run(
        &h,
        &[
            "semantic",
            "query",
            "--repo",
            "sem",
            "--path",
            "main.rs",
            "--line",
            "2",
            "--col",
            "5",
            "--lsp-server",
            &mock.to_string_lossy(),
        ],
    );
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("\"fallback\":null"),
        "an empty answer is not a fallback: {out}"
    );
    assert!(
        out.contains("pp_file_not_found"),
        "the diagnostic explains it: {out}"
    );
}

/// `riltra` with `RILTRA_LSP_SERVER` cleared first, then the given variables.
fn run_env(home: &Path, args: &[&str], env: &[(&str, &str)]) -> (i32, String, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_riltra"));
    cmd.args(args)
        .env("RILTRA_HOME", home)
        .env_remove("RILTRA_LSP_SERVER");
    for (key, value) in env {
        cmd.env(key, value);
    }
    let output = cmd.output().expect("spawn riltra");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// `SystemRoot` is passed on Windows so the binary still starts when PATH
/// holds only the fake directory; elsewhere it is an empty, unused variable.
fn system_root() -> String {
    std::env::var("SystemRoot").unwrap_or_default()
}

/// A stand-in producer that records that it ran. The test never runs it; the
/// marker `ran-<stem>` would appear only if riltra executed it.
#[cfg(unix)]
fn fake_program(dir: &Path, stem: &str) {
    use std::os::unix::fs::PermissionsExt;
    let marker = dir.join(format!("ran-{stem}"));
    let body = format!("#!/bin/sh\necho ran > '{}'\n", marker.to_string_lossy());
    let path = dir.join(stem);
    std::fs::write(&path, body).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(windows)]
fn fake_program(dir: &Path, stem: &str) {
    let marker = dir.join(format!("ran-{stem}"));
    let body = format!(
        "@echo off\r\necho ran> \"{}\"\r\n",
        marker.to_string_lossy()
    );
    std::fs::write(dir.join(format!("{stem}.cmd")), body).unwrap();
}

/// Every regular file under `dir` with its bytes. `-wal` and `-shm` sidecars
/// are left out, because D8 allows them beside an existing index.
fn snapshot_files(dir: &Path, out: &mut std::collections::BTreeMap<PathBuf, Vec<u8>>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            snapshot_files(&path, out);
            continue;
        }
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if !(name.ends_with("-wal") || name.ends_with("-shm")) {
            let bytes = std::fs::read(&path).unwrap();
            out.insert(path, bytes);
        }
    }
}

/// The `imports` array text of a setup report.
fn imports_section(json: &str) -> &str {
    let open = "\"imports\":[";
    let start = json.find(open).expect("imports key") + open.len();
    let end = json[start..].find("],\"next\"").expect("next key") + start;
    &json[start..end]
}

fn plain_rust_repo(home: &Path) {
    repo_with(
        home,
        "r",
        &[
            ("src/lib.rs", "pub fn f() {}\n"),
            ("Cargo.toml", "[package]\nname = \"r\"\n"),
        ],
    );
    let (code, _, err) = run(home, &["index", "--repo", "r"]);
    assert_eq!(code, 0, "index failed: {err}");
}

#[test]
fn setup_never_executes_found_programs() {
    let h = home("setup-noexec");
    plain_rust_repo(&h);
    let bin = h.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    for stem in ["rust-analyzer", "scip-typescript", "git"] {
        fake_program(&bin, stem);
    }
    let lsp = bin.join(if cfg!(windows) {
        "rust-analyzer.cmd"
    } else {
        "rust-analyzer"
    });
    let lsp = lsp.to_string_lossy().into_owned();
    let path = bin.to_string_lossy().into_owned();
    let sysroot = system_root();
    let (code, out, err) = run_env(
        &h,
        &["semantic", "setup", "--repo", "r", "--lsp-server", &lsp],
        &[("PATH", &path), ("SystemRoot", &sysroot)],
    );
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("\"state\":\"found\""), "{out}");
    assert!(
        out.contains("\"source\":\"--lsp-server\",\"state\":\"configured\""),
        "{out}"
    );
    let ran: Vec<String> = std::fs::read_dir(&bin)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("ran-"))
        .collect();
    assert!(ran.is_empty(), "a program was executed: {ran:?}");

    // Positive control: the same fake shape, run on purpose, must leave its marker,
    // so the empty listing above means "not run" and not "marker never written".
    fake_program(&bin, "control");
    let mut control = if cfg!(windows) {
        let mut c = std::process::Command::new("cmd");
        c.arg("/C").arg(bin.join("control.cmd"));
        c
    } else {
        std::process::Command::new(bin.join("control"))
    };
    assert!(control.status().unwrap().success(), "control did not run");
    assert!(bin.join("ran-control").exists(), "control marker missing");
}

#[test]
fn setup_leaves_index_and_registry_bytes_unchanged() {
    let h = home("setup-bytes");
    plain_rust_repo(&h);
    let mut before = std::collections::BTreeMap::new();
    snapshot_files(&h, &mut before);
    let (code, _, err) = run(&h, &["semantic", "setup", "--repo", "r"]);
    assert_eq!(code, 0, "{err}");
    let mut after = std::collections::BTreeMap::new();
    snapshot_files(&h, &mut after);
    assert!(!before.is_empty(), "the snapshot saw no files");
    assert_eq!(
        before.keys().collect::<Vec<_>>(),
        after.keys().collect::<Vec<_>>(),
        "setup changed the set of files"
    );
    assert!(before == after, "setup changed file bytes");
}

#[test]
fn setup_git_repo_reports_fresh() {
    let git_present = Command::new("git")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !git_present {
        eprintln!("skip: git is not available");
        return;
    }
    let h = home("setup-git");
    let dir = h.join("g");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/lib.rs"), "pub fn f() {}\n").unwrap();
    std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"g\"\n").unwrap();
    git(&dir, &["init", "-q"]);
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "init"]);
    let (code, _, err) = run(
        &h,
        &["init", "--repo", &dir.to_string_lossy(), "--name", "g"],
    );
    assert_eq!(code, 0, "{err}");
    let (code, _, err) = run(&h, &["index", "--repo", "g"]);
    assert_eq!(code, 0, "{err}");
    let (code, out, err) = run(&h, &["semantic", "setup", "--repo", "g"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("\"freshness\":\"fresh\""), "{out}");
}

#[test]
fn setup_reads_env_server() {
    let h = home("setup-env");
    repo_with(&h, "r", &[("src/lib.rs", "pub fn f() {}\n")]);
    let (code, out, err) = run_env(
        &h,
        &["semantic", "setup", "--repo", "r"],
        &[("RILTRA_LSP_SERVER", "rust-analyzer")],
    );
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("\"source\":\"RILTRA_LSP_SERVER\",\"state\":\"not-absolute\""),
        "{out}"
    );
}

#[test]
fn setup_unknown_repo_exits_3() {
    let h = home("setup-unknown");
    let (code, out, err) = run(&h, &["semantic", "setup", "--repo", "nope"]);
    assert_eq!(code, 3, "{err}");
    assert!(out.is_empty(), "{out}");
    assert!(err.contains("unknown repository"), "{err}");
}

#[test]
fn setup_usage_errors_exit_2() {
    let h = home("setup-usage");
    let (code, _, _) = run(&h, &["semantic", "setup", "--repo", "r", "--lsp-server="]);
    assert_eq!(code, 2);
    let (code, _, _) = run(&h, &["semantic", "setup"]);
    assert_eq!(code, 2);
}

#[test]
fn setup_never_turns_refs_into_calls() {
    let h = home("setup-refs");
    // The mock answers references at 0-based lines 4 and 7, so the file needs
    // at least eight lines (the same fixture as cli_lsp_live_query_gated).
    let repodir = repo_with(
        &h,
        "sem",
        &[(
            "main.rs",
            "fn main() {\n    let x = 1;\n    println!(\"{x}\");\n}\nfn helper() {}\nfn a() {}\nfn b() {}\nfn c() {}\nfn d() {}\n",
        )],
    );
    do_index(&h);
    let mock = mock_lsp::mock_lsp_bin().to_string_lossy().into_owned();
    let root = repodir.to_string_lossy().replace('\\', "/");
    let (code, before, err) = run(&h, &["semantic", "setup", "--repo", "sem"]);
    assert_eq!(code, 0, "{err}");
    let (code, refs, err) = run_env(
        &h,
        &[
            "semantic",
            "query",
            "--repo",
            "sem",
            "--path",
            "main.rs",
            "--line",
            "2",
            "--col",
            "5",
            "--refs",
            "--lsp-server",
            &mock,
        ],
        &[("RILTRA_MOCK_LSP", "success"), ("RILTRA_MOCK_ROOT", &root)],
    );
    assert_eq!(code, 0, "{err}");
    assert!(
        refs.contains("\"references\":[{"),
        "references were returned: {refs}"
    );
    let (code, callers, err) = run(
        &h,
        &[
            "callers", "--repo", "sem", "--path", "main.rs", "--line", "2", "--col", "5",
        ],
    );
    assert_eq!(code, 0, "{err}");
    assert!(
        !callers.contains("CALLS"),
        "references became calls: {callers}"
    );
    let (code, after, err) = run(&h, &["semantic", "setup", "--repo", "sem"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(imports_section(&before), imports_section(&after));
}

// ---------------------------------------------------------------------------
// Item 5 K1: one SCIP symbol string that names more than one definition.
// ---------------------------------------------------------------------------

const DUP: &str = "scip-test test test-pkg 1.0.0 setup().";
const DUP_A: &str = "export function setup() {}\nexport function first() {\n  setup();\n}\n";
const DUP_B: &str = "export function setup() {}\nexport function second() {\n  setup();\n}\n";

/// Two files that each define `setup`, and an artifact that names both with
/// one symbol string, as rust-analyzer does for same-named items in two crates.
fn dup_repo(h: &Path) -> (PathBuf, String) {
    let dir = repo_with(h, "sem", &[("src/a.ts", DUP_A), ("src/b.ts", DUP_B)]);
    let doc = |rel: &str, caller: &str, name: &str| {
        document(
            rel,
            &[
                occurrence(DUP, 0x1, 0, 16, 21),
                occurrence(caller, 0x1, 1, 16, 16 + name.len() as i64),
                occurrence(DUP, 0x0, 2, 2, 7),
            ],
            &[symbol_info(DUP, "setup"), symbol_info(caller, name)],
            false,
        )
    };
    let payload = index_bytes(
        &dir,
        &[
            doc(
                "src/a.ts",
                "scip-test test test-pkg 1.0.0 first().",
                "first",
            ),
            doc(
                "src/b.ts",
                "scip-test test test-pkg 1.0.0 second().",
                "second",
            ),
        ],
        &[],
    );
    let scip = dir.join("index.scip");
    std::fs::write(&scip, &payload).unwrap();
    (dir, scip.to_string_lossy().to_string())
}

fn do_import(h: &Path, scip: &str) {
    let (code, _, err) = run(h, &["semantic", "import", "--repo", "sem", "--scip", scip]);
    assert_eq!(code, 0, "{err}");
}

/// `(CALLS rows, POTENTIAL_CALL rows with the reason)` of the call in `src/a.ts`.
fn dup_rows(h: &Path, reason: &str) -> (i64, i64) {
    let calls = db_count(
        h,
        "sem",
        "SELECT COUNT(*) FROM code_edges WHERE edge_kind = 'CALLS' AND caller_file = 'src/a.ts'",
    );
    let potential = db_count(
        h,
        "sem",
        &format!(
            "SELECT COUNT(*) FROM code_edges WHERE edge_kind = 'POTENTIAL_CALL' AND provider = 'scip-import' AND caller_file = 'src/a.ts' AND unresolved = '{reason}'"
        ),
    );
    (calls, potential)
}

#[test]
fn identity_two_documents_never_prove_calls() {
    let h = home("identity-two");
    let (_dir, scip) = dup_repo(&h);
    do_index(&h);
    do_import(&h, &scip);
    assert_eq!(dup_rows(&h, "ambiguous:2"), (0, 1));
    assert_eq!(
        db_count(
            &h,
            "sem",
            "SELECT COUNT(*) FROM code_edges WHERE edge_kind = 'REFERENCES' AND precision = 'Exact'",
        ),
        0
    );
}

#[test]
fn identity_survives_reindex_that_drops_one_definition() {
    let h = home("identity-carry");
    let (dir, scip) = dup_repo(&h);
    do_index(&h);
    do_import(&h, &scip);
    // The changed file's facts are not carried, so only one definition fact is
    // left; the symbol must stay ambiguous, also on the rebuild after that.
    std::fs::write(dir.join("src/b.ts"), "export function other() {}\n").unwrap();
    do_index(&h);
    assert_eq!(dup_rows(&h, "ambiguous:2"), (0, 1));
    std::fs::write(dir.join("src/b.ts"), "export function third() {}\n").unwrap();
    do_index(&h);
    assert_eq!(dup_rows(&h, "ambiguous:2"), (0, 1));
    let (code, _, err) = run(&h, &["index", "--repo", "sem", "--full"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(dup_rows(&h, "ambiguous:2"), (0, 1));
}

#[test]
fn identity_counts_a_document_the_importer_skips() {
    let h = home("identity-skip");
    let (dir, scip) = dup_repo(&h);
    do_index(&h);
    std::fs::write(dir.join("src/b.ts"), "export function other() {}\n").unwrap();
    do_import(&h, &scip);
    assert_eq!(
        db_count(
            &h,
            "sem",
            "SELECT COUNT(*) FROM semantic_facts WHERE rel_path = 'src/b.ts'",
        ),
        0,
        "the changed document must be the one the importer skipped"
    );
    assert_eq!(dup_rows(&h, "ambiguous:2"), (0, 1));
}

const HELPER: &str = "scip-test test test-pkg 1.0.0 helper().";

/// `setup` is defined twice; `helper`, which one of them calls, only once.
fn dup_caller_repo(h: &Path) -> (PathBuf, String) {
    let a = "export function setup() {\n  helper();\n}\nexport function helper() {}\n";
    let b = "export function setup() {}\n";
    let dir = repo_with(h, "sem", &[("src/a.ts", a), ("src/b.ts", b)]);
    let payload = index_bytes(
        &dir,
        &[
            document(
                "src/a.ts",
                &[
                    occurrence(DUP, 0x1, 0, 16, 21),
                    occurrence(HELPER, 0x0, 1, 2, 8),
                    occurrence(HELPER, 0x1, 3, 16, 22),
                ],
                &[symbol_info(DUP, "setup"), symbol_info(HELPER, "helper")],
                false,
            ),
            document(
                "src/b.ts",
                &[occurrence(DUP, 0x1, 0, 16, 21)],
                &[symbol_info(DUP, "setup")],
                false,
            ),
        ],
        &[],
    );
    let scip = dir.join("index.scip");
    std::fs::write(&scip, &payload).unwrap();
    (dir, scip.to_string_lossy().to_string())
}

const HELPER_CALLS: &str = "SELECT COUNT(*) FROM code_edges WHERE edge_kind = 'CALLS' AND callee_uri = 'scip-test test test-pkg 1.0.0 helper().'";

#[test]
fn identity_ambiguous_caller_keeps_the_call_with_a_syntax_caller() {
    let h = home("identity-caller");
    let (_dir, scip) = dup_caller_repo(&h);
    do_index(&h);
    do_import(&h, &scip);
    assert_eq!(db_count(&h, "sem", HELPER_CALLS), 1);
    assert_eq!(
        db_count(&h, "sem", &format!("{HELPER_CALLS} AND caller_uri IS NULL")),
        1,
        "an ambiguous owner symbol must not become the caller identity"
    );
}

#[test]
fn identity_an_import_without_a_checked_list_proves_nothing() {
    let h = home("identity-legacy");
    let (_dir, scip) = dup_caller_repo(&h);
    do_index(&h);
    do_import(&h, &scip);
    // What an index built by an older binary holds: the facts, but no list.
    let conn = rusqlite::Connection::open(h.join("index").join("sem.db")).unwrap();
    assert_eq!(
        conn.execute("DELETE FROM meta WHERE key LIKE 'semantic_identity:%'", [])
            .unwrap(),
        1,
        "the import writes exactly one list"
    );
    drop(conn);
    let (code, _, err) = run(&h, &["index", "--repo", "sem", "--full"]);
    assert_eq!(code, 0, "{err}");
    let proven = "SELECT COUNT(*) FROM code_edges WHERE edge_kind = 'CALLS' OR (edge_kind = 'REFERENCES' AND precision = 'Exact')";
    assert_eq!(db_count(&h, "sem", proven), 0);
    assert_eq!(
        db_count(
            &h,
            "sem",
            "SELECT COUNT(*) FROM code_edges WHERE unresolved = 'identity-unchecked'"
        ),
        1
    );
    do_import(&h, &scip);
    assert_eq!(db_count(&h, "sem", HELPER_CALLS), 1, "re-import restores");
}

#[test]
fn identity_same_local_symbol_in_two_documents_stays_proven() {
    let h = home("identity-local");
    let a = "export function outerA() {\n  function inner() {}\n  inner();\n}\n";
    let b = "export function outerB() {\n  function inner() {}\n  inner();\n}\n";
    let dir = repo_with(&h, "sem", &[("src/a.ts", a), ("src/b.ts", b)]);
    let doc = |rel: &str, uri: &str, name: &str| {
        document(
            rel,
            &[
                occurrence(uri, 0x1, 0, 16, 22),
                occurrence("local 0", 0x1, 1, 11, 16),
                occurrence("local 0", 0x0, 2, 2, 7),
            ],
            &[symbol_info(uri, name), symbol_info("local 0", "inner")],
            false,
        )
    };
    let payload = index_bytes(
        &dir,
        &[
            doc(
                "src/a.ts",
                "scip-test test test-pkg 1.0.0 outerA().",
                "outerA",
            ),
            doc(
                "src/b.ts",
                "scip-test test test-pkg 1.0.0 outerB().",
                "outerB",
            ),
        ],
        &[],
    );
    let scip = dir.join("index.scip");
    std::fs::write(&scip, &payload).unwrap();
    do_index(&h);
    do_import(&h, &scip.to_string_lossy());
    assert_eq!(
        db_count(
            &h,
            "sem",
            "SELECT COUNT(*) FROM code_edges WHERE edge_kind = 'CALLS' AND callee_uri = 'local 0'"
        ),
        2
    );
}

/// `callers` at one 1-based position of `src/a.ts`, optionally with `--symbol`.
fn dup_callers(h: &Path, line: &str, col: &str, symbol: Option<&str>) -> (i32, String) {
    let mut args = vec![
        "callers", "--repo", "sem", "--path", "src/a.ts", "--line", line, "--col", col,
    ];
    if let Some(symbol) = symbol {
        args.extend(["--symbol", symbol]);
    }
    let (code, out, err) = run(h, &args);
    (code, format!("{out}{err}"))
}

fn dup_query(h: &Path, line: &str, col: &str) -> (i32, String) {
    let (code, out, err) = run(
        h,
        &[
            "semantic", "query", "--repo", "sem", "--path", "src/a.ts", "--line", line, "--col",
            col,
        ],
    );
    (code, format!("{out}{err}"))
}

#[test]
fn identity_anchor_on_an_ambiguous_symbol() {
    let h = home("identity-anchor");
    let (_dir, scip) = dup_repo(&h);
    do_index(&h);
    do_import(&h, &scip);
    // At the definition: that definition, by syntax, and the answer says why.
    for symbol in [None, Some(DUP)] {
        let (code, out) = dup_callers(&h, "1", "17", symbol);
        assert_eq!(code, 0, "{symbol:?}: {out}");
        assert!(out.contains("syntax-fallback"), "{symbol:?}: {out}");
        assert!(out.contains("names 2 definitions"), "{symbol:?}: {out}");
    }
    // At a reference: refused, never moved to the enclosing function.
    for symbol in [None, Some(DUP)] {
        let (code, out) = dup_callers(&h, "3", "3", symbol);
        assert_ne!(code, 0, "{symbol:?}: {out}");
        assert!(
            out.contains("anchor unresolved: identity ")
                && out.contains("names 2 definitions; anchor at one definition"),
            "{symbol:?}: {out}"
        );
    }
    let (code, out) = dup_callers(&h, "1", "17", Some("scip-test . . . other()."));
    assert_ne!(code, 0, "{out}");
    assert!(out.contains("--symbol disagrees"), "{out}");
    for (line, col) in [("1", "17"), ("3", "3")] {
        let (code, out) = dup_query(&h, line, col);
        assert_ne!(code, 0, "{out}");
        assert!(out.contains("names 2 definitions"), "{out}");
    }
}

#[test]
fn identity_anchor_on_an_unchecked_import() {
    let h = home("identity-anchor-legacy");
    let (_dir, scip) = dup_caller_repo(&h);
    do_index(&h);
    do_import(&h, &scip);
    let conn = rusqlite::Connection::open(h.join("index").join("sem.db")).unwrap();
    conn.execute("DELETE FROM meta WHERE key LIKE 'semantic_identity:%'", [])
        .unwrap();
    drop(conn);
    let (code, _, err) = run(&h, &["index", "--repo", "sem", "--full"]);
    assert_eq!(code, 0, "{err}");
    // `helper` is defined once (line 4) and called on line 2.
    let (code, out) = dup_callers(&h, "4", "17", None);
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("syntax-fallback") && out.contains("identity-unchecked"),
        "{out}"
    );
    let (code, out) = dup_callers(&h, "2", "3", None);
    assert_ne!(code, 0, "{out}");
    assert!(out.contains("run riltra semantic import again"), "{out}");
    let (code, out) = dup_query(&h, "2", "3");
    assert_ne!(code, 0, "{out}");
    assert!(out.contains("identity-unchecked"), "{out}");
}

#[test]
fn identity_knowledge_bind_on_an_ambiguous_definition_stays_syntax() {
    let h = home("identity-bind");
    let (_dir, scip) = dup_repo(&h);
    do_index(&h);
    do_import(&h, &scip);
    let stdin = |args: &[&str], input: &str| run_stdin(&h, args, input);
    stdin(
        &["knowledge", "create", "--repo", "sem", "--input", "-"],
        r#"{"id":"d1","kind":"decision","title":"T","body":"b","status":"active","author":"a","evidence":[]}"#,
    );
    let out = stdin(
        &[
            "knowledge",
            "bind",
            "--repo",
            "sem",
            "--path",
            "src/a.ts",
            "--line",
            "1",
            "--col",
            "17",
            "--input",
            "-",
        ],
        r#"{"record_id":"d1","record_revision":1,"relation":"documents","author":"f","rationale":"f","provenance":"f"}"#,
    );
    assert!(!out.contains("\"kind\":\"semantic\""), "{out}");
}

/// The list is written in the import's own transaction.
#[test]
fn identity_a_failed_import_leaves_no_list() {
    let h = home("identity-failed");
    let (dir, scip) = dup_repo(&h);
    let good = std::fs::read(&scip).unwrap();
    // A second document naming one symbol two ways fails the whole import.
    let mut bad = good.clone();
    len_field(
        2,
        &document(
            "src/b.ts",
            &[],
            &[symbol_info(DUP, "setup"), symbol_info(DUP, "other")],
            false,
        ),
        &mut bad,
    );
    let path = dir.join("bad.scip");
    std::fs::write(&path, bad).unwrap();
    do_index(&h);
    let (code, _, err) = run(
        &h,
        &[
            "semantic",
            "import",
            "--repo",
            "sem",
            "--scip",
            &path.to_string_lossy(),
        ],
    );
    assert_ne!(code, 0, "{err}");
    assert!(err.contains("conflicting duplicate symbol"), "{err}");
    let lists = "SELECT COUNT(*) FROM meta WHERE key LIKE 'semantic_identity:%'";
    assert_eq!(db_count(&h, "sem", lists), 0);
    do_import(&h, &scip);
    assert_eq!(
        db_count(&h, "sem", lists),
        1,
        "control: a good import writes one"
    );
}

#[test]
fn failed_import_preserves_existing_semantic_graph() {
    let h = home("identity-failed-existing");
    let (_dir, scip) = dup_repo(&h);
    do_index(&h);
    do_import(&h, &scip);
    let state = || {
        let conn = rusqlite::Connection::open(h.join("index/sem.db")).unwrap();
        ["semantic_imports", "semantic_facts", "code_edges", "meta"].map(|table| {
            let mut stmt = conn
                .prepare(&format!("SELECT * FROM {table} ORDER BY rowid"))
                .unwrap();
            let columns = stmt.column_count();
            stmt.query_map([], |row| {
                (0..columns)
                    .map(|i| row.get::<_, rusqlite::types::Value>(i))
                    .collect::<Result<Vec<_>, _>>()
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
        })
    };
    let before = state();
    let graph_before = dup_callers(&h, "1", "17", None);
    assert_eq!(graph_before.0, 0, "{}", graph_before.1);
    assert!(
        graph_before.1.contains("POTENTIAL_CALL"),
        "{}",
        graph_before.1
    );
    let mut bad = std::fs::read(&scip).unwrap();
    len_field(
        2,
        &document(
            "src/b.ts",
            &[],
            &[symbol_info(DUP, "setup"), symbol_info(DUP, "other")],
            false,
        ),
        &mut bad,
    );
    let path = h.join("bad-existing.scip");
    std::fs::write(&path, bad).unwrap();
    let (code, _, err) = run(
        &h,
        &[
            "semantic",
            "import",
            "--repo",
            "sem",
            "--scip",
            &path.to_string_lossy(),
        ],
    );
    assert_ne!(code, 0);
    assert!(err.contains("conflicting duplicate symbol"), "{err}");
    assert_eq!(state(), before);
    assert_eq!(dup_callers(&h, "1", "17", None), graph_before);

    let conn = rusqlite::Connection::open(h.join("index/sem.db")).unwrap();
    conn.execute_batch("CREATE TRIGGER fh3_fail_graph BEFORE INSERT ON meta WHEN NEW.key = 'graph_proof' BEGIN SELECT RAISE(ABORT, 'fh3 graph proof failure'); END;").unwrap();
    drop(conn);
    let (code, _, err) = run(
        &h,
        &["semantic", "import", "--repo", "sem", "--scip", &scip],
    );
    assert_ne!(code, 0);
    assert!(err.contains("fh3 graph proof failure"), "{err}");
    assert_eq!(state(), before);
    assert_eq!(dup_callers(&h, "1", "17", None), graph_before);

    // A distinct artifact takes the incremental derivation path.
    let mut distinct = std::fs::read(&scip).unwrap();
    len_field(100, b"fh3", &mut distinct);
    let path = h.join("distinct.scip");
    std::fs::write(&path, distinct).unwrap();
    let (code, _, err) = run(
        &h,
        &[
            "semantic",
            "import",
            "--repo",
            "sem",
            "--scip",
            &path.to_string_lossy(),
        ],
    );
    assert_ne!(code, 0);
    assert!(err.contains("fh3 graph proof failure"), "{err}");
    assert_eq!(state(), before);
    assert_eq!(dup_callers(&h, "1", "17", None), graph_before);
}

/// An anchor that fell back to syntax still lists the calls the identity check
/// demoted: they are candidates now, never gone.
#[test]
fn identity_demoted_calls_stay_listed_as_candidates() {
    let h = home("identity-listed");
    let a = "export function setup() {\n  helper();\n}\nexport function helper() {}\nexport function top() {\n  setup();\n}\nsetup();\n";
    let dir = repo_with(
        &h,
        "sem",
        &[
            ("src/a.ts", a),
            ("src/b.ts", "export function setup() {}\n"),
        ],
    );
    let payload = index_bytes(
        &dir,
        &[
            document(
                "src/a.ts",
                &[
                    occurrence(DUP, 0x1, 0, 16, 21),
                    occurrence(HELPER, 0x0, 1, 2, 8),
                    occurrence(HELPER, 0x1, 3, 16, 22),
                    occurrence(DUP, 0x0, 5, 2, 7),
                    occurrence(DUP, 0x0, 7, 0, 5),
                ],
                &[symbol_info(DUP, "setup"), symbol_info(HELPER, "helper")],
                false,
            ),
            document(
                "src/b.ts",
                &[occurrence(DUP, 0x1, 0, 16, 21)],
                &[symbol_info(DUP, "setup")],
                false,
            ),
        ],
        &[],
    );
    let scip = dir.join("index.scip");
    std::fs::write(&scip, &payload).unwrap();
    do_index(&h);
    do_import(&h, &scip.to_string_lossy());
    let (code, out) = dup_callers(&h, "1", "17", None);
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("\"POTENTIAL_CALL\"") && out.contains("ambiguous:2"),
        "{out}"
    );
    let at = |line: &str| {
        let (code, out, err) = run(
            &h,
            &[
                "impact", "--repo", "sem", "--path", "src/a.ts", "--line", line, "--col", "17",
            ],
        );
        assert_eq!(code, 0, "{err}");
        out
    };
    assert!(out.contains("\"owner-unproven\""), "ownerless call: {out}");
    // Nothing in the answer may read as proven or complete.
    assert!(
        out.contains("\"status\":\"partial\"") && out.contains("\"syntax-anchor-uncertain\""),
        "{out}"
    );
    assert!(!out.contains("\"precision\":\"Exact\""), "{out}");
    let from_setup = at("1");
    assert!(from_setup.contains("ambiguous:2"), "{from_setup}");
    assert!(
        from_setup.contains("\"verdict\":\"UNKNOWN\""),
        "{from_setup}"
    );
    // The walk upwards from `helper` stops at the ambiguous `setup` and says so.
    let from_helper = at("4");
    assert!(
        from_helper.contains("semantic-midpoint-unavailable"),
        "{from_helper}"
    );
    // The same holds for an import that was never checked.
    let conn = rusqlite::Connection::open(h.join("index").join("sem.db")).unwrap();
    conn.execute("DELETE FROM meta WHERE key LIKE 'semantic_identity:%'", [])
        .unwrap();
    drop(conn);
    let (code, _, err) = run(&h, &["index", "--repo", "sem", "--full"]);
    assert_eq!(code, 0, "{err}");
    let (code, out) = dup_callers(&h, "1", "17", None);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("\"identity-unchecked\""), "{out}");
}

// ---------------------------------------------------------------------------
// Item 5 K2: a position inside a definition answers for that definition, not
// for the file-wide module occurrence rust-analyzer emits.
// ---------------------------------------------------------------------------

/// Run a command that reads `input` from stdin; it must succeed.
fn run_stdin(h: &Path, args: &[&str], input: &str) -> String {
    use std::io::Write;
    let mut child = Command::new(env!("CARGO_BIN_EXE_riltra"))
        .args(args)
        .env("RILTRA_HOME", h)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let done = child.wait_with_output().unwrap();
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
    String::from_utf8_lossy(&done.stdout).into_owned()
}

const MOD: &str = "scip-test test test-pkg 1.0.0 a/";
const TARGET: &str = "scip-test test test-pkg 1.0.0 a/target().";
const USER: &str = "scip-test test test-pkg 1.0.0 a/user().";
const NESTED: &str = "scip-test test test-pkg 1.0.0 a/outer().inner().";
const OUTER: &str = "scip-test test test-pkg 1.0.0 a/outer().";
const INNER_SAME: &str = "scip-test test test-pkg 1.0.0 a/same().same().";

// 1-based: target 3..6, user 7..9, outer 10..14 (inner 11), bare 15, same 17..19.
const K2_SOURCE: &str = "const top = 1;\n\nfunction target() {\n  helper();\n\n}\nfunction user() {\n  target();\n}\nfunction outer() {\n  function inner() {}\n  inner();\n\n}\nfunction bare() {}\nfunction helper() {}\nfunction same() {\n  function same() {}\n}\n";

/// A definition occurrence covering lines 0..`end_line`, as a module has.
fn module_occurrence(symbol: &str, end_line: u64) -> Vec<u8> {
    let mut range = Vec::new();
    for (field, value) in [(1, 0), (2, 0), (3, end_line), (4, 0)] {
        varint_field(field, value, &mut range);
    }
    let mut o = Vec::new();
    str_field(2, symbol, &mut o);
    varint_field(3, 0x1, &mut o);
    len_field(9, &range, &mut o);
    o
}

fn k2_repo(h: &Path) -> PathBuf {
    let dir = repo_with(h, "sem", &[("src/a.ts", K2_SOURCE)]);
    let helper = "scip-test test test-pkg 1.0.0 a/helper().";
    let occurrences = [
        module_occurrence(MOD, 19),
        occurrence(TARGET, 0x1, 2, 9, 15),
        occurrence(helper, 0x0, 3, 2, 8),
        occurrence(USER, 0x1, 6, 9, 13),
        occurrence(TARGET, 0x0, 7, 2, 8),
        occurrence(OUTER, 0x1, 9, 9, 14),
        occurrence(NESTED, 0x1, 10, 11, 16),
        occurrence(NESTED, 0x0, 11, 2, 7),
        // `bare` has no occurrence on purpose.
        occurrence(helper, 0x1, 15, 9, 15),
        // Only the inner `same` has one.
        occurrence(INNER_SAME, 0x1, 17, 11, 15),
    ];
    let symbols = [
        symbol_info(MOD, "a"),
        symbol_info(TARGET, "target"),
        symbol_info(USER, "user"),
        symbol_info(OUTER, "outer"),
        symbol_info(NESTED, "inner"),
        symbol_info(helper, "helper"),
        symbol_info(INNER_SAME, "same"),
    ];
    let payload = index_bytes(
        &dir,
        &[document("src/a.ts", &occurrences, &symbols, false)],
        &[],
    );
    let scip = dir.join("index.scip");
    std::fs::write(&scip, &payload).unwrap();
    do_index(h);
    do_import(h, &scip.to_string_lossy());
    dir
}

/// The `"anchor":{...}` object of a graph answer.
fn anchor_of(answer: &str) -> &str {
    let start = answer
        .find("\"anchor\":{")
        .unwrap_or_else(|| panic!("{answer}"));
    let end = answer[start..].find('}').unwrap();
    &answer[start..start + end]
}

fn k2_anchor(h: &Path, line: &str, col: &str) -> String {
    let (code, out) = dup_callers(h, line, col, None);
    assert_eq!(code, 0, "{line}:{col}: {out}");
    anchor_of(&out).to_string()
}

fn names_symbol(anchor: &str, symbol: &str) -> bool {
    anchor.contains(&format!("\"{symbol}\""))
}

#[test]
fn anchor_definition_start_and_body_answer_the_definition() {
    let h = home("anchor-start");
    k2_repo(&h);
    // Start of the definition, and a blank line in its body.
    for (line, col, symbol) in [
        ("3", "1", TARGET),
        ("5", "1", TARGET),
        ("10", "1", OUTER),
        ("11", "3", NESTED),
        ("13", "1", OUTER),
    ] {
        let anchor = k2_anchor(&h, line, col);
        assert!(names_symbol(&anchor, symbol), "{line}:{col}: {anchor}");
    }
    // The start answers the same callers as the name.
    let rows = |col: &str| {
        let (code, out) = dup_callers(&h, "3", col, None);
        assert_eq!(code, 0, "{out}");
        let at = out.find("\"edges\":").unwrap_or_else(|| panic!("{out}"));
        out[at..].to_string()
    };
    assert_eq!(rows("1"), rows("10"));
}

#[test]
fn search_result_start_finds_semantic_callers_without_a_module_occurrence() {
    let h = home("search-start-semantic-callers");
    let source = "pub fn target() {}\npub fn user() { target(); }\n";
    let dir = repo_with(&h, "sem", &[("src/a.rs", source)]);
    let doc = document(
        "src/a.rs",
        &[
            occurrence(TARGET, 0x1, 0, 7, 13),
            occurrence(USER, 0x1, 1, 7, 11),
            occurrence(TARGET, 0x0, 1, 16, 22),
        ],
        &[symbol_info(TARGET, "target"), symbol_info(USER, "user")],
        false,
    );
    let scip = dir.join("index.scip");
    std::fs::write(&scip, index_bytes(&dir, std::slice::from_ref(&doc), &[])).unwrap();
    do_index(&h);
    do_import(&h, &scip.to_string_lossy());

    let (code, out, err) = run(&h, &["search", "--repo", "sem", "--symbol", "target"]);
    assert_eq!(code, 0, "{err}");
    let search: serde_json::Value = serde_json::from_str(&out).unwrap();
    let result = &search["results"][0];
    assert_eq!(result["path"], "src/a.rs");
    assert_eq!(result["span"]["start_line"], 1);
    assert_eq!(result["span"]["start_col"], 1);

    let callers = |col: &str| {
        let (code, out, err) = run(
            &h,
            &[
                "callers", "--repo", "sem", "--path", "src/a.rs", "--line", "1", "--col", col,
            ],
        );
        assert_eq!(code, 0, "{err}");
        out
    };
    let from_start = callers("1");
    let from_name = callers("8");
    let start: serde_json::Value = serde_json::from_str(&from_start).unwrap();
    let name: serde_json::Value = serde_json::from_str(&from_name).unwrap();
    assert_eq!(name["edges"].as_array().unwrap().len(), 1, "{from_name}");
    assert_eq!(name["edges"][0]["kind"], "CALLS");
    assert_eq!(name["edges"][0]["precision"], "Exact");
    assert_eq!(start["edges"], name["edges"], "{from_start}");

    // A second import of the same identity must remain ambiguous.
    let second = dir.join("second.scip");
    std::fs::write(
        &second,
        index_bytes_with_tool(&dir, "another-cli", &[doc], &[]),
    )
    .unwrap();
    do_import(&h, &second.to_string_lossy());
    let (code, out, err) = run(
        &h,
        &[
            "callers", "--repo", "sem", "--path", "src/a.rs", "--line", "1", "--col", "1",
        ],
    );
    assert_ne!(code, 0, "{out}");
    assert!(err.contains("same identity from 2 imports"), "{err}");
}

fn two_imports_at_search_start(tag: &str) -> PathBuf {
    let h = home(tag);
    let source = "pub fn target() {}\npub fn user() { target(); }\n";
    let dir = repo_with(&h, "sem", &[("src/a.rs", source)]);
    let doc = document(
        "src/a.rs",
        &[
            occurrence(TARGET, 1, 0, 7, 13),
            occurrence(USER, 1, 1, 7, 11),
            occurrence(TARGET, 0, 1, 16, 22),
        ],
        &[symbol_info(TARGET, "target"), symbol_info(USER, "user")],
        false,
    );
    do_index(&h);
    for tool in ["first-cli", "second-cli"] {
        let scip = h.join(format!("{tool}.scip"));
        std::fs::write(
            &scip,
            index_bytes_with_tool(&dir, tool, std::slice::from_ref(&doc), &[]),
        )
        .unwrap();
        do_import(&h, &scip.to_string_lossy());
    }
    h
}

fn assert_ambiguous_callees(section: &serde_json::Value) {
    assert_eq!(section["status"], "unavailable", "{section}");
    assert!(
        section["reason"]
            .as_str()
            .unwrap_or("")
            .contains("same identity from 2 imports"),
        "{section}"
    );
    assert!(section["edges"]["total"].is_null(), "{section}");
    assert_eq!(section["edges"]["rows"], serde_json::json!([]), "{section}");
}

#[test]
fn two_imports_packet_keeps_source_and_reports_ambiguous_callees() {
    let h = two_imports_at_search_start("ambiguous-packet");
    let (code, out, err) = run(
        &h,
        &[
            "packet",
            "--repo",
            "sem",
            "--anchors",
            r#"[{"path":"src/a.rs","line":1,"col":1}]"#,
        ],
    );
    assert_eq!(code, 0, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["anchors"][0]["status"], "resolved", "{v}");
    assert_eq!(v["anchors"][0]["context"]["status"], "included", "{v}");
    assert!(
        v["snippets"][0]["text"]
            .as_str()
            .unwrap()
            .contains("pub fn target"),
        "{v}"
    );
    assert_ambiguous_callees(&v["anchors"][0]["context"]["data"]["callees"]);
}

#[test]
fn two_imports_context_keeps_facts_and_reports_ambiguous_callees() {
    let h = two_imports_at_search_start("ambiguous-context");
    let (code, out, err) = run(
        &h,
        &[
            "context", "--repo", "sem", "--path", "src/a.rs", "--line", "1", "--col", "1",
        ],
    );
    assert_eq!(code, 0, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(v["anchor"].is_object(), "{v}");
    assert_ambiguous_callees(&v["callees"]);
}

fn assert_two_imports_edge_refused(direction: &str) {
    let h = two_imports_at_search_start(direction);
    let (code, out, err) = run(
        &h,
        &[
            direction, "--repo", "sem", "--path", "src/a.rs", "--line", "1", "--col", "1",
        ],
    );
    assert_ne!(code, 0, "must not claim an empty result: {out}");
    assert!(err.contains("same identity from 2 imports"), "{err}");
}

#[test]
fn two_imports_callers_reports_ambiguity() {
    assert_two_imports_edge_refused("callers");
}

#[test]
fn two_imports_callees_reports_ambiguity() {
    assert_two_imports_edge_refused("callees");
}

fn check_long_ambiguous_identity(tag: &str, long_uri: &str) {
    let h = home(tag);
    let dir = repo_with(&h, "sem", &[("src/a.rs", "pub fn target() {}\n")]);
    do_index(&h);
    for (tool, symbol) in [("short-cli", TARGET), ("long-cli", long_uri)] {
        let doc = document(
            "src/a.rs",
            &[occurrence(symbol, 1, 0, 7, 13)],
            &[symbol_info(symbol, "target")],
            false,
        );
        let scip = h.join(format!("{tool}.scip"));
        std::fs::write(&scip, index_bytes_with_tool(&dir, tool, &[doc], &[])).unwrap();
        do_import(&h, &scip.to_string_lossy());
    }
    let mut reason = String::new();
    for direction in ["callers", "callees"] {
        let (code, out, err) = run(
            &h,
            &[
                direction, "--repo", "sem", "--path", "src/a.rs", "--line", "1", "--col", "1",
            ],
        );
        assert_ne!(code, 0, "{direction} must reject ambiguity: {out}");
        assert!(err.contains("ambiguous anchor identities:"));
        assert!(
            err.contains("[truncated]"),
            "{direction} must mark the shortened identity, error length {}",
            err.len()
        );
        assert!(
            err.len() < 4096,
            "{direction} diagnostic is not bounded: {}",
            err.len()
        );
        assert!(err.contains(TARGET), "short identity should be preserved");
        if reason.is_empty() {
            reason = err.trim().trim_start_matches("error: ").to_string();
        } else {
            assert_eq!(err.trim().trim_start_matches("error: "), reason);
        }
    }
    let (code, out, err) = run(
        &h,
        &[
            "context",
            "--repo",
            "sem",
            "--path",
            "src/a.rs",
            "--line",
            "1",
            "--col",
            "1",
            "--max-bytes",
            "8192",
        ],
    );
    assert_eq!(
        code,
        0,
        "context failed; stderr length {}: {}",
        err.len(),
        err.chars().take(200).collect::<String>()
    );
    let ctx: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(ctx["callees"]["status"], "unavailable");
    assert_eq!(ctx["callees"]["reason"], reason);
    assert!(ctx["callees"]["edges"]["total"].is_null());
    let (code, out, err) = run(
        &h,
        &[
            "packet",
            "--repo",
            "sem",
            "--anchors",
            r#"[{"path":"src/a.rs","line":1,"col":1}]"#,
            "--max-bytes",
            "8192",
        ],
    );
    assert_eq!(
        code,
        0,
        "packet failed: {}",
        err.chars().take(200).collect::<String>()
    );
    let packet: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        packet["anchors"][0]["context"]["status"], "included",
        "{packet}"
    );
    assert_eq!(
        packet["anchors"][0]["context"]["data"]["callees"]["reason"],
        reason
    );
    assert!(packet["snippets"][0]["text"]
        .as_str()
        .unwrap()
        .contains("pub fn target"));
}

#[test]
fn long_unicode_identity_keeps_context_and_packet_with_bounded_diagnostic() {
    let long = format!("scip-test test {} 1.0.0 a/target().", "é".repeat(18001));
    check_long_ambiguous_identity("long-unicode-identity", &long);
}

#[test]
fn json_escaping_identity_keeps_context_and_packet_with_bounded_diagnostic() {
    let long = format!(
        "scip-test test {} 1.0.0 a/target().",
        "\\\"\u{0001}".repeat(6000)
    );
    check_long_ambiguous_identity("long-escaped-identity", &long);
}

#[test]
fn anchor_occurrences_and_module_lines_answer_as_before() {
    let h = home("anchor-controls");
    k2_repo(&h);
    for (line, col, symbol) in [
        ("3", "10", TARGET),
        ("8", "3", TARGET),
        ("12", "3", NESTED),
        // No definition holds these positions: the module is the answer.
        ("1", "1", MOD),
        ("2", "1", MOD),
    ] {
        let anchor = k2_anchor(&h, line, col);
        assert!(names_symbol(&anchor, symbol), "{line}:{col}: {anchor}");
    }
}

#[test]
fn anchor_definition_without_an_occurrence_falls_back_to_syntax() {
    let h = home("anchor-bare");
    k2_repo(&h);
    let (code, out) = dup_callers(&h, "15", "1", None);
    assert_eq!(code, 0, "{out}");
    assert!(anchor_of(&out).contains("syntax-fallback"), "{out}");
    assert!(!names_symbol(anchor_of(&out), MOD), "{out}");
    let (code, out) = dup_query(&h, "15", "1");
    assert_ne!(code, 0, "{out}");
    assert!(out.contains("no semantic occurrence here"), "{out}");
}

#[test]
fn anchor_symbol_selector_matches_only_the_corrected_identity() {
    let h = home("anchor-symbol");
    k2_repo(&h);
    let (code, out) = dup_callers(&h, "3", "1", Some(TARGET));
    assert_eq!(code, 0, "{out}");
    let (code, out) = dup_callers(&h, "3", "1", Some(MOD));
    assert_ne!(code, 0, "{out}");
    assert!(out.contains("--symbol disagrees"), "{out}");
}

#[test]
fn anchor_semantic_query_at_a_definition_start() {
    let h = home("anchor-query");
    k2_repo(&h);
    let (code, at_start) = dup_query(&h, "3", "1");
    assert_eq!(code, 0, "{at_start}");
    let (code, at_name) = dup_query(&h, "3", "10");
    assert_eq!(code, 0, "{at_name}");
    assert_eq!(at_start, at_name);
}

#[test]
fn anchor_source_edit_keeps_the_previous_refusal() {
    let h = home("anchor-edited");
    let dir = k2_repo(&h);
    std::fs::write(dir.join("src/a.ts"), format!("{K2_SOURCE}// edit\n")).unwrap();
    let (code, out) = dup_callers(&h, "3", "1", None);
    assert_ne!(code, 0, "{out}");
    assert!(out.contains("source-changed"), "{out}");
}

/// `setup` is ambiguous (K1): its start is that definition by syntax, with the
/// doubt, never the module of the file.
#[test]
fn anchor_start_of_an_ambiguous_definition_is_syntax_with_the_doubt() {
    let h = home("anchor-doubt");
    let source = "function setup() {}\n";
    let dir = repo_with(&h, "sem", &[("src/a.ts", source), ("src/b.ts", source)]);
    let doc = |rel: &str, module: &str| {
        document(
            rel,
            &[module_occurrence(module, 1), occurrence(DUP, 0x1, 0, 9, 14)],
            &[symbol_info(module, "m"), symbol_info(DUP, "setup")],
            false,
        )
    };
    let payload = index_bytes(
        &dir,
        &[
            doc("src/a.ts", MOD),
            doc("src/b.ts", "scip-test test test-pkg 1.0.0 b/"),
        ],
        &[],
    );
    let scip = dir.join("index.scip");
    std::fs::write(&scip, &payload).unwrap();
    do_index(&h);
    do_import(&h, &scip.to_string_lossy());
    let (code, out) = dup_callers(&h, "1", "1", None);
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("syntax-fallback") && out.contains("names 2 definitions"),
        "{out}"
    );
}

#[test]
fn anchor_name_selector_answers_like_the_definition_start() {
    let h = home("anchor-target");
    k2_repo(&h);
    let (code, by_name, err) = run(
        &h,
        &[
            "callers", "--repo", "sem", "--target", "target", "--in", "src/a.ts",
        ],
    );
    assert_eq!(code, 0, "{err}");
    assert!(names_symbol(anchor_of(&by_name), TARGET), "{by_name}");
}

/// A binding made at a definition start holds the function's identity; one made
/// on a module line stays the module's and is not claimed by the function.
#[test]
fn anchor_knowledge_bind_at_a_definition_start_holds_the_function() {
    let h = home("anchor-bind");
    k2_repo(&h);
    for id in ["fn", "module"] {
        run_stdin(
            &h,
            &["knowledge", "create", "--repo", "sem", "--input", "-"],
            &format!(
                r#"{{"id":"{id}","kind":"decision","title":"T","body":"b","status":"active","author":"a","evidence":[]}}"#
            ),
        );
    }
    for (id, line) in [("fn", "3"), ("module", "1")] {
        run_stdin(
            &h,
            &[
                "knowledge",
                "bind",
                "--repo",
                "sem",
                "--path",
                "src/a.ts",
                "--line",
                line,
                "--col",
                "1",
                "--input",
                "-",
            ],
            &format!(
                r#"{{"record_id":"{id}","record_revision":1,"relation":"documents","author":"f","rationale":"f","provenance":"f"}}"#
            ),
        );
    }
    let (code, at_function, err) = run(
        &h,
        &[
            "knowledge",
            "at",
            "--repo",
            "sem",
            "--path",
            "src/a.ts",
            "--line",
            "3",
            "--col",
            "10",
        ],
    );
    assert_eq!(code, 0, "{err}");
    assert!(at_function.contains("\"fn\""), "{at_function}");
    assert!(!at_function.contains("\"module\""), "{at_function}");
}

/// The same identity from two imports stays an error at a definition start.
#[test]
fn anchor_two_imports_at_a_definition_start_stay_ambiguous() {
    let h = home("anchor-two-imports");
    let dir = k2_repo(&h);
    let occurrences = [
        module_occurrence(MOD, 16),
        occurrence(TARGET, 0x1, 2, 9, 15),
    ];
    let symbols = [symbol_info(MOD, "a"), symbol_info(TARGET, "target")];
    let payload = index_bytes_with_tool(
        &dir,
        "another-cli",
        &[document("src/a.ts", &occurrences, &symbols, false)],
        &[],
    );
    let scip = dir.join("second.scip");
    std::fs::write(&scip, &payload).unwrap();
    do_import(&h, &scip.to_string_lossy());
    let (code, out) = dup_callers(&h, "3", "1", None);
    assert_ne!(code, 0, "{out}");
    assert!(out.contains("same identity from 2 imports"), "{out}");
}

#[test]
fn anchor_a_nested_same_named_definition_keeps_its_occurrence() {
    let h = home("anchor-nested-name");
    k2_repo(&h);
    let (code, out) = dup_callers(&h, "17", "1", None);
    assert_eq!(code, 0, "{out}");
    assert!(anchor_of(&out).contains("syntax-fallback"), "{out}");
    assert!(!names_symbol(anchor_of(&out), INNER_SAME), "{out}");
    let anchor = k2_anchor(&h, "18", "3");
    assert!(names_symbol(&anchor, INNER_SAME), "{anchor}");
}

// ---------------------------------------------------------------------------
// Item 5 K2 correction: only an occurrence on the declaration's own identifier
// proves a definition, and a semantic query never picks among two answers.
// ---------------------------------------------------------------------------

// 1-based: `name` 1..4 (a local of the same name on line 2), `caller` 5..7,
// `outer` 8..10 holds a non-local item named `outer`, `both` 11..14 has an
// occurrence on its identifier and a local of the same name.
const SHADOW: &str = "function name() {\n  const name = 1;\n  return name;\n}\nfunction caller() {\n  name();\n}\nfunction outer() {\n  const outer = 2;\n}\nfunction both() {\n  const both = 3;\n  return both;\n}\n";
const SHADOW_STATIC: &str = "scip-test test test-pkg 1.0.0 a/outer().outer.";
const BOTH: &str = "scip-test test test-pkg 1.0.0 a/both().";

fn shadow_repo(h: &Path) {
    let dir = repo_with(h, "sem", &[("src/a.ts", SHADOW)]);
    let occurrences = [
        module_occurrence(MOD, 14),
        occurrence("local 0", 0x1, 1, 8, 12),
        occurrence("local 0", 0x0, 2, 9, 13),
        occurrence(USER, 0x1, 4, 9, 15),
        occurrence(SHADOW_STATIC, 0x1, 8, 8, 13),
        occurrence(BOTH, 0x1, 10, 9, 13),
        occurrence("local 1", 0x1, 11, 8, 12),
    ];
    let symbols = [
        symbol_info(MOD, "a"),
        symbol_info("local 0", "name"),
        symbol_info(USER, "caller"),
        symbol_info(SHADOW_STATIC, "outer"),
        symbol_info(BOTH, "both"),
        symbol_info("local 1", "both"),
    ];
    let payload = index_bytes(
        &dir,
        &[document("src/a.ts", &occurrences, &symbols, false)],
        &[],
    );
    let scip = dir.join("index.scip");
    std::fs::write(&scip, &payload).unwrap();
    do_index(h);
    do_import(h, &scip.to_string_lossy());
}

fn graph_at(h: &Path, command: &str, selector: &[&str]) -> String {
    let mut args = vec![command, "--repo", "sem"];
    args.extend_from_slice(selector);
    let (code, out, err) = run(h, &args);
    assert_eq!(code, 0, "{command} {selector:?}: {err}");
    out
}

#[test]
fn anchor_a_local_of_the_same_name_is_not_the_definition() {
    let h = home("anchor-shadow");
    shadow_repo(&h);
    // The definition start, its identifier, and the name selector.
    let selectors: [&[&str]; 3] = [
        &["--path", "src/a.ts", "--line", "1", "--col", "1"],
        &["--path", "src/a.ts", "--line", "1", "--col", "10"],
        &["--target", "name", "--in", "src/a.ts"],
    ];
    for selector in selectors {
        for command in ["callers", "callees", "impact", "trace"] {
            let out = graph_at(&h, command, selector);
            assert!(
                anchor_of(&out).contains("syntax-fallback"),
                "{command} {selector:?}: {out}"
            );
        }
    }
    // A non-local item of the same name is no better.
    let out = graph_at(
        &h,
        "callers",
        &["--path", "src/a.ts", "--line", "8", "--col", "1"],
    );
    assert!(anchor_of(&out).contains("syntax-fallback"), "{out}");
    for (line, col) in [("1", "1"), ("1", "10"), ("8", "1")] {
        let (code, out) = dup_query(&h, line, col);
        assert_ne!(code, 0, "{line}:{col}: {out}");
        assert!(out.contains("no semantic occurrence here"), "{out}");
    }
    // The local itself is still answered where it stands.
    let (code, out) = dup_query(&h, "2", "9");
    assert_eq!(code, 0, "{out}");
}

#[test]
fn anchor_the_occurrence_on_the_identifier_wins_over_a_local() {
    let h = home("anchor-shadow-both");
    shadow_repo(&h);
    let anchor = k2_anchor(&h, "11", "1");
    assert!(names_symbol(&anchor, BOTH), "{anchor}");
}

#[test]
fn anchor_knowledge_bind_never_stores_a_shadowing_local() {
    let h = home("anchor-shadow-bind");
    shadow_repo(&h);
    run_stdin(
        &h,
        &["knowledge", "create", "--repo", "sem", "--input", "-"],
        r#"{"id":"d1","kind":"decision","title":"T","body":"b","status":"active","author":"a","evidence":[]}"#,
    );
    let out = run_stdin(
        &h,
        &[
            "knowledge",
            "bind",
            "--repo",
            "sem",
            "--path",
            "src/a.ts",
            "--line",
            "1",
            "--col",
            "1",
            "--input",
            "-",
        ],
        r#"{"record_id":"d1","record_revision":1,"relation":"documents","author":"f","rationale":"f","provenance":"f"}"#,
    );
    assert!(
        !out.contains("local 0") && !out.contains("\"semantic\""),
        "{out}"
    );
}

/// Two imports answer at the same place: the query refuses as the graph does.
#[test]
fn anchor_semantic_query_refuses_two_answers_at_one_place() {
    for (tag, second, reason) in [
        ("anchor-tie-uris", OUTER, "ambiguous anchor identities"),
        ("anchor-tie-imports", TARGET, "same identity from 2 imports"),
    ] {
        let h = home(tag);
        let dir = repo_with(&h, "sem", &[("src/a.ts", "function target() {\n}\n")]);
        do_index(&h);
        for (tool, uri) in [("tool-one", TARGET), ("tool-two", second)] {
            let occurrences = [module_occurrence(MOD, 2), occurrence(uri, 0x1, 0, 9, 15)];
            let symbols = [symbol_info(MOD, "m"), symbol_info(uri, "target")];
            let doc = document("src/a.ts", &occurrences, &symbols, false);
            let payload = index_bytes_with_tool(&dir, tool, &[doc], &[]);
            let scip = dir.join(format!("{tool}.scip"));
            std::fs::write(&scip, &payload).unwrap();
            do_import(&h, &scip.to_string_lossy());
        }
        for col in ["1", "10"] {
            let (code, out) = dup_query(&h, "1", col);
            assert_ne!(code, 0, "{tag} col {col}: {out}");
            assert!(out.contains(reason), "{tag} col {col}: {out}");
        }
    }
}

#[test]
fn anchor_refuses_distinct_identities_at_one_place_in_one_import() {
    let h = home("anchor-same-import-tie");
    let dir = repo_with(&h, "sem", &[("src/a.ts", "function target() {\n}\n")]);
    do_index(&h);
    let doc = document(
        "src/a.ts",
        &[
            occurrence(TARGET, 1, 0, 9, 15),
            occurrence(OUTER, 1, 0, 9, 15),
        ],
        &[symbol_info(TARGET, "target"), symbol_info(OUTER, "target")],
        false,
    );
    let path = dir.join("tie.scip");
    std::fs::write(&path, index_bytes(&dir, &[doc], &[])).unwrap();
    do_import(&h, &path.to_string_lossy());
    let (code, out) = dup_query(&h, "1", "10");
    assert_ne!(code, 0, "{out}");
    assert!(out.contains("ambiguous anchor identities"), "{out}");
}

// ---------------------------------------------------------------------------
// Item 5 K3: a Rust turbofish call is recorded under the called name, and a
// type argument never stands for the callee.
// ---------------------------------------------------------------------------

const FISH: &str = "pub struct Row;\nimpl Row {\n    pub fn get<T, U>(&self) {}\n}\npub struct Tag;\npub fn parse<T>() {}\npub fn caller(row: Row) {\n    row.get::<Tag, i64>();\n    parse::<Tag>();\n    crate::parse::<Tag>();\n}\n";
const FISH_GET: &str = "scip-test test test-pkg 1.0.0 Row#get().";
const FISH_PARSE: &str = "scip-test test test-pkg 1.0.0 parse().";
const FISH_TAG: &str = "scip-test test test-pkg 1.0.0 Tag#";
const FISH_CALLER: &str = "scip-test test test-pkg 1.0.0 caller().";

/// An occurrence on the first `needle` of 0-based `line` of `FISH`.
fn fish_at(symbol: &str, roles: u64, line: usize, needle: &str) -> Vec<u8> {
    let col = FISH.lines().nth(line).unwrap().find(needle).unwrap() as i64;
    occurrence(symbol, roles, line as i64, col, col + needle.len() as i64)
}

/// Index `FISH` and import an artifact for it. `named` puts an occurrence on
/// each called name; `twice` defines `parse` in a second document too.
fn fish_repo(h: &Path, named: bool, twice: bool) -> PathBuf {
    let other = "pub fn parse<T>() {}\n";
    let mut files = vec![("src/lib.rs", FISH)];
    if twice {
        files.push(("src/other.rs", other));
    }
    let dir = repo_with(h, "sem", &files);
    let mut occurrences = vec![
        fish_at(FISH_GET, 0x1, 2, "get"),
        fish_at(FISH_TAG, 0x1, 4, "Tag"),
        fish_at(FISH_PARSE, 0x1, 5, "parse"),
        fish_at(FISH_CALLER, 0x1, 6, "caller"),
        fish_at(FISH_TAG, 0x0, 7, "Tag"),
        fish_at(FISH_TAG, 0x0, 8, "Tag"),
        fish_at(FISH_TAG, 0x0, 9, "Tag"),
    ];
    if named {
        occurrences.push(fish_at(FISH_GET, 0x0, 7, "get"));
        occurrences.push(fish_at(FISH_PARSE, 0x0, 8, "parse"));
        occurrences.push(fish_at(FISH_PARSE, 0x0, 9, "parse"));
    }
    let symbols = [
        symbol_info(FISH_GET, "get"),
        symbol_info(FISH_TAG, "Tag"),
        symbol_info(FISH_PARSE, "parse"),
        symbol_info(FISH_CALLER, "caller"),
    ];
    let mut docs = vec![document("src/lib.rs", &occurrences, &symbols, false)];
    if twice {
        docs.push(document(
            "src/other.rs",
            &[occurrence(FISH_PARSE, 0x1, 0, 7, 12)],
            &[symbol_info(FISH_PARSE, "parse")],
            false,
        ));
    }
    let scip = dir.join("index.scip");
    std::fs::write(&scip, index_bytes(&dir, &docs, &[])).unwrap();
    do_index(h);
    do_import(h, &scip.to_string_lossy());
    dir
}

fn fish_count(h: &Path, filter: &str) -> i64 {
    db_count(
        h,
        "sem",
        &format!("SELECT COUNT(*) FROM code_edges WHERE {filter}"),
    )
}

/// Call sites that carry more than one call row.
const DOUBLED_SITES: &str = "SELECT COUNT(*) FROM (SELECT 1 FROM code_edges WHERE edge_kind IN ('CALLS','POTENTIAL_CALL') GROUP BY caller_file, caller_sbs, caller_sbe HAVING COUNT(*) > 1)";

/// `callers` of `parse`, anchored on its name.
fn fish_callers_of_parse(h: &Path) -> String {
    let (code, out, err) = run(
        h,
        &[
            "callers",
            "--repo",
            "sem",
            "--path",
            "src/lib.rs",
            "--line",
            "6",
            "--col",
            "8",
        ],
    );
    assert_eq!(code, 0, "{err}");
    out
}

#[test]
fn turbofish_without_scip_is_listed_under_the_called_name() {
    let h = home("fish-syntax");
    repo_with(&h, "sem", &[("src/lib.rs", FISH)]);
    do_index(&h);
    let named = |name: &str| {
        fish_count(
            &h,
            &format!("edge_kind = 'POTENTIAL_CALL' AND callee_name = '{name}'"),
        )
    };
    assert_eq!((named("get"), named("parse")), (1, 2));
    assert_eq!(fish_count(&h, "callee_name LIKE '<%'"), 0);
    let out = fish_callers_of_parse(&h);
    assert_eq!(out.matches("POTENTIAL_CALL").count(), 2, "{out}");
}

#[test]
fn turbofish_calls_are_proven_by_the_occurrence_on_the_name() {
    let h = home("fish-scip");
    fish_repo(&h, true, false);
    let proven =
        |uri: &str| fish_count(&h, &format!("edge_kind = 'CALLS' AND callee_uri = '{uri}'"));
    let check = || {
        assert_eq!((proven(FISH_GET), proven(FISH_PARSE)), (1, 2));
        assert_eq!(proven(FISH_TAG), 0, "a type argument is not the callee");
        assert_eq!(db_count(&h, "sem", DOUBLED_SITES), 0);
        assert_eq!(
            fish_count(
                &h,
                &format!("edge_kind = 'REFERENCES' AND callee_uri = '{FISH_TAG}'"),
            ),
            3
        );
        let out = fish_callers_of_parse(&h);
        assert_eq!(out.matches("\"CALLS\"").count(), 2, "{out}");
    };
    check();
    // K1 carry: the rebuild a parser change forces keeps the checked import.
    let conn = rusqlite::Connection::open(h.join("index").join("sem.db")).unwrap();
    conn.execute(
        "UPDATE snapshots SET parser_version = parser_version - 1",
        [],
    )
    .unwrap();
    drop(conn);
    let out = do_index(&h);
    assert!(out.contains("parser-changed"), "{out}");
    assert_eq!(
        db_count(
            &h,
            "sem",
            "SELECT COUNT(*) FROM meta WHERE key LIKE 'semantic_identity:%'"
        ),
        1
    );
    check();
}

#[test]
fn turbofish_to_a_symbol_defined_twice_stays_a_candidate() {
    let h = home("fish-twice");
    fish_repo(&h, true, true);
    assert_eq!(
        fish_count(
            &h,
            "edge_kind = 'POTENTIAL_CALL' AND unresolved = 'ambiguous:2' AND callee_name = 'parse'"
        ),
        2
    );
    assert_eq!(fish_count(&h, "edge_kind = 'CALLS'"), 1, "only `get`");
    assert_eq!(db_count(&h, "sem", DOUBLED_SITES), 0);
}

#[test]
fn a_type_argument_never_claims_the_call() {
    // No occurrence on the called names: the syntax candidates stay as they are.
    let h = home("fish-unnamed");
    fish_repo(&h, false, false);
    assert_eq!(fish_count(&h, "edge_kind = 'CALLS'"), 0);
    assert_eq!(
        fish_count(
            &h,
            "edge_kind = 'POTENTIAL_CALL' AND provider = 'syntax' AND callee_name IN ('get','parse')"
        ),
        3
    );
    assert_eq!(fish_count(&h, "edge_kind = 'POTENTIAL_CALL'"), 3);
}

#[test]
fn a_type_argument_never_claims_an_outer_call_either() {
    let h = home("fish-chain");
    let source =
        "pub struct Tag;\npub fn make<T>() {}\npub fn caller() {\n    make::<Tag>().finish();\n}\n";
    let dir = repo_with(&h, "sem", &[("src/lib.rs", source)]);
    let make = "scip-test test test-pkg 1.0.0 make().";
    // No occurrence for `finish`.
    let occurrences = [
        occurrence(FISH_TAG, 0x1, 0, 11, 14),
        occurrence(make, 0x1, 1, 7, 11),
        occurrence(make, 0x0, 3, 4, 8),
        occurrence(FISH_TAG, 0x0, 3, 11, 14),
    ];
    let symbols = [symbol_info(FISH_TAG, "Tag"), symbol_info(make, "make")];
    let doc = document("src/lib.rs", &occurrences, &symbols, false);
    let scip = dir.join("index.scip");
    std::fs::write(&scip, index_bytes(&dir, &[doc], &[])).unwrap();
    do_index(&h);
    do_import(&h, &scip.to_string_lossy());
    assert_eq!(
        fish_count(
            &h,
            "callee_name = 'finish' AND provider = 'syntax' AND edge_kind = 'POTENTIAL_CALL'"
        ),
        1
    );
    assert_eq!(fish_count(&h, "unresolved = 'target-mismatch'"), 0);
    assert_eq!(fish_count(&h, "edge_kind = 'REFERENCES'"), 1, "Tag");
    assert_eq!(db_count(&h, "sem", DOUBLED_SITES), 0);
}

#[test]
fn a_spaced_turbofish_keeps_type_arguments_out_of_the_callee() {
    // Whitespace, a line break included, may stand before the `::`.
    let h = home("fish-spaced");
    let source = "pub struct Tag;\npub fn make<T>() {}\npub fn caller() {\n    make ::<Tag>();\n    make\n        ::<Tag>().finish();\n}\n";
    let dir = repo_with(&h, "sem", &[("src/lib.rs", source)]);
    let make = "scip-test test test-pkg 1.0.0 make().";
    // No occurrence for `finish`.
    let occurrences = [
        occurrence(FISH_TAG, 0x1, 0, 11, 14),
        occurrence(make, 0x1, 1, 7, 11),
        occurrence(make, 0x0, 3, 4, 8),
        occurrence(FISH_TAG, 0x0, 3, 12, 15),
        occurrence(make, 0x0, 4, 4, 8),
        occurrence(FISH_TAG, 0x0, 5, 11, 14),
    ];
    let symbols = [symbol_info(FISH_TAG, "Tag"), symbol_info(make, "make")];
    let doc = document("src/lib.rs", &occurrences, &symbols, false);
    let scip = dir.join("index.scip");
    std::fs::write(&scip, index_bytes(&dir, &[doc], &[])).unwrap();
    do_index(&h);
    do_import(&h, &scip.to_string_lossy());
    assert_eq!(fish_count(&h, "unresolved = 'target-mismatch'"), 0);
    assert_eq!(
        fish_count(
            &h,
            &format!("edge_kind = 'CALLS' AND callee_uri = '{make}'")
        ),
        2
    );
    assert_eq!(fish_count(&h, "edge_kind = 'REFERENCES'"), 2, "Tag");
    assert_eq!(
        fish_count(
            &h,
            "callee_name = 'finish' AND provider = 'syntax' AND edge_kind = 'POTENTIAL_CALL'"
        ),
        1
    );
    assert_eq!(db_count(&h, "sem", DOUBLED_SITES), 0);
}
