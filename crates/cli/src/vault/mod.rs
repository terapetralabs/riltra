// SPDX-License-Identifier: Apache-2.0
//! Markdown vault with three zones (RILTRA_UI_DESIGN, "Amandemen konsep v2").

pub mod backup;
pub mod cli;
pub mod location;
pub mod note;
pub mod record;
pub mod scan;
pub mod write;

/// The zone of a note is its top folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    Scratch,
    Workspace,
    Wiki,
}

impl Zone {
    pub const ALL: [Zone; 3] = [Zone::Scratch, Zone::Workspace, Zone::Wiki];

    pub fn as_str(self) -> &'static str {
        match self {
            Zone::Scratch => "Scratch",
            Zone::Workspace => "Workspace",
            Zone::Wiki => "Wiki",
        }
    }
}

/// The path a write came through. It is not an authenticated identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Writer {
    McpAgent,
    CliTty,
    CliPipe,
    /// The desktop app, through `riltra mcp --vault-ui`.
    #[cfg_attr(not(test), allow(dead_code))] // Built by the MCP tools, added with them.
    Ui,
}

impl Writer {
    pub fn as_str(self) -> &'static str {
        match self {
            Writer::McpAgent => "mcp-agent",
            Writer::CliTty => "cli-tty",
            Writer::CliPipe => "cli-pipe",
            Writer::Ui => "ui",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Human,
    Agent,
    Unknown,
}

impl Origin {
    pub fn as_str(self) -> &'static str {
        match self {
            Origin::Human => "human",
            Origin::Agent => "agent",
            Origin::Unknown => "unknown",
        }
    }
}

/// Which part of a note list to return; unset fields take the defaults.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Page {
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}

/// Why an operation was refused. `code` is part of the CLI and MCP contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub code: &'static str,
    pub message: String,
    pub items: Vec<String>,
}

impl Refusal {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Refusal {
            code,
            message: message.into(),
            items: Vec::new(),
        }
    }
}
