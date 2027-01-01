// SPDX-License-Identifier: Apache-2.0
//! CLI argument parsing into typed commands. No external CLI library (M1 is
//! std-only); both `--flag value` and `--flag=value` forms are accepted.

#[derive(Debug, PartialEq)]
pub struct ChangesArgs {
    pub repo: String,
    pub scope: String,
    pub base: Option<String>,
    pub limit: usize,
}

use crate::vault::{Page, Zone};

#[derive(Debug, PartialEq)]
pub enum Command {
    Help,
    Version,
    Status,
    Init {
        repo: String,
        name: Option<String>,
        allow_external_git: bool,
    },
    RepoList,
    RepoStatus {
        repo: String,
    },
    Overview {
        repo: String,
    },
    /// Area map of one snapshot. `depth` is 1..=4 (default 2); `markdown` picks
    /// the Markdown report over the JSON document.
    Map {
        repo: String,
        depth: usize,
        markdown: bool,
    },
    Doctor {
        repo: Option<String>,
    },
    Scan {
        repo: String,
        paths: Vec<String>,
        symbol: Option<String>,
        progress: bool,
    },
    Index {
        repo: String,
        full: bool,
        progress: bool,
    },
    IndexStatus {
        repo: String,
    },
    Watch {
        repo: String,
        interval_ms: u64,
        debounce_ms: u64,
        max_wait_ms: u64,
        max_builds: Option<u64>,
    },
    Search {
        repo: String,
        symbol: String,
        limit: Option<String>,
        offset: Option<String>,
        /// Also list the name occurrences of the exact symbol name.
        occurrences: bool,
    },
    Query {
        repo: String,
        text: String,
        limit: Option<String>,
        /// Opt-in expansion along proven edges (`--expand`, a bare flag).
        expand: bool,
    },
    Grep(GrepArgs),
    Semantic {
        op: SemanticOp,
    },
    Edge {
        op: EdgeOp,
    },
    Trace(TraceArgs),
    Impact(TraceArgs),
    Context(ContextArgs),
    Packet(PacketArgs),
    Changes(ChangesArgs),
    ChangesRefused(String),
    Checks(ChangesArgs),
    ChecksRefused(String),
    /// `docs scan`: paths are validated in `docs::scan` (exit 2 on a bad one).
    DocsScan {
        repo: String,
        paths: Vec<String>,
    },
    /// `docs ingest`: the input is read by the dispatcher, validated in `docs::ingest`.
    DocsIngest {
        repo: String,
        input: String,
    },
    Knowledge {
        op: KnowledgeOp,
    },
    /// Serve the MCP stdio interface. `all_tools` lists every tool, not only the core set.
    Mcp {
        /// `--vault-write` offers the two note write tools.
        vault_write: bool,
        /// `--vault-ui` offers the desktop app's write tools; not with `--vault-write`.
        vault_ui: bool,
        all_tools: bool,
        /// `--compact`: successful `code_grep` answers are text only.
        compact: bool,
    },
    /// Print the agent instruction block (Markdown text, not JSON). No arguments.
    AgentBlock,
    Vault(VaultOp),
}

#[derive(Debug, PartialEq, Eq)]
pub enum VaultOp {
    Init {
        path: String,
    },
    Status,
    List {
        zone: Option<Zone>,
        project: Option<String>,
        page: Page,
    },
    Read {
        path: String,
    },
    Search {
        query: String,
        page: Page,
    },
    Links {
        path: String,
    },
    Backlinks {
        path: String,
    },
    History {
        path: String,
        limit: Option<usize>,
    },
    Create {
        zone: Zone,
        name: String,
        file: String,
    },
    Update {
        path: String,
        expected_hash: String,
        file: String,
    },
    Move {
        path: String,
        to: Zone,
    },
    Delete {
        path: String,
    },
    Backup {
        out: String,
    },
    Verify {
        from: String,
    },
    Restore {
        from: String,
        path: String,
    },
}

#[derive(Debug, PartialEq)]
pub struct PacketArgs {
    pub repo: String,
    pub anchors: String,
    pub depth: Option<String>,
    pub limit: Option<String>,
    pub max_bytes: Option<String>,
}

#[derive(Debug, PartialEq)]
pub struct ContextArgs {
    pub repo: String,
    pub path: Option<String>,
    pub line: Option<String>,
    pub col: Option<String>,
    pub target: Option<String>,
    pub in_path: Option<String>,
    pub kind: Option<String>,
    pub symbol: Option<String>,
    pub query: Option<String>,
    pub semantic: bool,
    pub depth: Option<String>,
    pub limit: Option<String>,
    pub max_bytes: Option<String>,
}

/// `grep` arguments. `limit` is parsed by the handler, as `search` does.
#[derive(Debug, PartialEq)]
pub struct GrepArgs {
    pub repo: String,
    pub pattern: String,
    pub regex: bool,
    pub ignore_case: bool,
    pub path: Option<String>,
    pub limit: Option<String>,
}

#[derive(Debug, PartialEq)]
pub struct TraceArgs {
    pub repo: String,
    pub path: Option<String>,
    pub line: Option<String>,
    pub col: Option<String>,
    pub target: Option<String>,
    pub in_path: Option<String>,
    pub kind: Option<String>,
    pub symbol: Option<String>,
    pub to: Option<String>,
    pub depth: Option<String>,
    pub limit: Option<String>,
    pub offset: Option<String>,
    /// `impact` only: add the `summary` object.
    pub summary: bool,
    /// `impact --summary` only: count test-file paths too.
    pub include_tests: bool,
}

#[derive(Debug, PartialEq)]
pub enum EdgeOp {
    Callers {
        repo: String,
        path: Option<String>,
        line: Option<String>,
        col: Option<String>,
        target: Option<String>,
        in_path: Option<String>,
        kind: Option<String>,
        symbol: Option<String>,
        limit: Option<String>,
        offset: Option<String>,
    },
    Callees {
        repo: String,
        path: Option<String>,
        line: Option<String>,
        col: Option<String>,
        target: Option<String>,
        in_path: Option<String>,
        kind: Option<String>,
        symbol: Option<String>,
        limit: Option<String>,
        offset: Option<String>,
    },
}

#[derive(Debug, PartialEq)]
pub enum SemanticOp {
    Import {
        repo: String,
        scip: String,
        claim: Option<String>,
    },
    Status {
        repo: String,
    },
    Query {
        repo: String,
        path: String,
        line: String,
        col: String,
        refs: bool,
        lsp_server: Option<String>,
    },
    /// Read-only provider setup report (D4). Never runs a producer or server.
    Setup {
        repo: String,
        lsp_server: Option<String>,
    },
}

/// M7 knowledge subcommands. Value flags are kept as raw strings and parsed in
/// `main.rs` so argument errors are distinguishable from storage errors by
/// exit code.
#[derive(Debug, PartialEq)]
pub enum KnowledgeOp {
    VectorBuild {
        repo: String,
        model_dir: String,
    },
    VectorStatus {
        repo: String,
    },
    VectorClear {
        repo: String,
    },
    Create {
        repo: String,
        input: String,
    },
    Show {
        repo: String,
        id: String,
        revision: Option<String>,
    },
    Update {
        repo: String,
        id: String,
        expected_revision: String,
        input: String,
    },
    History {
        repo: String,
        id: String,
        limit: Option<String>,
        offset: Option<String>,
        generation: Option<String>,
    },
    Search {
        repo: String,
        query: Option<String>,
        path: Option<String>,
        kind: Option<String>,
        semantic: bool,
        include_archived: bool,
        include_superseded: bool,
        include_retracted: bool,
        limit: Option<String>,
        offset: Option<String>,
        generation: Option<String>,
    },
    Link {
        repo: String,
        input: String,
    },
    Unlink {
        repo: String,
        relation: String,
        input: String,
    },
    Bind {
        repo: String,
        path: String,
        line: String,
        col: String,
        symbol: Option<String>,
        input: String,
    },
    Unbind {
        repo: String,
        binding: String,
        input: String,
    },
    At {
        repo: String,
        path: String,
        line: String,
        col: String,
        symbol: Option<String>,
        limit: Option<String>,
        offset: Option<String>,
        generation: Option<String>,
    },
    Related {
        repo: String,
        id: String,
        revision: Option<String>,
        direction: String,
        include_retracted: bool,
        limit: Option<String>,
        offset: Option<String>,
        generation: Option<String>,
    },
    Export {
        repo: String,
        format: Option<String>,
        out: Option<String>,
    },
    Import {
        repo: String,
        file: String,
    },
    Backup {
        repo: String,
        out: String,
    },
    Restore {
        repo: String,
        file: String,
        overwrite: bool,
    },
    Verify {
        repo: String,
    },
}

/// Parse full argv (including argv[0]-style first token). `Err` is the usage
/// text; callers map it to exit code 2.
pub fn parse(args: &[String]) -> Result<Command, String> {
    if args.is_empty() {
        return Ok(Command::Help);
    }
    match args[0].as_str() {
        "-h" | "--help" | "help" if args.len() == 1 => Ok(Command::Help),
        "-V" | "--version" | "version" if args.len() == 1 => Ok(Command::Version),
        "status" if args.len() == 1 => Ok(Command::Status),
        "vault" => parse_vault(&args[1..]).map(Command::Vault),
        "mcp" => {
            let (mut all_tools, mut compact) = (false, false);
            let (mut vault_write, mut vault_ui) = (false, false);
            for arg in &args[1..] {
                let flag = match arg.as_str() {
                    "--all-tools" => &mut all_tools,
                    "--compact" => &mut compact,
                    "--vault-write" => &mut vault_write,
                    "--vault-ui" => &mut vault_ui,
                    _ => return Err(crate::usage()),
                };
                if std::mem::replace(flag, true) {
                    return Err(crate::usage());
                }
            }
            // One server is one kind of writer: an agent's, or the app's.
            if vault_write && vault_ui {
                return Err(crate::usage());
            }
            Ok(Command::Mcp {
                all_tools,
                compact,
                vault_write,
                vault_ui,
            })
        }
        "overview" => {
            let mut repo = None;
            let mut i = 1;
            while i < args.len() {
                if let Some(v) = take_value(args, &mut i, "--repo") {
                    repo = Some(v);
                } else {
                    return Err(crate::usage());
                }
            }
            match repo {
                Some(repo) => Ok(Command::Overview { repo }),
                None => Err(crate::usage()),
            }
        }
        "map" => parse_map_args(args),
        "agent-block" if args.len() == 1 => Ok(Command::AgentBlock),
        "init" => {
            let mut repo = None;
            let mut name = None;
            let mut allow_external_git = false;
            let mut i = 1;
            while i < args.len() {
                if let Some(v) = take_value(args, &mut i, "--repo") {
                    repo = Some(v);
                } else if let Some(v) = take_value(args, &mut i, "--name") {
                    name = Some(v);
                } else if args.get(i).is_some_and(|a| a == "--allow-external-git") {
                    allow_external_git = true;
                    i += 1;
                } else {
                    return Err(crate::usage());
                }
            }
            match repo {
                Some(repo) => Ok(Command::Init {
                    repo,
                    name,
                    allow_external_git,
                }),
                None => Err(crate::usage()),
            }
        }
        "repo" => match args.get(1).map(String::as_str) {
            Some("list") if args.len() == 2 => Ok(Command::RepoList),
            Some("status") => {
                let mut repo = None;
                let mut i = 2;
                while i < args.len() {
                    if let Some(v) = take_value(args, &mut i, "--repo") {
                        repo = Some(v);
                    } else {
                        return Err(crate::usage());
                    }
                }
                match repo {
                    Some(repo) => Ok(Command::RepoStatus { repo }),
                    None => Err(crate::usage()),
                }
            }
            _ => Err(crate::usage()),
        },
        "doctor" => {
            let mut repo = None;
            let mut i = 1;
            while i < args.len() {
                if let Some(v) = take_value(args, &mut i, "--repo") {
                    repo = Some(v);
                } else {
                    return Err(crate::usage());
                }
            }
            Ok(Command::Doctor { repo })
        }
        "scan" => {
            let mut repo = None;
            let mut paths = Vec::new();
            let mut symbol = None;
            let mut progress = false;
            let mut i = 1;
            while i < args.len() {
                if args[i] == "--progress" {
                    progress = true;
                    i += 1;
                } else if let Some(v) = take_value(args, &mut i, "--repo") {
                    repo = Some(v);
                } else if let Some(v) = take_value(args, &mut i, "--path") {
                    paths.push(v);
                } else if let Some(v) = take_value(args, &mut i, "--symbol") {
                    symbol = Some(v);
                } else {
                    return Err(crate::usage());
                }
            }
            match repo {
                Some(repo) => Ok(Command::Scan {
                    repo,
                    paths,
                    symbol,
                    progress,
                }),
                None => Err(crate::usage()),
            }
        }
        "index" => {
            let (subcommand, mut i) = match args.get(1).map(String::as_str) {
                Some("status") => (true, 2),
                _ => (false, 1),
            };
            let mut repo = None;
            let mut full = false;
            let mut progress = false;
            while i < args.len() {
                if args[i] == "--full" && !subcommand {
                    full = true;
                    i += 1;
                } else if args[i] == "--progress" && !subcommand {
                    progress = true;
                    i += 1;
                } else if let Some(v) = take_value(args, &mut i, "--repo") {
                    repo = Some(v);
                } else {
                    return Err(crate::usage());
                }
            }
            match repo {
                Some(repo) if subcommand => Ok(Command::IndexStatus { repo }),
                Some(repo) => Ok(Command::Index {
                    repo,
                    full,
                    progress,
                }),
                None => Err(crate::usage()),
            }
        }
        "watch" => {
            let mut repo = None;
            let mut interval_ms = 1000;
            let mut debounce_ms = 500;
            let mut max_wait_ms = None;
            let mut max_builds = None;
            let mut i = 1;
            while i < args.len() {
                if let Some(v) = take_value(args, &mut i, "--repo") {
                    repo = Some(v);
                } else if let Some(v) = take_value(args, &mut i, "--interval-ms") {
                    interval_ms = watch_value(&v, 100, 60_000)?;
                } else if let Some(v) = take_value(args, &mut i, "--debounce-ms") {
                    debounce_ms = watch_value(&v, 0, 60_000)?;
                } else if let Some(v) = take_value(args, &mut i, "--max-wait-ms") {
                    max_wait_ms = Some(watch_value(&v, 1_000, 600_000)?);
                } else if let Some(v) = take_value(args, &mut i, "--max-builds") {
                    max_builds = Some(watch_value(&v, 1, u64::MAX)?);
                } else {
                    return Err(crate::usage());
                }
            }
            let Some(repo) = repo else {
                return Err(crate::usage());
            };
            // C9: without an explicit ceiling it is max(10000, debounce); an explicit
            // one below the debounce is refused.
            let max_wait_ms = match max_wait_ms {
                Some(max) if max < debounce_ms => return Err(crate::usage()),
                Some(max) => max,
                None => debounce_ms.max(10_000),
            };
            Ok(Command::Watch {
                repo,
                interval_ms,
                debounce_ms,
                max_wait_ms,
                max_builds,
            })
        }
        "search" => {
            let mut repo = None;
            let mut symbol = None;
            let mut limit = None;
            let mut offset = None;
            let mut occurrences = false;
            let mut i = 1;
            while i < args.len() {
                if args[i] == "--occurrences" {
                    occurrences = true;
                    i += 1;
                } else if let Some(v) = take_value(args, &mut i, "--repo") {
                    repo = Some(v);
                } else if let Some(v) = take_value(args, &mut i, "--symbol") {
                    symbol = Some(v);
                } else if let Some(v) = take_value(args, &mut i, "--limit") {
                    limit = Some(v);
                } else if let Some(v) = take_value(args, &mut i, "--offset") {
                    offset = Some(v);
                } else {
                    return Err(crate::usage());
                }
            }
            match (repo, symbol) {
                (Some(repo), Some(symbol)) => Ok(Command::Search {
                    repo,
                    symbol,
                    limit,
                    offset,
                    occurrences,
                }),
                _ => Err(crate::usage()),
            }
        }
        "grep" => {
            let mut repo = None;
            let mut pattern = None;
            let mut path = None;
            let mut limit = None;
            let mut regex = false;
            let mut ignore_case = false;
            let mut i = 1;
            while i < args.len() {
                if args[i] == "--regex" {
                    if regex {
                        return Err(crate::usage());
                    }
                    regex = true;
                    i += 1;
                } else if args[i] == "--ignore-case" {
                    if ignore_case {
                        return Err(crate::usage());
                    }
                    ignore_case = true;
                    i += 1;
                } else if let Some(v) = take_value(args, &mut i, "--repo") {
                    repo = Some(v);
                } else if let Some(v) = take_value(args, &mut i, "--pattern") {
                    pattern = Some(v);
                } else if let Some(v) = take_value(args, &mut i, "--path") {
                    path = Some(v);
                } else if let Some(v) = take_value(args, &mut i, "--limit") {
                    limit = Some(v);
                } else {
                    return Err(crate::usage());
                }
            }
            match (repo, pattern) {
                (Some(repo), Some(pattern)) => Ok(Command::Grep(GrepArgs {
                    repo,
                    pattern,
                    regex,
                    ignore_case,
                    path,
                    limit,
                })),
                _ => Err(crate::usage()),
            }
        }
        "query" => {
            let mut repo = None;
            let mut text = None;
            let mut limit = None;
            let mut expand = false;
            let mut i = 1;
            while i < args.len() {
                if args[i] == "--expand" {
                    if expand {
                        return Err(crate::usage());
                    }
                    expand = true;
                    i += 1;
                } else if let Some(v) = take_value(args, &mut i, "--repo") {
                    repo = Some(v);
                } else if let Some(v) = take_value(args, &mut i, "--text") {
                    text = Some(v);
                } else if let Some(v) = take_value(args, &mut i, "--limit") {
                    limit = Some(v);
                } else {
                    return Err(crate::usage());
                }
            }
            match (repo, text) {
                (Some(repo), Some(text)) => Ok(Command::Query {
                    repo,
                    text,
                    limit,
                    expand,
                }),
                _ => Err(crate::usage()),
            }
        }
        "semantic" => match args.get(1).map(String::as_str) {
            Some("import") => {
                let mut repo = None;
                let mut scip = None;
                let mut claim = None;
                let mut i = 2;
                while i < args.len() {
                    if let Some(v) = take_value(args, &mut i, "--repo") {
                        repo = Some(v);
                    } else if let Some(v) = take_value(args, &mut i, "--scip") {
                        scip = Some(v);
                    } else if let Some(v) = take_value(args, &mut i, "--source-digest") {
                        claim = Some(v);
                    } else {
                        return Err(crate::usage());
                    }
                }
                match (repo, scip) {
                    (Some(repo), Some(scip)) => Ok(Command::Semantic {
                        op: SemanticOp::Import { repo, scip, claim },
                    }),
                    _ => Err(crate::usage()),
                }
            }
            Some("status") => {
                let mut repo = None;
                let mut i = 2;
                while i < args.len() {
                    if let Some(v) = take_value(args, &mut i, "--repo") {
                        repo = Some(v);
                    } else {
                        return Err(crate::usage());
                    }
                }
                match repo {
                    Some(repo) => Ok(Command::Semantic {
                        op: SemanticOp::Status { repo },
                    }),
                    None => Err(crate::usage()),
                }
            }
            Some("query") => {
                let mut repo = None;
                let mut path = None;
                let mut line = None;
                let mut col = None;
                let mut refs = false;
                let mut lsp_server = None;
                let mut i = 2;
                while i < args.len() {
                    if let Some(v) = take_value(args, &mut i, "--repo") {
                        repo = Some(v);
                    } else if let Some(v) = take_value(args, &mut i, "--path") {
                        path = Some(v);
                    } else if let Some(v) = take_value(args, &mut i, "--line") {
                        line = Some(v);
                    } else if let Some(v) = take_value(args, &mut i, "--col") {
                        col = Some(v);
                    } else if args[i] == "--refs" {
                        refs = true;
                        i += 1;
                    } else if let Some(v) = take_value(args, &mut i, "--lsp-server") {
                        lsp_server = Some(v);
                    } else {
                        return Err(crate::usage());
                    }
                }
                match (repo, path, line, col) {
                    (Some(repo), Some(path), Some(line), Some(col)) => Ok(Command::Semantic {
                        op: SemanticOp::Query {
                            repo,
                            path,
                            line,
                            col,
                            refs,
                            lsp_server,
                        },
                    }),
                    _ => Err(crate::usage()),
                }
            }
            Some("setup") => {
                let mut repo = None;
                let mut lsp_server = None;
                let mut i = 2;
                while i < args.len() {
                    if let Some(v) = take_value(args, &mut i, "--repo") {
                        repo = Some(v);
                    } else if let Some(v) = take_value(args, &mut i, "--lsp-server") {
                        // An empty value is a usage error: it names no server.
                        if v.is_empty() {
                            return Err(crate::usage());
                        }
                        lsp_server = Some(v);
                    } else {
                        return Err(crate::usage());
                    }
                }
                match repo {
                    Some(repo) => Ok(Command::Semantic {
                        op: SemanticOp::Setup { repo, lsp_server },
                    }),
                    None => Err(crate::usage()),
                }
            }
            _ => Err(crate::usage()),
        },
        "callers" => parse_edge_args(args, true).map(|op| Command::Edge { op }),
        "callees" => parse_edge_args(args, false).map(|op| Command::Edge { op }),
        "trace" => {
            let parsed = parse_trace_args(args)?;
            if parsed.summary || parsed.include_tests {
                return Err(crate::usage());
            }
            Ok(Command::Trace(parsed))
        }
        "impact" => {
            let parsed = parse_trace_args(args)?;
            if parsed.to.is_some() || (parsed.include_tests && !parsed.summary) {
                return Err(crate::usage());
            }
            Ok(Command::Impact(parsed))
        }
        "context" => parse_context_args(args).map(Command::Context),
        "packet" => parse_packet_args(args).map(Command::Packet),
        "changes" => parse_changes_args(args),
        "checks" => parse_checks_args(args),
        "docs" => parse_docs_args(args),
        "knowledge" => match args.get(1).map(String::as_str) {
            Some(sub) => parse_knowledge_op(sub, args).map(|op| Command::Knowledge { op }),
            None => Err(crate::usage()),
        },
        _ => Err(crate::usage()),
    }
}

/// `map` flags. Every refusal here is a usage error (exit 2).
fn parse_map_args(args: &[String]) -> Result<Command, String> {
    let mut repo = None;
    let mut depth = None;
    let mut format = None;
    let mut i = 1;
    while i < args.len() {
        if let Some(v) = take_value(args, &mut i, "--repo") {
            repo = Some(v);
        } else if let Some(v) = take_value(args, &mut i, "--depth") {
            depth = Some(v);
        } else if let Some(v) = take_value(args, &mut i, "--format") {
            format = Some(v);
        } else {
            return Err(crate::usage());
        }
    }
    let repo = repo.ok_or_else(crate::usage)?;
    let depth = match depth {
        None => 2,
        Some(text) => match text.parse::<usize>() {
            Ok(n) if (1..=4).contains(&n) => n,
            _ => return Err(crate::usage()),
        },
    };
    let markdown = match format.as_deref() {
        None | Some("json") => false,
        Some("markdown") => true,
        Some(_) => return Err(crate::usage()),
    };
    Ok(Command::Map {
        repo,
        depth,
        markdown,
    })
}

/// `changes` flags. Every refusal here is a usage error (exit 2), including a
/// scope/base mismatch and a ref that starts with `-`.
fn parse_changes_args(args: &[String]) -> Result<Command, String> {
    match parse_change_flags(args)? {
        Ok(parsed) => Ok(Command::Changes(parsed)),
        Err(message) => Ok(Command::ChangesRefused(message)),
    }
}

/// `docs scan --repo <name> [--path <rel.md>]...` and `docs ingest --repo <name> --input -`.
/// Every refusal here is a usage error (exit 2).
fn parse_docs_args(args: &[String]) -> Result<Command, String> {
    match args.get(1).map(String::as_str) {
        Some("scan") => {
            let mut repo = None;
            let mut paths = Vec::new();
            let mut i = 2;
            while i < args.len() {
                if let Some(v) = take_value(args, &mut i, "--repo") {
                    repo = Some(v);
                } else if let Some(v) = take_value(args, &mut i, "--path") {
                    paths.push(v);
                } else {
                    return Err(crate::usage());
                }
            }
            let repo = repo.ok_or_else(crate::usage)?;
            Ok(Command::DocsScan { repo, paths })
        }
        Some("ingest") => {
            let mut repo = None;
            let mut input = None;
            let mut i = 2;
            while i < args.len() {
                if let Some(v) = take_value(args, &mut i, "--repo") {
                    repo = Some(v);
                } else if let Some(v) = take_value(args, &mut i, "--input") {
                    input = Some(v);
                } else {
                    return Err(crate::usage());
                }
            }
            let repo = repo.ok_or_else(crate::usage)?;
            let input = input.ok_or_else(crate::usage)?;
            Ok(Command::DocsIngest { repo, input })
        }
        _ => Err(crate::usage()),
    }
}

/// `checks` takes the same flags as `changes`, with the same refusals (exit 2 in dispatch).
fn parse_checks_args(args: &[String]) -> Result<Command, String> {
    match parse_change_flags(args)? {
        Ok(parsed) => Ok(Command::Checks(parsed)),
        Err(message) => Ok(Command::ChecksRefused(message)),
    }
}

/// The flags shared by `changes` and `checks`. The outer `Err` is a malformed command line
/// (exit 2 with usage); the inner `Err` is a request the changes module refuses (exit 2 in dispatch).
fn parse_change_flags(args: &[String]) -> Result<Result<ChangesArgs, String>, String> {
    let mut values = std::collections::BTreeMap::new();
    let mut i = 1;
    while i < args.len() {
        let mut matched = false;
        for flag in ["--repo", "--scope", "--base", "--limit"] {
            if let Some(value) = take_value(args, &mut i, flag) {
                values.insert(flag, value);
                matched = true;
                break;
            }
        }
        if !matched {
            return Err(crate::usage());
        }
    }
    let repo = values.remove("--repo").ok_or_else(crate::usage)?;
    let scope = values
        .remove("--scope")
        .unwrap_or_else(|| "all".to_string());
    let base = values.remove("--base");
    let limit = match values.remove("--limit") {
        Some(text) => text.parse::<usize>().map_err(|_| crate::usage())?,
        None => crate::changes::DEFAULT_LIMIT,
    };
    // A request the changes module refuses names its own cause (exit 2 in dispatch).
    match crate::changes::request(&scope, base.as_deref(), limit) {
        Ok(_) => Ok(Ok(ChangesArgs {
            repo,
            scope,
            base,
            limit,
        })),
        Err(message) => Ok(Err(message)),
    }
}

fn parse_packet_args(args: &[String]) -> Result<PacketArgs, String> {
    let mut values = std::collections::BTreeMap::new();
    let mut i = 1;
    while i < args.len() {
        let mut matched = false;
        for flag in ["--repo", "--anchors", "--depth", "--limit", "--max-bytes"] {
            if let Some(value) = take_value(args, &mut i, flag) {
                values.insert(flag, value);
                matched = true;
                break;
            }
        }
        if !matched {
            return Err(crate::usage());
        }
    }
    Ok(PacketArgs {
        repo: values.remove("--repo").ok_or_else(crate::usage)?,
        anchors: values.remove("--anchors").ok_or_else(crate::usage)?,
        depth: values.remove("--depth"),
        limit: values.remove("--limit"),
        max_bytes: values.remove("--max-bytes"),
    })
}

fn parse_context_args(args: &[String]) -> Result<ContextArgs, String> {
    let mut repo = None;
    let mut path = None;
    let mut line = None;
    let mut col = None;
    let mut target = None;
    let mut in_path = None;
    let mut kind = None;
    let mut symbol = None;
    let mut query = None;
    let mut semantic = false;
    let mut depth = None;
    let mut limit = None;
    let mut max_bytes = None;
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--semantic" {
            semantic = true;
            i += 1;
        } else if let Some(v) = take_value(args, &mut i, "--repo") {
            repo = Some(v);
        } else if let Some(v) = take_value(args, &mut i, "--path") {
            path = Some(v);
        } else if let Some(v) = take_value(args, &mut i, "--line") {
            line = Some(v);
        } else if let Some(v) = take_value(args, &mut i, "--col") {
            col = Some(v);
        } else if let Some(v) = take_value(args, &mut i, "--target") {
            target = Some(v);
        } else if let Some(v) = take_value(args, &mut i, "--in") {
            in_path = Some(v);
        } else if let Some(v) = take_value(args, &mut i, "--kind") {
            kind = Some(v);
        } else if let Some(v) = take_value(args, &mut i, "--symbol") {
            symbol = Some(v);
        } else if let Some(v) = take_value(args, &mut i, "--query") {
            query = Some(v);
        } else if let Some(v) = take_value(args, &mut i, "--depth") {
            depth = Some(v);
        } else if let Some(v) = take_value(args, &mut i, "--limit") {
            limit = Some(v);
        } else if let Some(v) = take_value(args, &mut i, "--max-bytes") {
            max_bytes = Some(v);
        } else {
            return Err(crate::usage());
        }
    }
    match repo {
        Some(repo) if anchor_is_valid(&path, &line, &col, &target, &in_path, &kind) => {
            Ok(ContextArgs {
                repo,
                path,
                line,
                col,
                target,
                in_path,
                kind,
                symbol,
                query,
                semantic,
                depth,
                limit,
                max_bytes,
            })
        }
        _ => Err(crate::usage()),
    }
}

/// A command anchors either at `--path/--line/--col` or at a name
/// (`--target`, narrowed by `--in`/`--kind`), never both; a blank target
/// names nothing.
fn anchor_is_valid(
    path: &Option<String>,
    line: &Option<String>,
    col: &Option<String>,
    target: &Option<String>,
    in_path: &Option<String>,
    kind: &Option<String>,
) -> bool {
    match target {
        Some(target) => {
            path.is_none()
                && line.is_none()
                && col.is_none()
                && !target.trim().is_empty()
                && in_path.as_ref().is_none_or(|p| !p.trim().is_empty())
                && kind.as_ref().is_none_or(|k| !k.trim().is_empty())
        }
        None => {
            path.is_some() && line.is_some() && col.is_some() && in_path.is_none() && kind.is_none()
        }
    }
}

fn parse_trace_args(args: &[String]) -> Result<TraceArgs, String> {
    let mut values = std::collections::BTreeMap::new();
    let mut summary = false;
    let mut include_tests = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--summary" => {
                summary = true;
                i += 1;
                continue;
            }
            "--include-tests" => {
                include_tests = true;
                i += 1;
                continue;
            }
            _ => {}
        }
        let mut matched = false;
        for flag in [
            "--repo", "--path", "--line", "--col", "--target", "--in", "--kind", "--symbol",
            "--to", "--depth", "--limit", "--offset",
        ] {
            if let Some(value) = take_value(args, &mut i, flag) {
                values.insert(flag, value);
                matched = true;
                break;
            }
        }
        if !matched {
            return Err(crate::usage());
        }
    }
    let repo = values.remove("--repo").ok_or_else(crate::usage)?;
    let path = values.remove("--path");
    let line = values.remove("--line");
    let col = values.remove("--col");
    let target = values.remove("--target");
    let in_path = values.remove("--in");
    let kind = values.remove("--kind");
    if !anchor_is_valid(&path, &line, &col, &target, &in_path, &kind) {
        return Err(crate::usage());
    }
    Ok(TraceArgs {
        repo,
        path,
        line,
        col,
        target,
        in_path,
        kind,
        symbol: values.remove("--symbol"),
        to: values.remove("--to"),
        depth: values.remove("--depth"),
        limit: values.remove("--limit"),
        offset: values.remove("--offset"),
        summary,
        include_tests,
    })
}

/// Shared `callers`/`callees` flag parsing: anchored position plus optional
/// identity check and bounded pagination. `Err` is the usage text (exit 2).
fn parse_edge_args(args: &[String], callers: bool) -> Result<EdgeOp, String> {
    let mut repo = None;
    let mut path = None;
    let mut line = None;
    let mut col = None;
    let mut target = None;
    let mut in_path = None;
    let mut kind = None;
    let mut symbol = None;
    let mut limit = None;
    let mut offset = None;
    let mut i = 1;
    while i < args.len() {
        if let Some(v) = take_value(args, &mut i, "--repo") {
            repo = Some(v);
        } else if let Some(v) = take_value(args, &mut i, "--path") {
            path = Some(v);
        } else if let Some(v) = take_value(args, &mut i, "--line") {
            line = Some(v);
        } else if let Some(v) = take_value(args, &mut i, "--col") {
            col = Some(v);
        } else if let Some(v) = take_value(args, &mut i, "--target") {
            target = Some(v);
        } else if let Some(v) = take_value(args, &mut i, "--in") {
            in_path = Some(v);
        } else if let Some(v) = take_value(args, &mut i, "--kind") {
            kind = Some(v);
        } else if let Some(v) = take_value(args, &mut i, "--symbol") {
            symbol = Some(v);
        } else if let Some(v) = take_value(args, &mut i, "--limit") {
            limit = Some(v);
        } else if let Some(v) = take_value(args, &mut i, "--offset") {
            offset = Some(v);
        } else {
            return Err(crate::usage());
        }
    }
    match repo {
        Some(repo) if anchor_is_valid(&path, &line, &col, &target, &in_path, &kind) => {
            if callers {
                Ok(EdgeOp::Callers {
                    repo,
                    path,
                    line,
                    col,
                    target,
                    in_path,
                    kind,
                    symbol,
                    limit,
                    offset,
                })
            } else {
                Ok(EdgeOp::Callees {
                    repo,
                    path,
                    line,
                    col,
                    target,
                    in_path,
                    kind,
                    symbol,
                    limit,
                    offset,
                })
            }
        }
        _ => Err(crate::usage()),
    }
}

/// Consume `--flag value` / `--flag=value` for `flags` plus bare boolean
/// tokens for `booleans`, returning value flags in a map and set booleans.
fn knowledge_flags(
    args: &[String],
    start: usize,
    flags: &[&str],
    booleans: &[&str],
) -> Result<
    (
        std::collections::BTreeMap<String, String>,
        std::collections::BTreeSet<String>,
    ),
    String,
> {
    let mut values = std::collections::BTreeMap::new();
    let mut set = std::collections::BTreeSet::new();
    let mut i = start;
    while i < args.len() {
        if booleans.contains(&args[i].as_str()) {
            set.insert(args[i].clone());
            i += 1;
            continue;
        }
        let mut matched = false;
        for flag in flags {
            if let Some(value) = take_value(args, &mut i, flag) {
                values.insert((*flag).to_string(), value);
                matched = true;
                break;
            }
        }
        if !matched {
            return Err(crate::usage());
        }
    }
    Ok((values, set))
}

fn knowledge_value(
    values: &std::collections::BTreeMap<String, String>,
    flag: &str,
) -> Result<String, String> {
    values.get(flag).cloned().ok_or_else(crate::usage)
}

fn parse_knowledge_op(sub: &str, args: &[String]) -> Result<KnowledgeOp, String> {
    match sub {
        "vector" => match args.get(2).map(String::as_str) {
            Some("build") => {
                let (v, _) = knowledge_flags(args, 3, &["--repo", "--model-dir"], &[])?;
                Ok(KnowledgeOp::VectorBuild {
                    repo: knowledge_value(&v, "--repo")?,
                    model_dir: knowledge_value(&v, "--model-dir")?,
                })
            }
            Some("status") => {
                let (v, _) = knowledge_flags(args, 3, &["--repo"], &[])?;
                Ok(KnowledgeOp::VectorStatus {
                    repo: knowledge_value(&v, "--repo")?,
                })
            }
            Some("clear") => {
                let (v, _) = knowledge_flags(args, 3, &["--repo"], &[])?;
                Ok(KnowledgeOp::VectorClear {
                    repo: knowledge_value(&v, "--repo")?,
                })
            }
            _ => Err(crate::usage()),
        },
        "create" => {
            let (v, _) = knowledge_flags(args, 2, &["--repo", "--input"], &[])?;
            Ok(KnowledgeOp::Create {
                repo: knowledge_value(&v, "--repo")?,
                input: knowledge_value(&v, "--input")?,
            })
        }
        "show" => {
            let (v, _) = knowledge_flags(args, 2, &["--repo", "--id", "--revision"], &[])?;
            Ok(KnowledgeOp::Show {
                repo: knowledge_value(&v, "--repo")?,
                id: knowledge_value(&v, "--id")?,
                revision: v.get("--revision").cloned(),
            })
        }
        "update" => {
            let (v, _) = knowledge_flags(
                args,
                2,
                &["--repo", "--id", "--expected-revision", "--input"],
                &[],
            )?;
            Ok(KnowledgeOp::Update {
                repo: knowledge_value(&v, "--repo")?,
                id: knowledge_value(&v, "--id")?,
                expected_revision: knowledge_value(&v, "--expected-revision")?,
                input: knowledge_value(&v, "--input")?,
            })
        }
        "history" => {
            let (v, _) = knowledge_flags(
                args,
                2,
                &["--repo", "--id", "--limit", "--offset", "--generation"],
                &[],
            )?;
            Ok(KnowledgeOp::History {
                repo: knowledge_value(&v, "--repo")?,
                id: knowledge_value(&v, "--id")?,
                limit: v.get("--limit").cloned(),
                offset: v.get("--offset").cloned(),
                generation: v.get("--generation").cloned(),
            })
        }
        "search" => {
            let (v, flags) = knowledge_flags(
                args,
                2,
                &[
                    "--repo",
                    "--query",
                    "--path",
                    "--kind",
                    "--limit",
                    "--offset",
                    "--generation",
                ],
                &[
                    "--semantic",
                    "--include-archived",
                    "--include-superseded",
                    "--include-retracted",
                ],
            )?;
            Ok(KnowledgeOp::Search {
                repo: knowledge_value(&v, "--repo")?,
                query: v.get("--query").cloned(),
                path: v.get("--path").cloned(),
                kind: v.get("--kind").cloned(),
                semantic: flags.contains("--semantic"),
                include_archived: flags.contains("--include-archived"),
                include_superseded: flags.contains("--include-superseded"),
                include_retracted: flags.contains("--include-retracted"),
                limit: v.get("--limit").cloned(),
                offset: v.get("--offset").cloned(),
                generation: v.get("--generation").cloned(),
            })
        }
        "link" => {
            let (v, _) = knowledge_flags(args, 2, &["--repo", "--input"], &[])?;
            Ok(KnowledgeOp::Link {
                repo: knowledge_value(&v, "--repo")?,
                input: knowledge_value(&v, "--input")?,
            })
        }
        "unlink" => {
            let (v, _) = knowledge_flags(args, 2, &["--repo", "--relation", "--input"], &[])?;
            Ok(KnowledgeOp::Unlink {
                repo: knowledge_value(&v, "--repo")?,
                relation: knowledge_value(&v, "--relation")?,
                input: knowledge_value(&v, "--input")?,
            })
        }
        "bind" => {
            let (v, _) = knowledge_flags(
                args,
                2,
                &["--repo", "--path", "--line", "--col", "--symbol", "--input"],
                &[],
            )?;
            Ok(KnowledgeOp::Bind {
                repo: knowledge_value(&v, "--repo")?,
                path: knowledge_value(&v, "--path")?,
                line: knowledge_value(&v, "--line")?,
                col: knowledge_value(&v, "--col")?,
                symbol: v.get("--symbol").cloned(),
                input: knowledge_value(&v, "--input")?,
            })
        }
        "unbind" => {
            let (v, _) = knowledge_flags(args, 2, &["--repo", "--binding", "--input"], &[])?;
            Ok(KnowledgeOp::Unbind {
                repo: knowledge_value(&v, "--repo")?,
                binding: knowledge_value(&v, "--binding")?,
                input: knowledge_value(&v, "--input")?,
            })
        }
        "at" => {
            let (v, _) = knowledge_flags(
                args,
                2,
                &[
                    "--repo",
                    "--path",
                    "--line",
                    "--col",
                    "--symbol",
                    "--limit",
                    "--offset",
                    "--generation",
                ],
                &[],
            )?;
            Ok(KnowledgeOp::At {
                repo: knowledge_value(&v, "--repo")?,
                path: knowledge_value(&v, "--path")?,
                line: knowledge_value(&v, "--line")?,
                col: knowledge_value(&v, "--col")?,
                symbol: v.get("--symbol").cloned(),
                limit: v.get("--limit").cloned(),
                offset: v.get("--offset").cloned(),
                generation: v.get("--generation").cloned(),
            })
        }
        "related" => {
            let (v, flags) = knowledge_flags(
                args,
                2,
                &[
                    "--repo",
                    "--id",
                    "--revision",
                    "--direction",
                    "--limit",
                    "--offset",
                    "--generation",
                ],
                &["--include-retracted"],
            )?;
            Ok(KnowledgeOp::Related {
                repo: knowledge_value(&v, "--repo")?,
                id: knowledge_value(&v, "--id")?,
                revision: v.get("--revision").cloned(),
                direction: v
                    .get("--direction")
                    .cloned()
                    .unwrap_or_else(|| "outbound".to_string()),
                include_retracted: flags.contains("--include-retracted"),
                limit: v.get("--limit").cloned(),
                offset: v.get("--offset").cloned(),
                generation: v.get("--generation").cloned(),
            })
        }
        "export" => {
            let (v, _) = knowledge_flags(args, 2, &["--repo", "--format", "--out"], &[])?;
            Ok(KnowledgeOp::Export {
                repo: knowledge_value(&v, "--repo")?,
                format: v.get("--format").cloned(),
                out: v.get("--out").cloned(),
            })
        }
        "import" => {
            let (v, _) = knowledge_flags(args, 2, &["--repo", "--file"], &[])?;
            Ok(KnowledgeOp::Import {
                repo: knowledge_value(&v, "--repo")?,
                file: knowledge_value(&v, "--file")?,
            })
        }
        "backup" => {
            let (v, _) = knowledge_flags(args, 2, &["--repo", "--out"], &[])?;
            Ok(KnowledgeOp::Backup {
                repo: knowledge_value(&v, "--repo")?,
                out: knowledge_value(&v, "--out")?,
            })
        }
        "restore" => {
            let (v, flags) = knowledge_flags(args, 2, &["--repo", "--file"], &["--overwrite"])?;
            Ok(KnowledgeOp::Restore {
                repo: knowledge_value(&v, "--repo")?,
                file: knowledge_value(&v, "--file")?,
                overwrite: flags.contains("--overwrite"),
            })
        }
        "verify" => {
            let (v, _) = knowledge_flags(args, 2, &["--repo"], &[])?;
            Ok(KnowledgeOp::Verify {
                repo: knowledge_value(&v, "--repo")?,
            })
        }
        _ => Err(crate::usage()),
    }
}

/// A `watch` numeric flag: an integer in `min..=max`, otherwise usage (exit 2).
fn watch_value(value: &str, min: u64, max: u64) -> Result<u64, String> {
    match value.parse::<u64>() {
        Ok(n) if (min..=max).contains(&n) => Ok(n),
        _ => Err(crate::usage()),
    }
}

/// Consume `--flag value` or `--flag=value` at `args[*i]`; `None` when the
/// token is not that flag (index untouched) or the value is missing.
/// `riltra vault <sub> [path] [--flag value]...`: each flag once, nothing unknown.
fn parse_vault(args: &[String]) -> Result<VaultOp, String> {
    let sub = args.first().ok_or_else(crate::usage)?.as_str();
    let positional = matches!(
        sub,
        "read" | "search" | "links" | "backlinks" | "history" | "update" | "move" | "delete"
    );
    let flags: &[&str] = match sub {
        "init" => &["--path"],
        "status" | "read" | "links" | "backlinks" | "delete" => &[],
        "search" => &["--limit", "--offset"],
        "history" => &["--limit"],
        "list" => &["--zone", "--project", "--limit", "--offset"],
        "create" => &["--zone", "--name", "--file"],
        "update" => &["--expected-hash", "--file"],
        "move" => &["--to"],
        "backup" => &["--out"],
        "verify" => &["--from"],
        "restore" => &["--from", "--path"],
        _ => return Err(crate::usage()),
    };
    let mut i = 1;
    let mut target = String::new();
    if positional {
        target = args.get(i).ok_or_else(crate::usage)?.clone();
        i += 1;
    }
    let mut values: Vec<Option<String>> = vec![None; flags.len()];
    while i < args.len() {
        let found = flags
            .iter()
            .enumerate()
            .find_map(|(n, flag)| take_value(args, &mut i, flag).map(|v| (n, v)));
        match found {
            Some((n, value)) if values[n].is_none() => values[n] = Some(value),
            _ => return Err(crate::usage()),
        }
    }
    let value = |flag: &str| {
        flags
            .iter()
            .position(|f| *f == flag)
            .and_then(|n| values[n].clone())
    };
    let need = |flag: &str| value(flag).ok_or_else(crate::usage);
    let zone = |text: String| {
        Zone::ALL
            .into_iter()
            .find(|z| z.as_str() == text)
            .ok_or_else(crate::usage)
    };
    let number = |flag: &str| {
        value(flag)
            .map(|v| v.parse::<usize>().map_err(|_| crate::usage()))
            .transpose()
    };
    let page = Page {
        limit: number("--limit")?,
        offset: number("--offset")?,
    };
    Ok(match sub {
        "init" => VaultOp::Init {
            path: need("--path")?,
        },
        "status" => VaultOp::Status,
        "list" => VaultOp::List {
            zone: value("--zone").map(zone).transpose()?,
            project: value("--project"),
            page,
        },
        "read" => VaultOp::Read { path: target },
        "search" => VaultOp::Search {
            query: target,
            page,
        },
        "links" => VaultOp::Links { path: target },
        "backlinks" => VaultOp::Backlinks { path: target },
        "history" => VaultOp::History {
            path: target,
            limit: page.limit,
        },
        "create" => VaultOp::Create {
            zone: zone(need("--zone")?)?,
            name: need("--name")?,
            file: need("--file")?,
        },
        "update" => VaultOp::Update {
            path: target,
            expected_hash: need("--expected-hash")?,
            file: need("--file")?,
        },
        "move" => VaultOp::Move {
            path: target,
            to: zone(need("--to")?)?,
        },
        "delete" => VaultOp::Delete { path: target },
        "backup" => VaultOp::Backup {
            out: need("--out")?,
        },
        "verify" => VaultOp::Verify {
            from: need("--from")?,
        },
        _ => VaultOp::Restore {
            from: need("--from")?,
            path: need("--path")?,
        },
    })
}

fn take_value(args: &[String], i: &mut usize, flag: &str) -> Option<String> {
    let token = args.get(*i)?;
    if let Some(rest) = token.strip_prefix(flag) {
        if let Some(value) = rest.strip_prefix('=') {
            *i += 1;
            return Some(value.to_string());
        }
        if rest.is_empty() {
            *i += 1;
            let value = args.get(*i)?.clone();
            *i += 1;
            return Some(value);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{parse, Command, KnowledgeOp, SemanticOp, VaultOp};
    use crate::vault::{Page, Zone};

    fn p(args: &[&str]) -> Result<Command, String> {
        parse(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn vault_commands_parse() {
        let text = String::from;
        let cases: &[(&[&str], VaultOp)] = &[
            (&["init", "--path", "d"], VaultOp::Init { path: text("d") }),
            (&["status"], VaultOp::Status),
            (
                &["list", "--zone", "Wiki", "--project=p"],
                VaultOp::List {
                    zone: Some(Zone::Wiki),
                    project: Some(text("p")),
                    page: Page::default(),
                },
            ),
            (
                &["read", "Wiki/a.md"],
                VaultOp::Read {
                    path: text("Wiki/a.md"),
                },
            ),
            (
                &["search", "two words"],
                VaultOp::Search {
                    query: text("two words"),
                    page: Page::default(),
                },
            ),
            (&["links", "a"], VaultOp::Links { path: text("a") }),
            (&["backlinks", "a"], VaultOp::Backlinks { path: text("a") }),
            (
                &["create", "--zone", "Scratch", "--name", "n", "--file", "f"],
                VaultOp::Create {
                    zone: Zone::Scratch,
                    name: text("n"),
                    file: text("f"),
                },
            ),
            (
                &["update", "a", "--expected-hash", "h", "--file", "f"],
                VaultOp::Update {
                    path: text("a"),
                    expected_hash: text("h"),
                    file: text("f"),
                },
            ),
            (
                &["move", "a", "--to", "Workspace"],
                VaultOp::Move {
                    path: text("a"),
                    to: Zone::Workspace,
                },
            ),
            (&["delete", "a"], VaultOp::Delete { path: text("a") }),
            (
                &["backup", "--out", "d"],
                VaultOp::Backup { out: text("d") },
            ),
            (
                &["verify", "--from", "d"],
                VaultOp::Verify { from: text("d") },
            ),
            (
                &["restore", "--from", "d", "--path", "e"],
                VaultOp::Restore {
                    from: text("d"),
                    path: text("e"),
                },
            ),
        ];
        for (args, expected) in cases {
            let args: Vec<&str> = std::iter::once("vault")
                .chain(args.iter().copied())
                .collect();
            let Ok(Command::Vault(op)) = p(&args) else {
                panic!("{args:?} did not parse");
            };
            assert_eq!(&op, expected, "{args:?}");
            let mut extra = args.clone();
            extra.push("--bogus");
            assert!(p(&extra).is_err(), "{extra:?}");
        }
        for bad in [
            &["vault"][..],
            &["vault", "nope"],
            &["vault", "read"],
            &["vault", "init"],
            &["vault", "list", "--zone", "wiki"],
            &["vault", "move", "a", "--to", "Trash"],
            &["vault", "create", "--zone", "Scratch", "--name", "n"],
            &["vault", "backup", "--out", "a", "--out", "b"],
        ] {
            assert!(p(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn query_takes_the_text_value_even_when_it_starts_with_a_dash() {
        assert!(matches!(
            p(&["query", "--repo", "r", "--text", "--save", "--limit", "5"]),
            Ok(Command::Query { ref repo, ref text, limit: Some(ref l), .. })
                if repo == "r" && text == "--save" && l == "5"
        ));
        assert!(matches!(
            p(&["query", "--repo=r", "--text=a b"]),
            Ok(Command::Query { limit: None, .. })
        ));
        assert!(p(&["query", "--repo", "r"]).is_err());
        assert!(p(&["query", "--text", "a"]).is_err());
        assert!(p(&["query", "--repo", "r", "--text", "a", "--offset", "1"]).is_err());
        assert!(p(&["query", "--repo", "r", "--text"]).is_err());
    }

    #[test]
    fn mcp_flags_are_independent_and_not_repeatable() {
        assert_eq!(
            p(&["mcp"]),
            Ok(Command::Mcp {
                vault_write: false,
                vault_ui: false,
                all_tools: false,
                compact: false
            })
        );
        assert_eq!(
            p(&["mcp", "--compact"]),
            Ok(Command::Mcp {
                vault_write: false,
                vault_ui: false,
                all_tools: false,
                compact: true
            })
        );
        assert!(p(&["mcp", "--compact", "--compact"]).is_err());
        assert!(p(&["mcp", "--compat"]).is_err());
    }

    #[test]
    fn query_takes_a_bare_expand_flag_at_most_once() {
        assert!(matches!(
            p(&["query", "--repo", "r", "--text", "a b", "--expand"]),
            Ok(Command::Query { expand: true, .. })
        ));
        assert!(matches!(
            p(&["query", "--repo", "r", "--text", "a b"]),
            Ok(Command::Query { expand: false, .. })
        ));
        assert!(matches!(
            p(&["query", "--repo", "r", "--text", "--expand"]),
            Ok(Command::Query { ref text, expand: false, .. }) if text == "--expand"
        ));
        assert!(p(&["query", "--repo", "r", "--text", "a", "--expand=x"]).is_err());
        assert!(p(&["query", "--repo", "r", "--text", "a", "--expand", "--expand"]).is_err());
    }

    #[test]
    fn parses_init_with_name_forms() {
        assert!(matches!(
            p(&["init", "--repo", "D:/r", "--name", "r"]),
            Ok(Command::Init { .. })
        ));
        assert!(matches!(
            p(&["init", "--repo=work/r"]),
            Ok(Command::Init { repo, name: None, allow_external_git: false }) if repo == "work/r"
        ));
        assert!(matches!(
            p(&["init", "--allow-external-git", "--repo", "r"]),
            Ok(Command::Init {
                allow_external_git: true,
                ..
            })
        ));
        assert!(p(&["init", "--repo", "r", "--allow-external-git=x"]).is_err());
    }

    #[test]
    fn rejects_init_without_repo() {
        assert!(p(&["init"]).is_err());
        assert!(p(&["init", "--repo"]).is_err());
        assert!(p(&["init", "--name", "x"]).is_err());
    }

    #[test]
    fn parses_repo_subcommands() {
        assert!(matches!(p(&["repo", "list"]), Ok(Command::RepoList)));
        assert!(matches!(
            p(&["repo", "status", "--repo", "r"]),
            Ok(Command::RepoStatus { .. })
        ));
        assert!(p(&["repo"]).is_err());
        assert!(p(&["repo", "status"]).is_err());
        assert!(p(&["repo", "drop", "--repo", "r"]).is_err());
    }

    #[test]
    fn parses_overview_with_required_repo() {
        assert!(matches!(
            p(&["overview", "--repo", "r"]),
            Ok(Command::Overview { repo }) if repo == "r"
        ));
        assert!(matches!(
            p(&["overview", "--repo=r"]),
            Ok(Command::Overview { repo }) if repo == "r"
        ));
        assert!(p(&["overview"]).is_err());
        assert!(p(&["overview", "--repo", "r", "--json"]).is_err());
    }

    #[test]
    fn parses_map_defaults_and_flags() {
        assert_eq!(
            p(&["map", "--repo", "r"]),
            Ok(Command::Map {
                repo: "r".to_string(),
                depth: 2,
                markdown: false,
            })
        );
        assert_eq!(
            p(&["map", "--repo=r", "--depth=4", "--format", "markdown"]),
            Ok(Command::Map {
                repo: "r".to_string(),
                depth: 4,
                markdown: true,
            })
        );
        assert_eq!(
            p(&["map", "--repo", "r", "--format", "json"]),
            Ok(Command::Map {
                repo: "r".to_string(),
                depth: 2,
                markdown: false,
            })
        );
        assert!(p(&["map", "--repo", "r", "--depth", "0"]).is_err());
        assert!(p(&["map", "--repo", "r", "--depth", "5"]).is_err());
        assert!(p(&["map", "--repo", "r", "--format", "xml"]).is_err());
        assert!(p(&["map"]).is_err());
        assert!(p(&["map", "--repo", "r", "--json"]).is_err());
    }

    #[test]
    fn parses_doctor_with_optional_repo() {
        assert!(matches!(p(&["doctor"]), Ok(Command::Doctor { repo: None })));
        assert!(matches!(
            p(&["doctor", "--repo", "r"]),
            Ok(Command::Doctor { repo: Some(_) })
        ));
        assert!(p(&["doctor", "--repo"]).is_err());
    }

    #[test]
    fn parses_scan_with_paths_and_symbol() {
        assert!(matches!(
            p(&["scan", "--repo", "r"]),
            Ok(Command::Scan { paths, symbol: None, .. }) if paths.is_empty()
        ));
        assert!(matches!(
            p(&[
                "scan",
                "--repo",
                "r",
                "--path",
                "a.py",
                "--path=b.py",
                "--symbol",
                "f"
            ]),
            Ok(Command::Scan { .. })
        ));
        assert!(p(&["scan"]).is_err());
        assert!(p(&["scan", "--path", "a.py"]).is_err());
    }

    #[test]
    fn parses_semantic_setup() {
        assert_eq!(
            p(&["semantic", "setup", "--repo", "r"]),
            Ok(Command::Semantic {
                op: SemanticOp::Setup {
                    repo: "r".to_string(),
                    lsp_server: None,
                },
            })
        );
        assert_eq!(
            p(&["semantic", "setup", "--repo", "r", "--lsp-server=/x"]),
            Ok(Command::Semantic {
                op: SemanticOp::Setup {
                    repo: "r".to_string(),
                    lsp_server: Some("/x".to_string()),
                },
            })
        );
    }

    #[test]
    fn semantic_setup_rejects_usage_errors() {
        assert!(p(&["semantic", "setup", "--repo=r", "--lsp-server="]).is_err());
        assert!(p(&["semantic", "setup", "--repo", "r", "--lsp-server", ""]).is_err());
        assert!(p(&["semantic", "setup"]).is_err());
        assert!(p(&["semantic", "setup", "--repo", "r", "--bogus"]).is_err());
    }

    #[test]
    fn parses_semantic_commands() {
        assert!(matches!(
            p(&["semantic", "import", "--repo", "r", "--scip", "i.scip"]),
            Ok(Command::Semantic {
                op: SemanticOp::Import { claim: None, .. }
            })
        ));
        assert!(matches!(
            p(&[
                "semantic",
                "import",
                "--repo",
                "r",
                "--scip",
                "i.scip",
                "--source-digest",
                "ab"
            ]),
            Ok(Command::Semantic {
                op: SemanticOp::Import { claim: Some(_), .. }
            })
        ));
        assert!(matches!(
            p(&["semantic", "status", "--repo", "r"]),
            Ok(Command::Semantic {
                op: SemanticOp::Status { .. }
            })
        ));
        assert!(matches!(
            p(
                &[
                    "semantic", "query", "--repo", "r", "--path", "a.py", "--line", "3", "--col",
                    "5"
                ]
            ),
            Ok(Command::Semantic {
                op: SemanticOp::Query {
                    refs: false,
                    lsp_server: None,
                    ..
                }
            })
        ));
        assert!(matches!(
            p(&[
                "semantic", "query", "--repo", "r", "--path", "a.py", "--line", "3", "--col", "5",
                "--refs"
            ]),
            Ok(Command::Semantic {
                op: SemanticOp::Query { refs: true, .. }
            })
        ));
        // M6 boundary: no traversal flags exist; unknown flags are usage errors.
        assert!(p(&[
            "semantic",
            "query",
            "--repo",
            "r",
            "--path",
            "a.py",
            "--line",
            "3",
            "--col",
            "5",
            "--refs",
            "--refs-depth",
            "2"
        ])
        .is_err());
        assert!(p(&["semantic", "import", "--repo", "r"]).is_err());
        assert!(p(&["semantic", "query", "--repo", "r", "--path", "a.py"]).is_err());
        assert!(p(&["semantic", "frobnicate", "--repo", "r"]).is_err());
        assert!(p(&["semantic"]).is_err());
    }

    #[test]
    fn parses_knowledge_vector_lifecycle_commands() {
        assert!(matches!(
            p(&[
                "knowledge", "vector", "build", "--repo", "r", "--model-dir", "model"
            ]),
            Ok(Command::Knowledge {
                op: KnowledgeOp::VectorBuild { repo, model_dir }
            }) if repo == "r" && model_dir == "model"
        ));
        assert!(matches!(
            p(&["knowledge", "vector", "status", "--repo", "r"]),
            Ok(Command::Knowledge { op: KnowledgeOp::VectorStatus { repo } }) if repo == "r"
        ));
        assert!(matches!(
            p(&["knowledge", "vector", "clear", "--repo", "r"]),
            Ok(Command::Knowledge { op: KnowledgeOp::VectorClear { repo } }) if repo == "r"
        ));
        assert!(p(&["knowledge", "vector", "build", "--repo", "r"]).is_err());
        assert!(p(&["knowledge", "vector", "status"]).is_err());
        assert!(p(&["knowledge", "vector", "unknown", "--repo", "r"]).is_err());
    }

    #[test]
    fn parses_knowledge_search_semantic_option() {
        assert!(matches!(
            p(&[
                "knowledge",
                "search",
                "--repo",
                "r",
                "--query",
                "q",
                "--semantic"
            ]),
            Ok(Command::Knowledge {
                op: KnowledgeOp::Search { semantic: true, .. }
            })
        ));
        assert!(matches!(
            p(&["knowledge", "search", "--repo", "r", "--query", "q"]),
            Ok(Command::Knowledge {
                op: KnowledgeOp::Search {
                    semantic: false,
                    ..
                }
            })
        ));
    }

    #[test]
    fn parses_index_full_flag() {
        assert!(matches!(
            p(&["index", "--repo", "r", "--full"]),
            Ok(Command::Index { repo, full: true, .. }) if repo == "r"
        ));
        assert!(matches!(
            p(&["index", "--repo", "r"]),
            Ok(Command::Index { repo, full: false, .. }) if repo == "r"
        ));
        assert!(p(&["index", "--repo", "r", "--full=x"]).is_err());
        assert!(p(&["index", "--repo", "r", "bogus"]).is_err());
    }

    #[test]
    fn parses_watch_defaults_and_bounds() {
        assert!(matches!(
            p(&["watch", "--repo", "r"]),
            Ok(Command::Watch {
                repo,
                interval_ms: 1000,
                debounce_ms: 500,
                max_wait_ms: 10_000,
                max_builds: None,
            }) if repo == "r"
        ));
        // C9: an omitted ceiling follows the debounce when the debounce is longer.
        assert!(matches!(
            p(&["watch", "--repo", "r", "--debounce-ms", "30000"]),
            Ok(Command::Watch {
                debounce_ms: 30_000,
                max_wait_ms: 30_000,
                ..
            })
        ));
        assert!(matches!(
            p(&[
                "watch",
                "--repo",
                "r",
                "--interval-ms=200",
                "--max-builds",
                "3"
            ]),
            Ok(Command::Watch {
                interval_ms: 200,
                max_builds: Some(3),
                ..
            })
        ));
        assert!(p(&[
            "watch",
            "--repo",
            "r",
            "--debounce-ms",
            "3000",
            "--max-wait-ms",
            "2000"
        ])
        .is_err());
        assert!(p(&["watch", "--repo", "r", "--interval-ms=50"]).is_err());
        assert!(p(&["watch", "--repo", "r", "--interval-ms", "60001"]).is_err());
        assert!(p(&["watch", "--repo", "r", "--debounce-ms", "60001"]).is_err());
        assert!(p(&["watch", "--repo", "r", "--max-wait-ms", "999"]).is_err());
        assert!(p(&["watch", "--repo", "r", "--max-builds", "0"]).is_err());
        assert!(p(&["watch"]).is_err());
        assert!(p(&["watch", "--repo", "r", "--bogus"]).is_err());
    }

    #[test]
    fn parses_progress_flag_for_scan_and_index() {
        assert!(matches!(
            p(&["scan", "--repo", "r", "--progress"]),
            Ok(Command::Scan { progress: true, .. })
        ));
        assert!(matches!(
            p(&["scan", "--repo", "r"]),
            Ok(Command::Scan {
                progress: false,
                ..
            })
        ));
        assert!(matches!(
            p(&["index", "--repo", "r", "--progress"]),
            Ok(Command::Index { progress: true, .. })
        ));
        assert!(matches!(
            p(&["index", "--repo", "r"]),
            Ok(Command::Index {
                progress: false,
                ..
            })
        ));
        assert!(p(&["index", "status", "--repo", "r", "--progress"]).is_err());
    }

    #[test]
    fn parses_index_and_search() {
        assert!(matches!(
            p(&["index", "--repo", "r"]),
            Ok(Command::Index { .. })
        ));
        assert!(matches!(
            p(&["index", "status", "--repo", "r"]),
            Ok(Command::IndexStatus { .. })
        ));
        assert!(p(&["index"]).is_err());
        assert!(p(&["index", "status"]).is_err());
        assert!(p(&["index", "bogus", "--repo", "r"]).is_err());
        assert!(matches!(
            p(&["search", "--repo", "r", "--symbol", "f"]),
            Ok(Command::Search {
                limit: None,
                offset: None,
                ..
            })
        ));
        assert!(matches!(
            p(&[
                "search",
                "--repo",
                "r",
                "--symbol",
                "f",
                "--limit",
                "10",
                "--offset=5"
            ]),
            Ok(Command::Search { .. })
        ));
        assert!(p(&["search", "--repo", "r"]).is_err());
        assert!(p(&["search", "--symbol", "f"]).is_err());
    }

    #[test]
    fn parses_agent_block_without_arguments_only() {
        assert!(matches!(p(&["agent-block"]), Ok(Command::AgentBlock)));
        assert!(p(&["agent-block", "extra"]).is_err());
        assert!(p(&["agent-block", "--repo", "x"]).is_err());
        assert!(p(&["agent-block", "--help"]).is_err());
    }

    #[test]
    fn rejects_unknown_commands() {
        assert!(p(&["index"]).is_err());
        assert!(p(&["repo", "list", "extra"]).is_err());
        assert!(p(&["--bogus"]).is_err());
    }

    #[test]
    fn parses_knowledge_subcommands_and_flag_forms() {
        assert!(matches!(
            p(&["knowledge", "create", "--repo", "r", "--input", "-"]),
            Ok(Command::Knowledge { .. })
        ));
        assert!(matches!(
            p(&["knowledge", "create", "--repo=r", "--input=-"]),
            Ok(Command::Knowledge { .. })
        ));
        assert!(matches!(
            p(&[
                "knowledge",
                "show",
                "--repo",
                "r",
                "--id",
                "d1",
                "--revision",
                "2"
            ]),
            Ok(Command::Knowledge { .. })
        ));
        assert!(matches!(
            p(&[
                "knowledge",
                "search",
                "--repo",
                "r",
                "--query",
                "x",
                "--include-archived",
                "--include-superseded",
                "--include-retracted"
            ]),
            Ok(Command::Knowledge { .. })
        ));
        assert!(matches!(
            p(&[
                "knowledge",
                "related",
                "--repo",
                "r",
                "--id",
                "d1",
                "--direction",
                "inbound",
                "--include-retracted"
            ]),
            Ok(Command::Knowledge { .. })
        ));
        // Missing required flags and unknown subcommands are usage errors.
        assert!(p(&["knowledge", "create", "--repo", "r"]).is_err());
        assert!(p(&["knowledge", "show", "--repo", "r"]).is_err());
        assert!(p(&[
            "knowledge",
            "update",
            "--repo",
            "r",
            "--id",
            "d1",
            "--input",
            "-"
        ])
        .is_err());
        // Search parses with no query: text-or-path is enforced at runtime so
        // the refusal carries a specific message, not generic usage.
        assert!(matches!(
            p(&["knowledge", "search", "--repo", "r"]),
            Ok(Command::Knowledge { .. })
        ));
        assert!(matches!(
            p(&[
                "knowledge",
                "search",
                "--repo",
                "r",
                "--path",
                "src/main.rs"
            ]),
            Ok(Command::Knowledge { .. })
        ));
        assert!(p(&["knowledge", "frobnicate", "--repo", "r"]).is_err());
        assert!(p(&["knowledge"]).is_err());
    }

    #[test]
    fn parses_knowledge_anchor_pagination_flags() {
        assert!(matches!(
            p(&[
                "knowledge",
                "at",
                "--repo",
                "r",
                "--path",
                "src/lib.rs",
                "--line",
                "1",
                "--col",
                "1",
                "--limit",
                "1",
                "--offset",
                "1",
                "--generation",
                "2"
            ]),
            Ok(Command::Knowledge { .. })
        ));
    }

    #[test]
    fn parses_bind_symbol_as_value() {
        for symbol in ["--symbol", "--symbol=scip-sym"] {
            let mut args = vec![
                "knowledge",
                "bind",
                "--repo",
                "r",
                "--path",
                "a.rs",
                "--line",
                "1",
                "--col",
                "1",
                symbol,
            ];
            if symbol == "--symbol" {
                args.push("scip-sym");
            }
            args.extend(["--input", "-"]);
            assert!(
                matches!(p(&args), Ok(Command::Knowledge { op: KnowledgeOp::Bind { symbol: Some(s), .. } }) if s == "scip-sym")
            );
        }
    }

    #[test]
    fn parses_at_symbol_as_value() {
        for symbol in ["--symbol", "--symbol=scip-sym"] {
            let mut args = vec![
                "knowledge",
                "at",
                "--repo",
                "r",
                "--path",
                "a.rs",
                "--line",
                "1",
                "--col",
                "1",
                symbol,
            ];
            if symbol == "--symbol" {
                args.push("scip-sym");
            }
            assert!(
                matches!(p(&args), Ok(Command::Knowledge { op: KnowledgeOp::At { symbol: Some(s), .. } }) if s == "scip-sym")
            );
        }
    }
}
