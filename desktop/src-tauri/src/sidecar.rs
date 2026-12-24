// SPDX-License-Identifier: Apache-2.0
//! One bundled `riltra mcp` process: fixed argv, no shell, a kill-on-close job object that
//! is assigned before the process runs, and its own temp folder.

use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::task::{ready, Context, Poll};
use std::time::Duration;

use process_wrap::tokio::{ChildWrapper, CommandWrap, KillOnDrop};
use rmcp::model::{CallToolRequest, CallToolRequestParams, ClientRequest};
use rmcp::service::{PeerRequestOptions, RequestHandle, RunningService};
use rmcp::{RoleClient, ServiceExt};
use serde_json::Value;
use tokio::io::{AsyncRead, ReadBuf};
use tokio::sync::oneshot;

/// The tools the flows need, and the vault writes made for this app. Everything else is
/// refused here, whoever asks: the agent writes and `riltra_code_semantic` (which can
/// start a provider) included.
pub const ALLOWLIST: [&str; 24] = [
    "riltra_repo_list",
    "riltra_repo_status",
    "riltra_project_map",
    "riltra_code_search",
    "riltra_code_query",
    "riltra_code_packet",
    "riltra_code_callers",
    "riltra_code_callees",
    "riltra_code_impact",
    "riltra_code_changes",
    "riltra_change_checks",
    "riltra_knowledge_search",
    "riltra_knowledge_show",
    "riltra_knowledge_related",
    "riltra_vault_status",
    "riltra_note_list",
    "riltra_note_read",
    "riltra_note_search",
    "riltra_note_links",
    "riltra_note_history",
    "riltra_ui_note_create",
    "riltra_ui_note_update",
    "riltra_ui_note_move",
    "riltra_ui_vault_init",
];

/// The longest answer (one protocol line) the app reads into memory.
pub const MAX_LINE: usize = 8 * 1024 * 1024;

/// The sidecar's stdout, ending in an error once a line passes `max`.
struct Capped<R> {
    inner: R,
    line: usize,
    max: usize,
    over: Arc<AtomicBool>,
}

impl<R: AsyncRead + Unpin> AsyncRead for Capped<R> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        ready!(Pin::new(&mut self.inner).poll_read(cx, buf))?;
        for &byte in &buf.filled()[before..] {
            self.line = if byte == b'\n' { 0 } else { self.line + 1 };
            if self.line > self.max {
                self.over.store(true, Ordering::Relaxed);
                return Poll::Ready(Err(io::ErrorKind::InvalidData.into()));
            }
        }
        Poll::Ready(Ok(()))
    }
}

#[derive(Clone)]
pub struct Launch {
    pub bin: PathBuf,
    /// Folder of this app instance; every sidecar gets its own TMP/TEMP below it.
    pub temp_root: PathBuf,
    /// `MAX_LINE` in the app.
    pub max_line: usize,
    /// Extra environment for the sidecar. Empty in the app.
    pub env: Vec<(String, String)>,
}

pub enum Startup {
    Failed(String),
    TimedOut,
}

pub struct Sidecar {
    child: Box<dyn ChildWrapper>,
    service: RunningService<RoleClient, ()>,
    pub version: String,
    temp: PathBuf,
    over: Arc<AtomicBool>,
}

impl Sidecar {
    /// `home` is set as `RILTRA_HOME`; without it the sidecar inherits the environment of
    /// the app. Dropping the sender of `abort` gives the start up.
    pub async fn spawn(
        launch: &Launch,
        home: Option<&Path>,
        limit: Duration,
        abort: oneshot::Receiver<()>,
    ) -> Result<Sidecar, Startup> {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let temp = launch.temp_root.join(format!("sidecar-{n}"));
        std::fs::create_dir_all(&temp).map_err(|e| Startup::Failed(format!("temp: {e}")))?;
        // Leaving the `select!` drops an unfinished start, which kills its process.
        let spawned = tokio::select! {
            got = tokio::time::timeout(limit, Sidecar::spawn_in(launch, home, &temp)) => match got {
                Ok(spawned) => spawned.map_err(Startup::Failed),
                Err(_) => Err(Startup::TimedOut),
            },
            _ = abort => Err(Startup::Failed("aborted".into())),
        };
        if spawned.is_err() {
            remove_temp(&temp).await;
        }
        spawned
    }

    async fn spawn_in(
        launch: &Launch,
        home: Option<&Path>,
        temp: &Path,
    ) -> Result<Sidecar, String> {
        let mut command = CommandWrap::with_new(&launch.bin, |c| {
            c.args(["mcp", "--all-tools", "--vault-ui"])
                .envs(launch.env.iter().map(|(k, v)| (k, v)))
                .env("TMP", temp)
                .env("TEMP", temp)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null());
            if let Some(home) = home {
                c.env("RILTRA_HOME", home);
            }
        });
        command.wrap(KillOnDrop);
        // shortcut: Windows only. The design leaves process lifetime on macOS and Linux
        // open; it must be decided before a package for them exists.
        #[cfg(windows)]
        {
            // The flags go through the wrapper: `JobObject` sets them itself, and starts
            // the child suspended until the job is assigned.
            command.wrap(process_wrap::tokio::CreationFlags(
                windows::Win32::System::Threading::CREATE_NO_WINDOW,
            ));
            command.wrap(process_wrap::tokio::JobObject);
        }
        let mut child = command.spawn().map_err(|e| format!("spawn: {e}"))?;
        let stdout = child.stdout().take().ok_or("no stdout")?;
        let stdin = child.stdin().take().ok_or("no stdin")?;
        let over = Arc::new(AtomicBool::new(false));
        let stdout = Capped {
            inner: stdout,
            line: 0,
            max: launch.max_line,
            over: over.clone(),
        };
        let service = ().serve((stdout, stdin)).await.map_err(|e| format!("initialize: {e}"))?;
        let info = serde_json::to_value(service.peer_info()).map_err(|e| e.to_string())?;
        let version = info["serverInfo"]["version"].as_str().unwrap_or("?").into();
        Ok(Sidecar {
            child,
            service,
            version,
            temp: temp.to_path_buf(),
            over,
        })
    }

    /// An answer was longer than the limit; the connection is gone.
    pub fn overflowed(&self) -> bool {
        self.over.load(Ordering::Relaxed)
    }

    pub fn pid(&self) -> u32 {
        self.child.id().unwrap_or(0)
    }

    pub async fn send(&self, tool: &str, args: Value) -> Result<RequestHandle<RoleClient>, String> {
        if !ALLOWLIST.contains(&tool) {
            return Err(format!("tool not allowed: {tool}"));
        }
        let mut params = CallToolRequestParams::new(tool.to_string());
        params.arguments = args.as_object().cloned();
        self.service
            .peer()
            .send_cancellable_request(
                ClientRequest::CallToolRequest(CallToolRequest::new(params)),
                PeerRequestOptions::no_options(),
            )
            .await
            .map_err(|e| e.to_string())
    }

    /// Kill without waiting for the server to finish anything, then remove its temp folder.
    pub async fn kill(mut self) {
        let _ = self.child.start_kill();
        // With a job object this returns only when every process of the job has exited.
        let _ = self.child.wait().await;
        let _ = self.service.cancel().await;
        remove_temp(&self.temp).await;
    }
}

/// shortcut: a few retries for a handle that closes late; what stays is removed with the
/// instance folder on exit, or by the next start.
async fn remove_temp(temp: &Path) {
    for _ in 0..20 {
        match std::fs::remove_dir_all(temp) {
            Ok(()) => return,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_provider_tool_is_not_allowed() {
        assert!(!super::ALLOWLIST.contains(&"riltra_code_semantic"));
    }
}
