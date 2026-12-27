// SPDX-License-Identifier: Apache-2.0
//! The one owner of what the window shows (UI design, sections 3 and 4): one sidecar, one
//! request in flight, one queue slot per panel, kill and restart on cancel, timeout, repo
//! change or folder change. The window renders snapshots and keeps no results of its own,
//! so a reply for an earlier selection has nowhere to appear. The one thing remembered is each
//! project's last map, shown beside the panel that asks for the new one, never in its place.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rmcp::model::ServerResult;
use rmcp::service::ServiceError;
use serde::Serialize;
use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot};
use tokio::task::{JoinError, JoinHandle};
use tokio::time::Instant;

use crate::folder::{self, Origin};
use crate::sidecar::{Launch, Sidecar, Startup};
use crate::verdict::{self, IndexState, Repair};
use crate::CORE_VERSION;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    TreeScratch,
    TreeWorkspace,
    TreeWiki,
    Folder,
    Status,
    Map,
    Search,
    Detail,
    Callers,
    Callees,
    Impact,
    Changes,
    Checks,
    Notes,
    Note,
    Outbound,
    Inbound,
    VaultStatus,
    VaultList,
    VaultNote,
    VaultLinks,
    VaultHistory,
    /// The one write to the vault; navigation never drops it.
    VaultWrite,
}

/// Which change `changes` and `checks` describe.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    All,
    Unstaged,
    Staged,
    Compare,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Changeset {
    pub scope: Scope,
    /// Set for `compare` only.
    pub base: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CodeTab {
    Relations,
    Impact,
    Source,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Screen {
    Overview,
    Changes,
    Code,
    Knowledge,
    Vault,
}

#[derive(Clone)]
struct Location {
    screen: Screen,
    query: Option<Query>,
    selector: Option<Value>,
    tab: CodeTab,
    changeset: Option<Changeset>,
    note_query: Option<NoteQuery>,
    note_selector: Option<Value>,
    binding: Option<u64>,
    inspector: bool,
    area: Option<String>,
    vault_path: Option<String>,
    vault_query: VaultQuery,
}

impl Location {
    /// A screen with nothing opened on it.
    fn empty(screen: Screen) -> Location {
        Location {
            screen,
            query: None,
            selector: None,
            tab: CodeTab::Relations,
            changeset: None,
            note_query: None,
            note_selector: None,
            binding: None,
            inspector: false,
            area: None,
            vault_path: None,
            vault_query: VaultQuery::default(),
        }
    }
}

/// A tab that is not on screen. The slot of the active one is only a placeholder.
struct Tab {
    history: Vec<Location>,
    position: Option<usize>,
    info: TabInfo,
}

impl Tab {
    fn new(screen: Screen) -> Tab {
        Tab {
            history: Vec::new(),
            position: None,
            info: TabInfo {
                screen,
                label: None,
            },
        }
    }
}

/// Search by definition name, or by words (`riltra_code_query`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Name,
    Words,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Query {
    pub text: String,
    pub mode: Mode,
}

/// Search notes by their text, or by an evidence path.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NoteBy {
    Text,
    Path,
}

#[derive(Clone, Debug, PartialEq, Serialize, serde::Deserialize)]
pub struct NoteQuery {
    pub text: String,
    pub by: NoteBy,
    /// `decision`, `constraint` or `benchmark`; `None` is every kind.
    pub kind: Option<String>,
    pub archived: bool,
    pub superseded: bool,
    pub retracted: bool,
}

impl NoteQuery {
    /// The query as it is sent, or `None` if it is not sent. A path is compared byte for
    /// byte by the core, so it is not trimmed.
    fn checked(mut self) -> Option<NoteQuery> {
        if self.by == NoteBy::Text {
            self.text = self.text.trim().to_string();
        }
        let fits = match self.by {
            NoteBy::Text => self.text.chars().count() <= 200,
            NoteBy::Path => self.text.len() <= 4096,
        };
        let kind = matches!(
            self.kind.as_deref(),
            None | Some("decision" | "constraint" | "benchmark")
        );
        let valid =
            !self.text.is_empty() && !self.text.chars().any(char::is_control) && fits && kind;
        valid.then_some(self)
    }
}

/// What the vault list shows: a search (`text`), or the notes of a zone and a project.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct VaultQuery {
    pub text: Option<String>,
    pub zone: Option<String>,
    pub project: Option<String>,
    pub offset: u64,
}

/// A note to write, as the window sends it.
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum NoteWrite {
    Create {
        zone: String,
        name: String,
        content: String,
    },
    Update {
        path: String,
        expected_hash: String,
        content: String,
    },
    Move {
        path: String,
        expected_hash: String,
        to: String,
    },
}

/// A move whose answer never came: the note is at one of these two paths.
struct LostMove {
    from: String,
    to: String,
    /// The old path was not found, and the new one is being read.
    tried: bool,
}

/// What a read of the note says about such a move.
#[derive(Debug, PartialEq)]
enum Found {
    /// No news: asked again later.
    Wait,
    /// The move did not land, or another note is on screen.
    Forget,
    TryNew,
    Arrived,
    BackToOld,
}

impl LostMove {
    /// `answer` is the read of `path`: `Err` holds the refusal's code.
    fn read(&self, path: &str, answer: Result<(), &str>) -> Found {
        let asked = if self.tried { &self.to } else { &self.from };
        match answer {
            _ if path != asked.as_str() => Found::Forget,
            Ok(()) if self.tried => Found::Arrived,
            Ok(()) => Found::Forget,
            Err("not_found") if self.tried => Found::BackToOld,
            Err("not_found") => Found::TryNew,
            Err(_) => Found::Wait,
        }
    }
}

/// The write waiting for its answer: the call, and what it may change.
struct Write {
    tool: &'static str,
    args: Value,
    of: Wrote,
}

enum Wrote {
    /// `sent` is the place it was asked on; the new note opens only if that is still shown.
    Create {
        zone: String,
        sent: u64,
    },
    Update {
        path: String,
    },
    Move {
        from: String,
        /// The zone it goes to.
        to: String,
    },
    Init,
}

/// The note on screen before a save: the counts and tree are asked again only if these differ.
struct Reread {
    path: String,
    before: Option<(Value, Value)>,
}

fn waiting(panel: &Panel) -> bool {
    matches!(panel, Panel::Queued | Panel::Loading)
}

fn zone_of(name: &str) -> Option<usize> {
    let zone = name.split('/').next()?;
    ZONES.iter().position(|z| *z == zone)
}

/// Page sizes of a knowledge list, tried in turn while an answer is too large to read.
const LADDER: [u64; 3] = [50, 8, 1];

/// Which page of a knowledge list is asked for.
#[derive(Default)]
struct Page {
    /// Index into `LADDER`.
    rung: usize,
    /// Offset and store generation of a later page; `None` is the first one.
    from: Option<(u64, u64)>,
}

/// The list a definition was picked from. The window names a row; the selector is read
/// here from the payload the backend sent.
#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pick {
    Results,
    Candidates,
    Callees,
    /// A definition of the `changes` list, counted across its files.
    Changes,
    /// A row of the selected area's `entry_points`.
    Entries,
    /// A row of the selected area's `hubs`.
    Hubs,
}

/// Where a note to open is named. As with `Pick`, the window names a row only: the id and
/// revision are read here from the payload the backend sent.
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NoteRef {
    /// A row of the note search.
    Hits,
    /// A code binding of the open definition, at the bound revision.
    Linked,
    Outbound,
    Inbound,
    /// What superseded the open note (`index` 0).
    Superseded,
    /// The head revision of the open note (`index` 0).
    Current,
}

/// The open note and its relations.
const OF_NOTE: [Target; 3] = [Target::Note, Target::Outbound, Target::Inbound];

/// Everything a new note search replaces.
const OF_NOTES: [Target; 4] = [
    Target::Notes,
    Target::Note,
    Target::Outbound,
    Target::Inbound,
];

/// Everything that hangs on the open definition.
const OF_DEFINITION: [Target; 4] = [
    Target::Detail,
    Target::Callers,
    Target::Callees,
    Target::Impact,
];

/// The selector of an entry point or hub row. Without a position or a name nothing is guessed.
fn area_selector(row: &Value) -> Option<Value> {
    let path = row["path"].as_str()?;
    if let (Some(line), Some(col)) = (row["line"].as_u64(), row["col"].as_u64()) {
        return Some(json!({ "path": path, "line": line, "col": col }));
    }
    Some(json!({ "target": row["name"].as_str()?, "in": path }))
}

/// Where the vault note to open is named. As with `Pick`, the window names a row only.
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VaultRef {
    /// A row of the list.
    Row,
    /// One path of a link of the open note.
    Link,
    Backlink,
    /// A row of a zone's tree.
    Scratch,
    Workspace,
    Wiki,
}

/// What a new tab opens. A list's row is named as in the command that opens it here.
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Place {
    Open {
        from: Pick,
        list: u64,
        index: usize,
    },
    Vault {
        from: VaultRef,
        list: u64,
        index: usize,
        path: usize,
    },
    Note {
        from: NoteRef,
        list: u64,
        index: usize,
    },
    /// An area of the map.
    Area {
        list: u64,
        index: usize,
    },
    /// A tree row of a project.
    Project {
        repo: String,
        screen: Screen,
    },
}

/// Every panel that belongs to the place a tab shows.
const OF_TAB: [Target; 16] = [
    Target::Status,
    Target::Map,
    Target::Search,
    Target::Detail,
    Target::Callers,
    Target::Callees,
    Target::Impact,
    Target::Changes,
    Target::Checks,
    Target::Notes,
    Target::Note,
    Target::Outbound,
    Target::Inbound,
    Target::VaultNote,
    Target::VaultLinks,
    Target::VaultHistory,
];

/// The open vault note and what the core says about it.
const OF_VAULT_NOTE: [Target; 3] = [Target::VaultNote, Target::VaultLinks, Target::VaultHistory];

/// The tree of each zone, in `ZONES` order.
const TREES: [Target; 3] = [Target::TreeScratch, Target::TreeWorkspace, Target::TreeWiki];
/// The core's largest page, and how many notes of a zone a tree shows at most.
const TREE_PAGE: usize = 1000;
const TREE_MAX: usize = 2000;

/// The vault is global: its panels do not belong to the repository on screen.
const OF_VAULT: [Target; 9] = [
    Target::TreeScratch,
    Target::TreeWorkspace,
    Target::TreeWiki,
    Target::VaultStatus,
    Target::VaultList,
    Target::VaultNote,
    Target::VaultLinks,
    Target::VaultHistory,
    Target::VaultWrite,
];

const ZONES: [&str; 3] = ["Scratch", "Workspace", "Wiki"];

/// The map depth a project opens at, the core's deepest rollup offered here.
const MAP_DEPTH: u8 = 4;
/// The depth used instead when the core cut folders from the first map of a project.
const FALLBACK_DEPTH: u8 = 2;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum FolderState {
    Queued,
    Checking,
    Ready,
    Empty,
    Unavailable { cause: String },
    Failed { error: String, message: String },
    Cancelled,
    TimedOut,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum Panel {
    Idle,
    Queued,
    Loading,
    /// `data` is the backend payload unchanged; absent when the index state is an error.
    Done {
        /// Changes with every answer; a click names the list it was made on.
        list: u64,
        /// When the answer arrived, in milliseconds since 1970.
        at: u64,
        index: IndexState,
        data: Option<Value>,
        /// The core's own repair guidance for the index state, copied as it came.
        repair: Option<Repair>,
    },
    Failed {
        error: String,
        message: String,
        /// The command the core named for this error, if it named one.
        command: Option<String>,
    },
    Cancelled,
    TimedOut,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Repo {
    pub name: String,
    pub root: String,
}

/// One tab of the window. The label is what its place was asked about; none is invented.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TabInfo {
    pub screen: Screen,
    pub label: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct View {
    /// Grows with every snapshot; the window drops older ones.
    pub seq: u64,
    pub folder_path: String,
    pub folder_origin: Origin,
    pub folder: FolderState,
    pub core_version: String,
    pub repos: Vec<Repo>,
    pub repo: Option<String>,
    pub status: Panel,
    pub map: Panel,
    /// The map last shown for this project, while the one asked for is not there.
    pub last_map: Option<Panel>,
    /// The folder depth the map is rolled up to, 1 to 4.
    pub depth: u8,
    pub query: Option<Query>,
    pub search: Panel,
    pub detail: Panel,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub history_move: u64,
    pub navigation_generation: u64,
    pub location_generation: u64,
    pub code_tab: CodeTab,
    pub screen: Screen,
    pub history_inspector: bool,
    pub selected_area: Option<String>,
    pub callers: Panel,
    pub callees: Panel,
    pub impact: Panel,
    pub changeset: Option<Changeset>,
    pub changes: Panel,
    pub checks: Panel,
    pub note_query: Option<NoteQuery>,
    pub notes: Panel,
    pub note: Panel,
    pub outbound: Panel,
    pub inbound: Panel,
    /// The code binding the open note was reached through, if any.
    pub note_binding: Option<u64>,
    pub vault_status: Panel,
    pub vault_query: VaultQuery,
    pub vault_list: Panel,
    /// The vault note that was opened.
    pub vault_path: Option<String>,
    pub vault_note: Panel,
    pub vault_links: Panel,
    /// What the core recorded about the open note.
    pub vault_history: Panel,
    pub tabs: Vec<TabInfo>,
    pub active: usize,
    /// Every note of a zone, in `ZONES` order, for the folder tree.
    pub vault_tree: [Panel; 3],
    /// The last write, and the number the window gave it.
    pub vault_write: Panel,
    pub vault_write_id: u64,
}

#[derive(Clone)]
pub struct Config {
    pub launch: Launch,
    /// Inherited `RILTRA_HOME` and the base of the default folder.
    pub env_home: Option<String>,
    pub base: Option<String>,
    pub timeout: Duration,
}

pub enum Cmd {
    /// Use this saved folder (`None`: no saved choice). `Err` is an unreadable preference.
    Folder(Result<Option<PathBuf>, String>),
    Retry,
    Select(String),
    /// A tree row: the root of one screen of a project, in one history entry.
    OpenProject {
        repo: String,
        screen: Screen,
    },
    /// The map of the project on screen, for the tree's code areas.
    ShowMap,
    /// How deep the map's folders go; another depth asks for the map again.
    SetDepth {
        depth: u8,
    },
    Reload,
    Search {
        text: String,
        mode: Mode,
    },
    Open {
        from: Pick,
        list: u64,
        index: usize,
    },
    UiSearch {
        text: String,
        mode: Mode,
        screen: Screen,
        repo: String,
        folder: String,
        generation: u64,
    },
    UiSearchNotes {
        query: NoteQuery,
        screen: Screen,
        repo: String,
        folder: String,
        generation: u64,
    },
    UiChanges {
        scope: Scope,
        base: Option<String>,
        screen: Screen,
        repo: String,
        folder: String,
        generation: u64,
    },
    UiOpen {
        from: Pick,
        list: u64,
        index: usize,
    },
    UiOpenNote {
        from: NoteRef,
        list: u64,
        index: usize,
    },
    Back,
    Forward,
    Navigate(Screen),
    LinkedDefinition {
        note_list: u64,
        detail_list: u64,
    },
    SelectArea {
        list: u64,
        index: usize,
    },
    SetCodeTab {
        tab: CodeTab,
        list: u64,
    },
    EnsureCodeTab {
        tab: CodeTab,
        list: u64,
    },
    /// The definitions a git change touches, then the test candidates for it.
    Changes {
        scope: Scope,
        base: Option<String>,
    },
    /// Ask for callers and callees, or for impact, of the open definition.
    Relations,
    Impact,
    SearchNotes(NoteQuery),
    /// The page after the one shown; `list` names the list it was asked on.
    MoreNotes {
        list: u64,
    },
    /// Open the note a row names; `list` names the list the row is on.
    OpenNote {
        from: NoteRef,
        list: u64,
        index: usize,
    },
    /// Repeat the request of one knowledge panel that has no answer.
    Again(Target),
    Cancel(Target),
    /// `None` is every zone.
    VaultZone(Option<String>),
    /// A row of the project list in the vault status, or `None` for every project.
    VaultProject(Option<(u64, usize)>),
    /// The page before or after the one shown; `list` names the list it was asked on.
    VaultPage {
        list: u64,
        forward: bool,
    },
    VaultSearch(String),
    /// `path` picks among the notes an ambiguous link may mean.
    VaultOpen {
        from: VaultRef,
        list: u64,
        index: usize,
        path: usize,
    },
    /// Open a tab after the active one and go there.
    TabNew(Screen),
    /// The same, at the place a row or a tree row names.
    NewTabAt(Place),
    TabSelect(usize),
    TabClose(usize),
    TabMove {
        from: usize,
        to: usize,
    },
    /// Ask for the vault's counts and projects without leaving the screen.
    VaultShow,
    /// Load the notes of one zone for its folder tree.
    VaultTree(String),
    /// A search in a tab of its own: code by `mode`, vault notes without one.
    TabSearch {
        text: String,
        mode: Option<Mode>,
        new_tab: bool,
    },
    /// Write a note; `id` comes back with the outcome.
    VaultWrite {
        id: u64,
        note: NoteWrite,
    },
    /// Make the first vault in a folder the picker returned.
    VaultInit {
        id: u64,
        path: PathBuf,
    },
    /// Replace the request timeout (tests).
    Timeout(Duration),
    Shutdown,
}

/// How long a write in flight may still take before its sidecar is killed. The core waits
/// 3 s for the vault lock.
const WRITE_GRACE: Duration = Duration::from_secs(5);

/// The request in flight. Dropping it with its sidecar is how a reply is discarded.
struct Flight {
    target: Target,
    reply: oneshot::Receiver<Result<ServerResult, ServiceError>>,
    deadline: Instant,
}

/// A sidecar on its way up. The request that needs it stays in the queue.
struct Starting {
    abort: oneshot::Sender<()>,
    task: JoinHandle<Result<Sidecar, Startup>>,
}

enum Wake {
    Cmd(Option<Cmd>),
    Started(Result<Result<Sidecar, Startup>, JoinError>),
    Reply(Target, Result<(bool, String), String>),
    Timeout(Target),
}

async fn answer(flight: &mut Option<Flight>) -> Wake {
    let Some(f) = flight else {
        return std::future::pending().await;
    };
    tokio::select! {
        // A reply that arrives after the deadline is a timeout too.
        got = &mut f.reply => if Instant::now() >= f.deadline {
            let target = f.target;
            // Answered: `stop` has nothing to wait for.
            *flight = None;
            Wake::Timeout(target)
        } else {
            Wake::Reply(f.target, match got {
                Ok(Ok(result)) => text_of(result),
                Ok(Err(e)) => Err(e.to_string()),
                Err(_) => Err("transport closed".into()),
            })
        },
        _ = tokio::time::sleep_until(f.deadline) => Wake::Timeout(f.target),
    }
}

async fn startup(starting: &mut Option<Starting>) -> Wake {
    match starting {
        Some(s) => Wake::Started((&mut s.task).await),
        None => std::future::pending().await,
    }
}

/// `(isError, text)` of a tool result.
fn text_of(result: ServerResult) -> Result<(bool, String), String> {
    let value = serde_json::to_value(&result).map_err(|e| e.to_string())?;
    let text = value["content"][0]["text"]
        .as_str()
        .ok_or("unexpected result shape")?;
    Ok((value["isError"].as_bool().unwrap_or(false), text.into()))
}

/// Backend or transport text, cut and stripped of control characters before display.
fn clean(message: &str) -> String {
    message
        .chars()
        .filter(|c| !c.is_control())
        .take(300)
        .collect()
}

struct Session<E: Fn(View)> {
    config: Config,
    emit: E,
    view: View,
    saved: Result<Option<PathBuf>, String>,
    /// The `RILTRA_HOME` of the sidecar; `None` leaves the inherited one in place.
    home: Option<PathBuf>,
    starting: Option<Starting>,
    sidecar: Option<Sidecar>,
    flight: Option<Flight>,
    /// One entry per target at most; targets run in the order they were asked for.
    queue: VecDeque<Target>,
    /// What the detail panel was asked about.
    selector: Option<Value>,
    definition_history: Vec<Location>,
    definition_position: Option<usize>,
    /// The definition tab the reader chose last: the next definition opened shows it.
    /// A preference, not data of a project, so `forget` leaves it.
    chosen_tab: CodeTab,
    tabs: Vec<Tab>,
    active: usize,
    /// Rows of each tree so far, while its pages arrive.
    tree_rows: [Vec<Value>; 3],
    notes_page: Page,
    vault_page: Page,
    /// What the note panel was asked about: `id`, and `revision` unless it is the head.
    note_selector: Option<Value>,
    outbound_page: Page,
    inbound_page: Page,
    write: Option<Write>,
    reread: Option<Reread>,
    /// The note and list shown when the write ended: its outcome goes when they do.
    wrote_at: Option<(Option<String>, VaultQuery)>,
    lost: Option<LostMove>,
    /// The depth of each project, by name: settled by its first map, or chosen by hand.
    /// Memory only.
    depths: HashMap<String, u8>,
    /// Each project's last listed map of each depth. Memory only.
    last_maps: HashMap<(String, u8), Panel>,
}

impl<E: Fn(View)> Session<E> {
    fn new(config: Config, emit: E) -> Self {
        let view = View {
            seq: 0,
            folder_path: String::new(),
            folder_origin: Origin::Default,
            folder: FolderState::Queued,
            core_version: CORE_VERSION.into(),
            repos: Vec::new(),
            repo: None,
            status: Panel::Idle,
            map: Panel::Idle,
            last_map: None,
            depth: MAP_DEPTH,
            query: None,
            search: Panel::Idle,
            detail: Panel::Idle,
            can_go_back: false,
            can_go_forward: false,
            history_move: 0,
            navigation_generation: 0,
            location_generation: 0,
            code_tab: CodeTab::Relations,
            screen: Screen::Overview,
            history_inspector: false,
            selected_area: None,
            callers: Panel::Idle,
            callees: Panel::Idle,
            impact: Panel::Idle,
            changeset: None,
            changes: Panel::Idle,
            checks: Panel::Idle,
            note_query: None,
            notes: Panel::Idle,
            note: Panel::Idle,
            outbound: Panel::Idle,
            inbound: Panel::Idle,
            note_binding: None,
            vault_status: Panel::Idle,
            vault_query: VaultQuery::default(),
            vault_list: Panel::Idle,
            vault_path: None,
            vault_note: Panel::Idle,
            vault_links: Panel::Idle,
            vault_history: Panel::Idle,
            tabs: Vec::new(),
            active: 0,
            vault_tree: [Panel::Idle, Panel::Idle, Panel::Idle],
            vault_write: Panel::Idle,
            vault_write_id: 0,
        };
        Session {
            config,
            emit,
            view,
            saved: Ok(None),
            home: None,
            starting: None,
            sidecar: None,
            flight: None,
            queue: VecDeque::new(),
            selector: None,
            definition_history: Vec::new(),
            definition_position: None,
            chosen_tab: CodeTab::Relations,
            tabs: vec![Tab::new(Screen::Overview)],
            active: 0,
            tree_rows: Default::default(),
            notes_page: Page::default(),
            vault_page: Page::default(),
            note_selector: None,
            outbound_page: Page::default(),
            inbound_page: Page::default(),
            write: None,
            reread: None,
            wrote_at: None,
            lost: None,
            depths: HashMap::new(),
            last_maps: HashMap::new(),
        }
    }

    fn publish(&mut self) {
        self.after_write();
        // Only while a map is asked for and not there: `Idle` is not asked, `Done` is the new one.
        self.view.last_map = match (&self.view.map, &self.view.repo) {
            (Panel::Idle | Panel::Done { .. }, _) | (_, None) => None,
            (_, Some(repo)) => self
                .last_maps
                .get(&(repo.clone(), self.view.depth))
                .cloned(),
        };
        self.view.seq += 1;
        let shown = self.info();
        self.view.tabs = self.tabs.iter().map(|t| t.info.clone()).collect();
        self.view.tabs[self.active] = shown;
        self.view.active = self.active;
        (self.emit)(self.view.clone());
    }

    /// What a write leaves to do, checked before every snapshot so no way of ending it
    /// (answer, time-out, lost core) is missed.
    fn after_write(&mut self) {
        if !waiting(&self.view.vault_write) {
            if let Some(write) = self.write.take() {
                // A move does not wait for its answer on the page: one left behind is not shown.
                let left = matches!(&write.of, Wrote::Move { from, .. }
                    if self.view.vault_path.as_ref() != Some(from));
                self.follow(write.of);
                if left {
                    self.view.vault_write = Panel::Idle;
                } else {
                    self.wrote_at = Some(self.vault_place());
                }
            }
        }
        if let Some(reread) = self.reread.take() {
            let same = self.view.vault_path.as_ref() == Some(&reread.path);
            if same && waiting(&self.view.vault_note) {
                self.reread = Some(reread);
            } else if !same || reread.before.is_none() || reread.before != self.titled() {
                self.recount(zone_of(&reread.path));
            }
        }
        if self
            .wrote_at
            .as_ref()
            .is_some_and(|at| *at != self.vault_place())
        {
            self.wrote_at = None;
            self.view.vault_write = Panel::Idle;
        }
    }

    fn vault_place(&self) -> (Option<String>, VaultQuery) {
        (self.view.vault_path.clone(), self.view.vault_query.clone())
    }

    /// `title` and `projects` of the note on screen, as the core read them.
    fn titled(&self) -> Option<(Value, Value)> {
        match &self.view.vault_note {
            Panel::Done {
                data: Some(data), ..
            } => Some((data["title"].clone(), data["projects"].clone())),
            _ => None,
        }
    }

    fn follow(&mut self, of: Wrote) {
        let zone = match &of {
            Wrote::Create { zone, .. } => zone_of(zone),
            Wrote::Update { path } => zone_of(path),
            Wrote::Move { to, .. } => zone_of(to),
            Wrote::Init => None,
        };
        let Panel::Done { data, .. } = &self.view.vault_write else {
            // Refused or unanswered: anything it could have changed is asked again.
            if let Wrote::Move { from, to } = &of {
                let unanswered = match &self.view.vault_write {
                    Panel::TimedOut => true,
                    Panel::Failed { error, .. } => {
                        ["sidecar_lost", "sidecar_start", "invalid_response"]
                            .contains(&error.as_str())
                    }
                    _ => false,
                };
                // A move keeps the path below the zone.
                if let Some((_, below)) = from.split_once('/').filter(|_| unanswered) {
                    self.lost = Some(LostMove {
                        from: from.clone(),
                        to: format!("{to}/{below}"),
                        tried: false,
                    });
                }
            }
            self.enqueue(Target::VaultStatus);
            self.enqueue(Target::VaultList);
            if self.view.vault_path.is_some() {
                self.ask_note();
            }
            for i in 0..TREES.len() {
                if Some(i) == zone || self.view.vault_tree[i] != Panel::Idle {
                    self.ask_tree(i);
                }
            }
            return;
        };
        let made = data.as_ref().and_then(|d| d["path"].as_str());
        let made = made.map(String::from);
        match of {
            Wrote::Create { sent, .. } => {
                if let Some(path) = made.filter(|_| sent == self.view.location_generation) {
                    self.show_note(path);
                }
                self.stale_list();
                self.recount(zone);
            }
            Wrote::Update { path } => {
                self.stale_list();
                if self.view.vault_path.as_ref() == Some(&path) {
                    let before = self.titled();
                    self.reread = Some(Reread { path, before });
                    self.ask_note();
                } else {
                    self.recount(zone);
                }
            }
            Wrote::Move { from, .. } => {
                self.stale_list();
                if let Some(path) = made {
                    self.follow_move(&from, &path);
                    if self.view.vault_path.as_ref() == Some(&path) {
                        self.ask_note();
                    }
                }
                self.recount(zone_of(&from));
                if let Some(zone) = zone {
                    self.ask_tree(zone);
                }
            }
            Wrote::Init => {
                self.queue.retain(|t| !TREES.contains(t));
                self.view.vault_tree = [Panel::Idle, Panel::Idle, Panel::Idle];
                self.enqueue(Target::VaultStatus);
                self.enqueue(Target::VaultList);
            }
        }
    }

    /// Put the new path wherever the old one is kept. The file keeps its name, so the
    /// label of a tab stays right.
    fn follow_move(&mut self, from: &str, to: &str) {
        let kept = self.tabs.iter_mut().flat_map(|t| &mut t.history);
        let places = self.definition_history.iter_mut().chain(kept);
        let paths = places.map(|l| &mut l.vault_path);
        for path in paths.chain([&mut self.view.vault_path]) {
            if path.as_deref() == Some(from) {
                *path = Some(to.to_string());
            }
        }
    }

    /// What the read of a note says about a move that was never answered. `true`: the
    /// answer is not to be shown, another read takes its place.
    fn settle_lost(&mut self, answer: Result<(), &str>) -> bool {
        let (Some(lost), Some(path)) = (&self.lost, &self.view.vault_path) else {
            return false;
        };
        let (found, from, to) = (lost.read(path, answer), lost.from.clone(), lost.to.clone());
        match found {
            Found::Wait => false,
            Found::Forget => {
                self.lost = None;
                false
            }
            Found::TryNew | Found::BackToOld => {
                let back = found == Found::BackToOld;
                self.view.vault_path = Some(if back { from } else { to });
                if back {
                    self.lost = None;
                } else if let Some(lost) = &mut self.lost {
                    lost.tried = true;
                }
                // The write's outcome stays on screen.
                self.wrote_at = Some(self.vault_place());
                self.ask_note();
                true
            }
            Found::Arrived => {
                self.lost = None;
                self.follow_move(&from, &to);
                self.view.vault_write = Panel::Idle;
                self.wrote_at = None;
                self.stale_list();
                self.recount(zone_of(&from));
                if let Some(zone) = zone_of(&to) {
                    self.ask_tree(zone);
                }
                false
            }
        }
    }

    /// The list is out of date: asked again if it is what is shown, else when it next is.
    fn stale_list(&mut self) {
        if self.view.screen == Screen::Vault && self.view.vault_path.is_none() {
            self.enqueue(Target::VaultList);
        } else {
            self.queue.retain(|t| *t != Target::VaultList);
            self.view.vault_list = Panel::Idle;
        }
    }

    fn ask_note(&mut self) {
        self.queue
            .retain(|t| ![Target::VaultLinks, Target::VaultHistory].contains(t));
        self.view.vault_links = Panel::Idle;
        self.view.vault_history = Panel::Idle;
        self.enqueue(Target::VaultNote);
    }

    fn ask_tree(&mut self, zone: usize) {
        self.tree_rows[zone].clear();
        self.enqueue(TREES[zone]);
    }

    fn recount(&mut self, zone: Option<usize>) {
        self.enqueue(Target::VaultStatus);
        if let Some(zone) = zone {
            self.ask_tree(zone);
        }
    }

    /// Open a vault note in one history entry.
    fn show_note(&mut self, path: String) {
        // A first note still has a page to go back to: the vault with none.
        if self.definition_history.is_empty() {
            self.view.vault_path = None;
            self.remember(Screen::Vault, false);
        }
        self.view.vault_path = Some(path);
        self.remember(Screen::Vault, true);
        self.ask_note();
    }

    /// Queue a write ahead of the reads. One at a time: another is ignored until it ends.
    fn send_write(&mut self, id: u64, tool: &'static str, args: Value, of: Wrote) {
        self.view.vault_write_id = id;
        self.view.vault_write = Panel::Queued;
        self.wrote_at = None;
        self.lost = None;
        self.write = Some(Write { tool, args, of });
        self.queue.push_front(Target::VaultWrite);
    }

    /// A write that is never sent still answers its `id`.
    fn refuse_write(&mut self, id: u64, error: &str, message: &str) {
        self.view.vault_write_id = id;
        self.fail(Target::VaultWrite, error, message);
        self.wrote_at = Some(self.vault_place());
    }

    /// The vault needs a readable data folder, every other place a repository.
    fn reachable(&self, screen: Screen) -> bool {
        match screen {
            Screen::Vault => matches!(self.view.folder, FolderState::Ready | FolderState::Empty),
            _ => self.view.repo.is_some(),
        }
    }

    /// Show a place of this tab and ask for what it does not have yet.
    async fn go(&mut self, screen: Screen) {
        match screen {
            Screen::Overview => {
                if self.view.map == Panel::Idle {
                    self.enqueue(Target::Map);
                }
            }
            Screen::Changes => {
                if self.view.changeset.is_none() {
                    self.view.changeset = Some(Changeset {
                        scope: Scope::All,
                        base: None,
                    });
                }
                if self.view.changes == Panel::Idle {
                    self.enqueue(Target::Changes);
                }
                if self.view.checks == Panel::Idle {
                    self.enqueue(Target::Checks);
                }
            }
            Screen::Code => {
                if matches!(self.view.impact, Panel::Queued | Panel::Loading) {
                    self.drop_panels(&[Target::Impact]).await;
                }
                self.view.code_tab = CodeTab::Relations;
                if self.view.query.is_some() && self.view.search == Panel::Idle {
                    self.enqueue(Target::Search);
                }
                if self.selector.is_some() && self.view.detail == Panel::Idle {
                    self.enqueue(Target::Detail);
                }
            }
            Screen::Vault => self.ask_vault(),
            Screen::Knowledge => {
                if self.view.note_query.is_some() && self.view.notes == Panel::Idle {
                    self.enqueue(Target::Notes);
                }
                if self.view.note_binding.is_some()
                    && self.selector.is_some()
                    && self.view.detail == Panel::Idle
                {
                    self.enqueue(Target::Detail);
                }
                if self.note_selector.is_some() && self.view.note == Panel::Idle {
                    self.enqueue(Target::Note);
                }
            }
        }
        self.remember(screen, false);
        self.publish();
    }

    fn registered(&self, repo: &str) -> bool {
        self.view.repos.iter().any(|r| r.name == repo)
    }

    /// Leave the project on screen for another and ask what every screen of it shows.
    async fn switch_repo(&mut self, name: String) {
        self.leave_repo().await;
        self.enter_repo(name);
        self.enqueue(Target::Status);
        self.enqueue(Target::Map);
    }

    fn enter_repo(&mut self, name: String) {
        self.view.depth = self.depths.get(&name).copied().unwrap_or(MAP_DEPTH);
        self.view.repo = Some(name);
    }

    /// Whether the tree has a row for this screen of this project.
    fn has_row(&self, repo: &str, screen: Screen) -> bool {
        let row = matches!(
            screen,
            Screen::Overview | Screen::Changes | Screen::Knowledge
        );
        row && self.registered(repo)
    }

    /// A tree row opens the root of its screen; `go` alone would keep what was open there.
    async fn open_project(&mut self, repo: String, screen: Screen) {
        if !self.has_row(&repo, screen) {
            return;
        }
        let other = self.view.repo.as_deref() != Some(&repo);
        let deeper = match screen {
            Screen::Overview => self.view.selected_area.is_some(),
            Screen::Knowledge => self.note_selector.is_some() || self.view.note_binding.is_some(),
            Screen::Changes => self
                .view
                .changeset
                .as_ref()
                .is_some_and(|c| c.scope != Scope::All),
            _ => false,
        };
        if !other && !deeper && self.view.screen == screen {
            return;
        }
        if other {
            self.switch_repo(repo).await;
        }
        match screen {
            Screen::Overview => self.view.selected_area = None,
            Screen::Knowledge => {
                self.drop_panels(&OF_NOTE).await;
                self.note_selector = None;
                self.view.note_binding = None;
            }
            // Without a changeset `go` asks for the root one.
            Screen::Changes if deeper => {
                self.drop_panels(&[Target::Changes, Target::Checks]).await;
                self.view.changeset = None;
            }
            _ => {}
        }
        self.go(screen).await;
    }

    /// The map the window draws: the last one while the new one is not there.
    fn map_on_screen(&self) -> &Panel {
        self.view.last_map.as_ref().unwrap_or(&self.view.map)
    }

    fn area_named(&self, list: u64, index: usize) -> Option<String> {
        let data = Self::shown_data(self.map_on_screen(), list)?;
        data["areas"].get(index)?["area"].as_str().map(String::from)
    }

    /// The history entry a new tab starts with, read from the panels on screen.
    fn place(&self, place: Place) -> Option<Location> {
        let location = match place {
            Place::Open { from, list, index } => Location {
                selector: Some(self.picked(from, list, index)?),
                tab: self.chosen_tab,
                inspector: true,
                ..Location::empty(Screen::Code)
            },
            Place::Vault {
                from,
                list,
                index,
                path,
            } => Location {
                vault_path: Some(self.vault_named(from, list, index, path)?),
                inspector: true,
                ..Location::empty(Screen::Vault)
            },
            Place::Note { from, list, index } => {
                let (note, binding) = self.noted(from, list, index)?;
                Location {
                    note_selector: Some(note),
                    binding,
                    // The code binding of a linked note is read from its definition.
                    selector: binding.and(self.selector.clone()),
                    inspector: true,
                    ..Location::empty(Screen::Knowledge)
                }
            }
            Place::Area { list, index } => Location {
                area: Some(self.area_named(list, index)?),
                inspector: true,
                ..Location::empty(Screen::Overview)
            },
            Place::Project { repo, screen } => {
                if !self.has_row(&repo, screen) {
                    return None;
                }
                Location {
                    changeset: (screen == Screen::Changes).then_some(Changeset {
                        scope: Scope::All,
                        base: None,
                    }),
                    ..Location::empty(screen)
                }
            }
        };
        Some(location)
    }

    async fn new_tab_at(&mut self, place: Place) {
        let project = match &place {
            Place::Project { repo, .. } => Some(repo.clone()),
            _ => None,
        };
        // Read first: another project drops the panels.
        let Some(location) = self.place(place) else {
            return;
        };
        if let Some(repo) = project.filter(|r| self.view.repo.as_ref() != Some(r)) {
            self.leave_repo().await;
            self.enter_repo(repo);
        }
        self.stash();
        self.active += 1;
        let mut tab = Tab::new(location.screen);
        tab.history.push(location);
        tab.position = Some(0);
        self.tabs.insert(self.active, tab);
        self.show_tab(self.active).await;
    }

    /// What the tab strip says about the tab on screen.
    fn info(&self) -> TabInfo {
        let text = |v: &Value| v.as_str().map(String::from);
        let label = match self.view.screen {
            Screen::Overview => self.view.selected_area.clone(),
            Screen::Changes => None,
            Screen::Code => self
                .selector
                .as_ref()
                .and_then(|s| text(&s["target"]).or_else(|| text(&s["path"])))
                .or_else(|| self.view.query.as_ref().map(|q| q.text.clone())),
            Screen::Knowledge => self.view.note_query.as_ref().map(|q| q.text.clone()),
            Screen::Vault => match &self.view.vault_path {
                Some(path) => {
                    let name = path.rsplit('/').next().unwrap_or(path);
                    Some(name.strip_suffix(".md").unwrap_or(name).to_string())
                }
                None => {
                    let query = &self.view.vault_query;
                    let asked = query.text.as_ref().or(query.project.as_ref());
                    asked.or(query.zone.as_ref()).cloned()
                }
            },
        };
        TabInfo {
            screen: self.view.screen,
            label,
        }
    }

    /// Put the tab on screen away: its history is what brings it back.
    fn stash(&mut self) {
        let info = self.info();
        self.tabs[self.active] = Tab {
            history: std::mem::take(&mut self.definition_history),
            position: self.definition_position.take(),
            info,
        };
    }

    /// Everything a tab holds is dropped, so no panel of one tab is shown in another.
    /// The vault status is the window's own and stays, as does an unfiltered list.
    async fn fresh(&mut self, screen: Screen) {
        self.reset(screen).await;
        if self.reachable(screen) {
            self.go(screen).await;
        } else {
            self.publish();
        }
    }

    /// An empty tab of one kind; nothing is published until something is put in it.
    async fn reset(&mut self, screen: Screen) {
        self.drop_panels(&OF_TAB).await;
        self.forget();
        self.view.vault_path = None;
        self.set_vault_query(VaultQuery::default()).await;
        self.view.history_move += 1;
        self.view.screen = screen;
        if self.view.repo.is_some() {
            self.enqueue(Target::Status);
        }
    }

    async fn show_tab(&mut self, index: usize) {
        self.active = index;
        let history = std::mem::take(&mut self.tabs[index].history);
        match self.tabs[index].position {
            Some(position) if position < history.len() => {
                self.definition_history = history;
                self.restore(position).await;
            }
            _ => self.fresh(self.tabs[index].info.screen).await,
        }
    }

    /// Another repository: a tab keeps its kind, and only the vault places stay, which
    /// belong to no repository.
    fn leave_tabs(&mut self) {
        for tab in &mut self.tabs {
            tab.history.retain(|l| l.screen == Screen::Vault);
            tab.position = tab.history.len().checked_sub(1);
            if tab.info.screen != Screen::Vault {
                tab.info.label = None;
            }
        }
    }

    fn remember(&mut self, screen: Screen, inspector: bool) {
        let location = Location {
            screen,
            query: self.view.query.clone(),
            selector: self.selector.clone(),
            tab: self.view.code_tab,
            changeset: self.view.changeset.clone(),
            note_query: self.view.note_query.clone(),
            note_selector: self.note_selector.clone(),
            binding: self.view.note_binding,
            inspector,
            area: self.view.selected_area.clone(),
            vault_path: self.view.vault_path.clone(),
            vault_query: self.view.vault_query.clone(),
        };
        let keep = self.definition_position.map_or(0, |n| n + 1);
        self.definition_history.truncate(keep);
        self.definition_history.push(location);
        if self.definition_history.len() > 100 {
            self.definition_history.remove(0);
        }
        self.definition_position = Some(self.definition_history.len() - 1);
        if self.view.screen != screen {
            self.view.navigation_generation += 1;
        }
        self.view.location_generation += 1;
        self.view.screen = screen;
        self.view.history_inspector = inspector;
        self.view.can_go_back = self.definition_history.len() > 1;
        self.view.can_go_forward = false;
    }

    async fn restore(&mut self, position: usize) {
        let location = self.definition_history[position].clone();
        self.drop_panels(&[
            Target::Status,
            Target::Map,
            Target::Search,
            Target::Detail,
            Target::Callers,
            Target::Callees,
            Target::Impact,
            Target::Changes,
            Target::Checks,
            Target::Notes,
            Target::Note,
            Target::Outbound,
            Target::Inbound,
        ])
        .await;
        // Another place may hold another note, or none: never keep the one on screen.
        if self.view.vault_path != location.vault_path || location.screen == Screen::Vault {
            self.drop_panels(&OF_VAULT_NOTE).await;
            self.view.vault_path = location.vault_path;
        }
        self.set_vault_query(location.vault_query).await;
        self.definition_position = Some(position);
        self.view.history_move += 1;
        self.view.navigation_generation += 1;
        self.view.location_generation += 1;
        self.view.screen = location.screen;
        self.view.history_inspector = location.inspector;
        self.view.selected_area = location.area;
        self.view.query = location.query;
        self.selector = location.selector;
        self.view.code_tab = location.tab;
        self.view.changeset = location.changeset;
        self.view.note_query = location.note_query;
        self.note_selector = location.note_selector;
        self.view.note_binding = location.binding;
        self.notes_page = Page::default();
        self.outbound_page = Page::default();
        self.inbound_page = Page::default();
        if self.view.repo.is_some() {
            self.enqueue(Target::Status);
        }
        match location.screen {
            Screen::Overview => self.enqueue(Target::Map),
            Screen::Changes => {
                if self.view.changeset.is_some() {
                    self.enqueue(Target::Changes);
                    self.enqueue(Target::Checks);
                }
            }
            Screen::Code => {
                if self.view.query.is_some() {
                    self.enqueue(Target::Search);
                }
                if self.selector.is_some() {
                    self.enqueue(Target::Detail);
                }
            }
            Screen::Vault => self.ask_vault(),
            Screen::Knowledge => {
                if self.view.note_query.is_some() {
                    self.enqueue(Target::Notes);
                }
                if self.view.note_binding.is_some() && self.selector.is_some() {
                    self.enqueue(Target::Detail);
                }
                if self.note_selector.is_some() {
                    self.enqueue(Target::Note);
                }
            }
        }
        self.view.can_go_back = position > 0;
        self.view.can_go_forward = position + 1 < self.definition_history.len();
        self.publish();
    }

    fn panel(&mut self, target: Target) -> Option<&mut Panel> {
        match target {
            Target::Folder => None,
            Target::Status => Some(&mut self.view.status),
            Target::Map => Some(&mut self.view.map),
            Target::Search => Some(&mut self.view.search),
            Target::Detail => Some(&mut self.view.detail),
            Target::Callers => Some(&mut self.view.callers),
            Target::Callees => Some(&mut self.view.callees),
            Target::Impact => Some(&mut self.view.impact),
            Target::Changes => Some(&mut self.view.changes),
            Target::Checks => Some(&mut self.view.checks),
            Target::Notes => Some(&mut self.view.notes),
            Target::Note => Some(&mut self.view.note),
            Target::Outbound => Some(&mut self.view.outbound),
            Target::Inbound => Some(&mut self.view.inbound),
            Target::VaultStatus => Some(&mut self.view.vault_status),
            Target::VaultList => Some(&mut self.view.vault_list),
            Target::VaultNote => Some(&mut self.view.vault_note),
            Target::VaultLinks => Some(&mut self.view.vault_links),
            Target::TreeScratch => Some(&mut self.view.vault_tree[0]),
            Target::TreeWorkspace => Some(&mut self.view.vault_tree[1]),
            Target::TreeWiki => Some(&mut self.view.vault_tree[2]),
            Target::VaultHistory => Some(&mut self.view.vault_history),
            Target::VaultWrite => Some(&mut self.view.vault_write),
        }
    }

    /// The paging of a target that has pages.
    fn page(&mut self, target: Target) -> Option<&mut Page> {
        match target {
            Target::Notes => Some(&mut self.notes_page),
            Target::VaultList => Some(&mut self.vault_page),
            Target::Outbound => Some(&mut self.outbound_page),
            Target::Inbound => Some(&mut self.inbound_page),
            _ => None,
        }
    }

    /// The page after the one on screen, if that list is still shown and has one.
    fn more_notes(&mut self, list: u64) {
        let Panel::Done {
            list: shown,
            data: Some(data),
            ..
        } = &self.view.notes
        else {
            return;
        };
        let (Some(offset), Some(generation)) = (
            data["pagination"]["next_offset"].as_u64(),
            data["generation"].as_u64(),
        ) else {
            return;
        };
        if *shown != list {
            return;
        }
        self.notes_page.from = Some((offset, generation));
        self.enqueue(Target::Notes);
        self.publish();
    }

    /// What a row of a note list or of the open note names, if that list is still shown:
    /// the selector, and the code binding it was reached through.
    fn noted(&self, from: NoteRef, list: u64, index: usize) -> Option<(Value, Option<u64>)> {
        let panel = match from {
            NoteRef::Hits => &self.view.notes,
            NoteRef::Linked => &self.view.detail,
            NoteRef::Outbound => &self.view.outbound,
            NoteRef::Inbound => &self.view.inbound,
            NoteRef::Superseded | NoteRef::Current => &self.view.note,
        };
        let Panel::Done {
            list: shown,
            data: Some(data),
            ..
        } = panel
        else {
            return None;
        };
        if *shown != list {
            return None;
        }
        let result = &data["result"];
        let one = (index == 0).then_some(result);
        let (row, id, revision) = match from {
            NoteRef::Hits => (result["hits"].get(index)?, "id", "revision"),
            NoteRef::Linked => {
                let linked = &data["anchors"][0]["context"]["data"]["knowledge"]["bindings"];
                let row = linked["bindings"].get(index)?;
                (row, "record_id", "record_revision")
            }
            NoteRef::Outbound => (result["relations"].get(index)?, "dst_id", "dst_revision"),
            NoteRef::Inbound => (result["relations"].get(index)?, "src_id", "src_revision"),
            NoteRef::Superseded => (one?.get("superseded_by")?, "id", "revision"),
            NoteRef::Current => (one?, "id", "revision"),
        };
        let mut selector = json!({ "id": row[id].as_str()? });
        if from != NoteRef::Current {
            selector["revision"] = json!(row[revision].as_u64()?);
        }
        let binding = match from {
            NoteRef::Linked => row["binding_id"].as_u64(),
            _ => None,
        };
        Some((selector, binding))
    }

    /// `id` and `revision` of the note on screen: what its relations are asked about.
    fn shown_note(&self) -> Option<Value> {
        let Panel::Done {
            data: Some(data), ..
        } = &self.view.note
        else {
            return None;
        };
        let note = &data["result"];
        Some(json!({ "id": note["id"], "revision": note["revision"] }))
    }

    /// What the vault screen has not asked for yet.
    fn ask_vault(&mut self) {
        // The links are asked for once the note is there.
        let note = self.view.vault_path.is_some().then_some(Target::VaultNote);
        for target in [Target::VaultStatus, Target::VaultList]
            .into_iter()
            .chain(note)
        {
            if self.panel(target).is_some_and(|p| *p == Panel::Idle) {
                self.enqueue(target);
            }
        }
    }

    /// The list of another query is dropped, never shown under the new one.
    async fn set_vault_query(&mut self, query: VaultQuery) {
        if self.view.vault_query != query {
            self.drop_panels(&[Target::VaultList]).await;
            self.view.vault_query = query;
            self.vault_page = Page::default();
        }
    }

    /// A filter or a search: its list takes the screen, in one history entry.
    async fn show_list(&mut self, query: VaultQuery) {
        if !self.reachable(Screen::Vault) {
            return;
        }
        // The list already shown is asked again, but is not a new place to go back over.
        let same = self.view.screen == Screen::Vault
            && self.view.vault_path.is_none()
            && self.view.vault_query == query;
        self.drop_panels(&[Target::VaultList]).await;
        self.drop_panels(&OF_VAULT_NOTE).await;
        self.view.vault_path = None;
        self.view.vault_query = query;
        self.vault_page = Page::default();
        if !same {
            self.remember(Screen::Vault, false);
        }
        self.ask_vault();
        self.publish();
    }

    /// The note a row or a link names, if that list is still shown.
    fn vault_named(&self, from: VaultRef, list: u64, index: usize, path: usize) -> Option<String> {
        let named = match from {
            VaultRef::Row => {
                &Self::shown_data(&self.view.vault_list, list)?["notes"].get(index)?["path"]
            }
            VaultRef::Link => Self::shown_data(&self.view.vault_links, list)?["links"]
                .get(index)?["paths"]
                .get(path)?,
            VaultRef::Backlink => {
                Self::shown_data(&self.view.vault_links, list)?["backlinks"].get(index)?
            }
            VaultRef::Scratch | VaultRef::Workspace | VaultRef::Wiki => {
                let zone = match from {
                    VaultRef::Scratch => 0,
                    VaultRef::Workspace => 1,
                    _ => 2,
                };
                &Self::shown_data(&self.view.vault_tree[zone], list)?["notes"].get(index)?["path"]
            }
        };
        named.as_str().map(String::from)
    }

    /// The data of a finished panel, if `list` still names what it shows.
    fn shown_data(panel: &Panel, list: u64) -> Option<&Value> {
        match panel {
            Panel::Done {
                list: shown,
                data: Some(data),
                ..
            } if *shown == list => Some(data),
            _ => None,
        }
    }

    fn again(&mut self, target: Target) {
        // A write is never sent a second time.
        if target == Target::VaultWrite {
            return;
        }
        if !OF_NOTES.contains(&target) && !OF_VAULT.contains(&target) {
            return;
        }
        match self.panel(target) {
            // The store moved on: its later pages are of another list.
            Some(Panel::Failed { error, .. }) if error == "conflict" => {
                if let Some(page) = self.page(target) {
                    page.from = None;
                }
            }
            Some(Panel::Failed { .. } | Panel::Cancelled | Panel::TimedOut) => {}
            _ => return,
        }
        self.enqueue(target);
        self.publish();
    }

    /// The selection behind these panels changed: their requests are not waited for.
    async fn drop_panels(&mut self, targets: &[Target]) {
        // A write is never stopped: what it did would stay unknown.
        let dropped = |t: &Target| *t != Target::VaultWrite && targets.contains(t);
        self.queue.retain(|t| !dropped(t));
        if self.flight.as_ref().is_some_and(|f| dropped(&f.target)) {
            self.stop().await;
        }
        for target in targets.iter().filter(|t| dropped(t)) {
            self.set(*target, Panel::Idle);
        }
    }

    /// The selector behind a row of a list that is still shown.
    fn picked(&self, from: Pick, list: u64, index: usize) -> Option<Value> {
        let panel = match from {
            Pick::Results => &self.view.search,
            Pick::Candidates => &self.view.detail,
            Pick::Callees => &self.view.callees,
            Pick::Changes => &self.view.changes,
            Pick::Entries | Pick::Hubs => self.map_on_screen(),
        };
        let Panel::Done {
            list: shown,
            data: Some(data),
            ..
        } = panel
        else {
            return None;
        };
        if *shown != list {
            return None;
        }
        let selector = match from {
            Pick::Results => {
                let row = data["results"].get(index)?;
                match self.view.query.as_ref()?.mode {
                    Mode::Name => json!({ "path": row["path"],
                        "line": row["span"]["start_line"], "col": row["span"]["start_col"] }),
                    // No column in this list: ambiguity is for the backend to report.
                    Mode::Words => json!({ "target": row["name"],
                        "in": row["path"], "kind": row["kind"] }),
                }
            }
            Pick::Candidates => {
                let row = data["anchors"][0]["candidates"].get(index)?;
                json!({ "path": row["path"], "line": row["line"], "col": row["col"] })
            }
            // Only a name as written: the backend resolves it or lists candidates.
            Pick::Callees => json!({ "target": data["edges"].get(index)?["callee_name"] }),
            // No column here either.
            Pick::Changes => {
                let (file, row) = data["files"]
                    .as_array()?
                    .iter()
                    .flat_map(|f| {
                        let rows = f["definitions"].as_array().into_iter().flatten();
                        rows.map(move |d| (f, d))
                    })
                    .nth(index)?;
                json!({ "target": row["name"], "in": file["path"], "kind": row["kind"] })
            }
            Pick::Entries | Pick::Hubs => {
                let chosen = self.view.selected_area.as_deref()?;
                let areas = data["areas"].as_array()?;
                let area = areas.iter().find(|a| a["area"] == chosen)?;
                let rows = match from {
                    Pick::Entries => "entry_points",
                    _ => "hubs",
                };
                area_selector(area[rows].get(index)?)?
            }
        };
        Some(selector)
    }

    /// `path`, `line` and `col` of the definition on screen, if the backend resolved one.
    fn anchor(&self) -> Option<Value> {
        let Panel::Done {
            data: Some(data), ..
        } = &self.view.detail
        else {
            return None;
        };
        let at = &data["anchors"][0]["resolved"];
        at.is_object()
            .then(|| json!({ "path": at["path"], "line": at["line"], "col": at["col"] }))
    }

    fn relate(&mut self, targets: &[Target]) {
        if self.anchor().is_none() {
            return;
        }
        let mut asked = false;
        for target in targets {
            if self.panel(*target).is_some_and(|p| *p == Panel::Idle) {
                self.enqueue(*target);
                asked = true;
            }
        }
        if asked {
            self.publish();
        }
    }

    fn set(&mut self, target: Target, panel: Panel) {
        if let Some(slot) = self.panel(target) {
            *slot = panel;
        }
    }

    async fn stop(&mut self) {
        // A core killed while it commits a write leaves a journal that its read-only reads
        // cannot roll back, and the whole vault stays unreadable.
        // shortcut: a write slower than the grace, or a crash, still leaves one; drop this
        // once the core's vault reads recover by themselves.
        if let Some(write) = self
            .flight
            .take()
            .filter(|f| f.target == Target::VaultWrite)
        {
            let _ = tokio::time::timeout(WRITE_GRACE, write.reply).await;
        }
        if let Some(starting) = self.starting.take() {
            drop(starting.abort);
            // Waited for, so its process and temp folder are gone on return.
            if let Ok(Ok(sidecar)) = starting.task.await {
                sidecar.kill().await;
            }
        }
        if let Some(sidecar) = self.sidecar.take() {
            sidecar.kill().await;
        }
    }

    fn enqueue(&mut self, target: Target) {
        self.queue.retain(|t| *t != target);
        self.queue.push_back(target);
        if self.flight.as_ref().is_none_or(|f| f.target != target) {
            match target {
                Target::Folder => self.view.folder = FolderState::Queued,
                _ => self.set(target, Panel::Queued),
            }
        }
    }

    /// Forget everything that belongs to the repository on screen.
    async fn leave_repo(&mut self) {
        let stays = |t: &Target| *t == Target::Folder || OF_VAULT.contains(t);
        self.queue.retain(stays);
        if self.flight.as_ref().is_some_and(|f| !stays(&f.target)) {
            self.stop().await;
        }
        // Its history is not in `tabs`: keep its vault places as the other tabs keep theirs.
        let mut history = std::mem::take(&mut self.definition_history);
        let kept = self.definition_position.map_or(0, |p| {
            history[..=p]
                .iter()
                .filter(|l| l.screen == Screen::Vault)
                .count()
        });
        history.retain(|l| l.screen == Screen::Vault);
        self.forget();
        self.leave_tabs();
        self.definition_position = kept.checked_sub(1);
        self.view.can_go_back = kept > 1;
        self.view.can_go_forward = kept > 0 && kept < history.len();
        self.definition_history = history;
    }

    fn forget(&mut self) {
        self.view.navigation_generation += 1;
        self.view.location_generation += 1;
        self.view.status = Panel::Idle;
        self.view.map = Panel::Idle;
        self.view.query = None;
        self.view.search = Panel::Idle;
        self.view.detail = Panel::Idle;
        self.view.callers = Panel::Idle;
        self.view.callees = Panel::Idle;
        self.view.impact = Panel::Idle;
        self.view.changeset = None;
        self.view.changes = Panel::Idle;
        self.view.checks = Panel::Idle;
        self.view.note_query = None;
        self.view.notes = Panel::Idle;
        self.view.note = Panel::Idle;
        self.view.outbound = Panel::Idle;
        self.view.inbound = Panel::Idle;
        self.view.note_binding = None;
        self.selector = None;
        self.definition_history.clear();
        self.definition_position = None;
        self.view.can_go_back = false;
        self.view.can_go_forward = false;
        self.view.code_tab = CodeTab::Relations;
        self.view.history_inspector = false;
        self.view.selected_area = None;
        self.notes_page = Page::default();
        self.note_selector = None;
        self.outbound_page = Page::default();
        self.inbound_page = Page::default();
    }

    async fn open_folder(&mut self) {
        // Old results go first, so no snapshot pairs them with the new folder.
        self.depths.clear();
        self.last_maps.clear();
        self.queue.clear();
        self.stop().await;
        self.view.repos.clear();
        self.view.repo = None;
        self.forget();
        self.view.depth = MAP_DEPTH;
        self.tabs = vec![Tab::new(self.view.screen)];
        self.active = 0;
        self.view.vault_status = Panel::Idle;
        self.view.vault_query = VaultQuery::default();
        self.view.vault_list = Panel::Idle;
        self.vault_page = Page::default();
        self.view.vault_path = None;
        self.view.vault_note = Panel::Idle;
        self.view.vault_links = Panel::Idle;
        self.view.vault_history = Panel::Idle;
        self.view.vault_tree = [Panel::Idle, Panel::Idle, Panel::Idle];
        // Its sidecar is gone: the window is told, not left waiting.
        self.view.vault_write = match self.write.take() {
            Some(_) => Panel::Cancelled,
            None => Panel::Idle,
        };
        self.reread = None;
        self.lost = None;
        self.wrote_at = Some(self.vault_place());

        let saved = self.saved.clone();
        let choice = folder::resolve(
            saved.as_ref().ok().and_then(|s| s.as_deref()),
            self.config.env_home.as_deref(),
            self.config.base.as_deref(),
        );
        self.view.folder_path = choice.path.display().to_string();
        self.view.folder_origin = choice.origin;
        // The default is passed too: the sidecar's own TMP/TEMP would move the core's
        // fallback away from the folder shown.
        self.home = (choice.origin != Origin::Inherited).then(|| choice.path.clone());
        match saved.map(|_| folder::check(&choice)).and_then(|r| r) {
            Ok(()) => {
                self.enqueue(Target::Folder);
                if self.view.screen == Screen::Vault {
                    self.ask_vault();
                }
            }
            Err(cause) => self.view.folder = FolderState::Unavailable { cause },
        }
        self.publish();
    }

    async fn command(&mut self, cmd: Cmd) {
        // UI requests carry the state they were made on. Normalize accepted requests
        // before running the same operation used by the adapter's other callers.
        let cmd = match cmd {
            Cmd::UiSearch {
                text,
                mode,
                screen,
                repo,
                folder,
                generation,
            } => {
                if self.view.navigation_generation != generation
                    || self.view.screen != screen
                    || self.view.repo.as_deref() != Some(&repo)
                    || self.view.folder_path != folder
                {
                    return;
                }
                Cmd::Search { text, mode }
            }
            Cmd::UiSearchNotes {
                query,
                screen,
                repo,
                folder,
                generation,
            } => {
                if screen != Screen::Knowledge
                    || self.view.navigation_generation != generation
                    || self.view.screen != screen
                    || self.view.repo.as_deref() != Some(&repo)
                    || self.view.folder_path != folder
                {
                    return;
                }
                Cmd::SearchNotes(query)
            }
            Cmd::UiChanges {
                scope,
                base,
                screen,
                repo,
                folder,
                generation,
            } => {
                if screen != Screen::Changes
                    || self.view.navigation_generation != generation
                    || self.view.screen != screen
                    || self.view.repo.as_deref() != Some(&repo)
                    || self.view.folder_path != folder
                {
                    return;
                }
                Cmd::Changes { scope, base }
            }
            Cmd::UiOpen { from, list, index } => {
                let source = match from {
                    Pick::Changes => Screen::Changes,
                    Pick::Entries | Pick::Hubs => Screen::Overview,
                    Pick::Results | Pick::Candidates | Pick::Callees => Screen::Code,
                };
                if self.view.screen != source {
                    return;
                }
                Cmd::Open { from, list, index }
            }
            Cmd::UiOpenNote { from, list, index } => {
                let source = if from == NoteRef::Linked {
                    Screen::Code
                } else {
                    Screen::Knowledge
                };
                if self.view.screen != source {
                    return;
                }
                Cmd::OpenNote { from, list, index }
            }
            // Refused before the tab is made, so no empty tab is left behind.
            Cmd::TabSearch {
                text,
                mode,
                new_tab,
            } => {
                let text = text.trim().to_string();
                let screen = if mode.is_some() {
                    Screen::Code
                } else {
                    Screen::Vault
                };
                let valid = !text.is_empty()
                    && text.chars().count() <= 200
                    && !text.chars().any(char::is_control);
                if !valid || !self.reachable(screen) {
                    return;
                }
                if new_tab {
                    self.stash();
                    self.active += 1;
                    self.tabs.insert(self.active, Tab::new(screen));
                    self.reset(screen).await;
                }
                match mode {
                    Some(mode) => Cmd::Search { text, mode },
                    None => Cmd::VaultSearch(text),
                }
            }
            other => other,
        };
        match cmd {
            Cmd::Folder(saved) => {
                self.saved = saved;
                self.open_folder().await;
            }
            Cmd::Retry => self.open_folder().await,
            Cmd::Select(name) => {
                if !self.registered(&name) {
                    return;
                }
                self.switch_repo(name).await;
                if self.view.screen == Screen::Changes {
                    self.view.changeset = Some(Changeset {
                        scope: Scope::All,
                        base: None,
                    });
                    self.enqueue(Target::Changes);
                    self.enqueue(Target::Checks);
                }
                // A vault place kept above is already the one on screen.
                if self.view.screen != Screen::Vault || self.definition_position.is_none() {
                    self.remember(self.view.screen, false);
                }
                self.publish();
            }
            Cmd::OpenProject { repo, screen } => self.open_project(repo, screen).await,
            Cmd::ShowMap => {
                if self.view.repo.is_some() && self.view.map == Panel::Idle {
                    self.enqueue(Target::Map);
                    self.publish();
                }
            }
            Cmd::SetDepth { depth } => {
                let asks = (1..=MAP_DEPTH).contains(&depth) && depth != self.view.depth;
                if let (true, Some(repo)) = (asks, &self.view.repo) {
                    self.depths.insert(repo.clone(), depth);
                    self.view.depth = depth;
                    // A map of the old depth, on screen or on its way, is not shown.
                    self.drop_panels(&[Target::Map]).await;
                    self.enqueue(Target::Map);
                    self.publish();
                }
            }
            Cmd::Reload if self.view.screen == Screen::Vault => {
                self.drop_panels(&OF_VAULT).await;
                self.ask_vault();
                self.publish();
            }
            Cmd::Reload => {
                if self.view.repo.is_some() {
                    self.enqueue(Target::Status);
                    self.enqueue(Target::Map);
                    if self.view.query.is_some() {
                        self.enqueue(Target::Search);
                    }
                    if self.selector.is_some() {
                        // Relations are asked for again once the definition is back.
                        self.drop_panels(&OF_DEFINITION).await;
                        self.enqueue(Target::Detail);
                    }
                    if self.view.changeset.is_some() {
                        self.enqueue(Target::Changes);
                        self.enqueue(Target::Checks);
                    }
                    if self.view.note_query.is_some() {
                        // A running request for a later page is not waited for.
                        self.drop_panels(&[Target::Notes]).await;
                        self.notes_page = Page::default();
                        self.enqueue(Target::Notes);
                    }
                    if self.note_selector.is_some() {
                        // Relations are asked for again once the note is back.
                        self.drop_panels(&OF_NOTE).await;
                        self.enqueue(Target::Note);
                    }
                    self.publish();
                }
            }
            Cmd::SearchNotes(query) => {
                if let Some(query) = query.checked().filter(|_| self.view.repo.is_some()) {
                    self.drop_panels(&OF_NOTES).await;
                    self.view.note_binding = None;
                    self.note_selector = None;
                    self.notes_page = Page::default();
                    self.view.note_query = Some(query);
                    self.remember(Screen::Knowledge, false);
                    self.enqueue(Target::Notes);
                    self.publish();
                }
            }
            Cmd::MoreNotes { list } => self.more_notes(list),
            Cmd::OpenNote { from, list, index } => {
                // Read first: the row may be on a panel that is dropped next.
                if let Some((selector, binding)) = self.noted(from, list, index) {
                    self.drop_panels(&OF_NOTE).await;
                    self.note_selector = Some(selector);
                    self.view.note_binding = binding;
                    self.remember(Screen::Knowledge, true);
                    self.enqueue(Target::Note);
                    self.publish();
                }
            }
            Cmd::Again(target) => self.again(target),
            Cmd::Search { text, mode } => {
                let text = text.trim().to_string();
                let valid = !text.is_empty()
                    && text.chars().count() <= 200
                    && !text.chars().any(char::is_control);
                if valid && self.view.repo.is_some() {
                    self.drop_panels(&OF_DEFINITION).await;
                    self.drop_panels(&[Target::Search]).await;
                    self.selector = None;
                    if self.view.screen != Screen::Code {
                        self.view.code_tab = CodeTab::Relations;
                    }
                    self.view.query = Some(Query { text, mode });
                    self.remember(Screen::Code, false);
                    self.enqueue(Target::Search);
                    self.publish();
                }
            }
            Cmd::Changes { scope, base } => {
                let base = base.map(|b| b.trim().to_string());
                let valid = match (scope, &base) {
                    (Scope::Compare, Some(b)) => {
                        !b.is_empty()
                            && !b.starts_with('-')
                            && b.chars().count() <= 200
                            && !b.chars().any(char::is_control)
                    }
                    (Scope::Compare, None) => false,
                    (_, base) => base.is_none(),
                };
                if valid && self.view.repo.is_some() {
                    self.drop_panels(&[Target::Changes, Target::Checks]).await;
                    self.view.changeset = Some(Changeset { scope, base });
                    self.remember(Screen::Changes, false);
                    // `changes` first: `checks` takes longer.
                    self.enqueue(Target::Changes);
                    self.enqueue(Target::Checks);
                    self.publish();
                }
            }
            Cmd::UiSearch { .. }
            | Cmd::UiSearchNotes { .. }
            | Cmd::UiChanges { .. }
            | Cmd::UiOpen { .. }
            | Cmd::UiOpenNote { .. } => unreachable!("UI commands are normalized"),
            Cmd::Open { from, list, index } => {
                if let Some(selector) = self.picked(from, list, index) {
                    self.drop_panels(&OF_DEFINITION).await;
                    self.view.code_tab = self.chosen_tab;
                    self.selector = Some(selector);
                    self.remember(Screen::Code, true);
                    self.enqueue(Target::Detail);
                    self.publish();
                }
            }
            Cmd::Back | Cmd::Forward => {
                let position = match (cmd, self.definition_position) {
                    (Cmd::Back, Some(n)) if n > 0 => Some(n - 1),
                    (Cmd::Forward, Some(n)) if n + 1 < self.definition_history.len() => Some(n + 1),
                    _ => None,
                };
                if let Some(position) = position {
                    self.restore(position).await;
                }
            }
            // The tree names an area from any screen: one step there, one step back.
            Cmd::SelectArea { list, index } => {
                if let Some(area) = self.area_named(list, index) {
                    if self.view.screen != Screen::Overview
                        || self.view.selected_area.as_ref() != Some(&area)
                    {
                        self.view.selected_area = Some(area);
                        self.remember(Screen::Overview, true);
                        self.publish();
                    }
                }
            }
            Cmd::LinkedDefinition {
                note_list,
                detail_list,
            } => {
                let note_is_current =
                    matches!(&self.view.note, Panel::Done { list, .. } if *list == note_list);
                let binding_is_current = match (&self.view.detail, self.view.note_binding) {
                    (
                        Panel::Done {
                            list,
                            data: Some(data),
                            ..
                        },
                        Some(binding),
                    ) if *list == detail_list => data["anchors"][0]["context"]["data"]["knowledge"]
                        ["bindings"]["bindings"]
                        .as_array()
                        .is_some_and(|rows| {
                            rows.iter()
                                .any(|row| row["binding_id"].as_u64() == Some(binding))
                        }),
                    _ => false,
                };
                if self.view.screen == Screen::Knowledge
                    && note_is_current
                    && binding_is_current
                    && self.selector.is_some()
                {
                    self.view.code_tab = self.chosen_tab;
                    self.remember(Screen::Code, true);
                    self.publish();
                }
            }
            Cmd::Navigate(screen) => {
                // The Notes row opens its root: the list, not the note left open there.
                let note = screen == Screen::Vault && self.view.vault_path.is_some();
                if self.reachable(screen) && (self.view.screen != screen || note) {
                    if note {
                        self.drop_panels(&OF_VAULT_NOTE).await;
                        self.view.vault_path = None;
                    }
                    self.go(screen).await;
                }
            }
            Cmd::TabNew(screen) => {
                if self.reachable(screen) {
                    self.stash();
                    self.active += 1;
                    self.tabs.insert(self.active, Tab::new(screen));
                    self.fresh(screen).await;
                }
            }
            Cmd::NewTabAt(place) => self.new_tab_at(place).await,
            Cmd::TabSelect(index) => {
                if index < self.tabs.len() && index != self.active {
                    self.stash();
                    self.show_tab(index).await;
                }
            }
            Cmd::TabClose(index) => {
                if self.tabs.len() < 2 || index >= self.tabs.len() {
                    return;
                }
                self.tabs.remove(index);
                if index == self.active {
                    self.show_tab(index.min(self.tabs.len() - 1)).await;
                } else {
                    self.active -= usize::from(index < self.active);
                    self.publish();
                }
            }
            Cmd::TabMove { from, to } => {
                if from != to && from < self.tabs.len() && to < self.tabs.len() {
                    let tab = self.tabs.remove(from);
                    self.tabs.insert(to, tab);
                    if self.active == from {
                        self.active = to;
                    } else if from < self.active && to >= self.active {
                        self.active -= 1;
                    } else if from > self.active && to <= self.active {
                        self.active += 1;
                    }
                    self.publish();
                }
            }
            Cmd::SetCodeTab { tab, list } => {
                if self.view.screen != Screen::Code
                    || !matches!(&self.view.detail, Panel::Done { list: shown, .. } if *shown == list)
                    || self.anchor().is_none()
                {
                    return;
                }
                self.view.code_tab = tab;
                self.chosen_tab = tab;
                if let Some(position) = self.definition_position {
                    self.definition_history[position].tab = tab;
                }
                self.publish();
            }
            Cmd::EnsureCodeTab { tab, list } => {
                if self.view.screen == Screen::Code
                    && self.view.code_tab == tab
                    && matches!(&self.view.detail, Panel::Done { list: shown, .. } if *shown == list)
                {
                    match tab {
                        CodeTab::Relations => self.relate(&[Target::Callers, Target::Callees]),
                        CodeTab::Impact => self.relate(&[Target::Impact]),
                        CodeTab::Source => {}
                    }
                }
            }
            Cmd::Relations => self.relate(&[Target::Callers, Target::Callees]),
            Cmd::Impact => self.relate(&[Target::Impact]),
            Cmd::Cancel(target) => {
                if target == Target::VaultWrite {
                    return;
                }
                let running = self.flight.as_ref().is_some_and(|f| f.target == target);
                if !running && !self.queue.contains(&target) {
                    return;
                }
                self.queue.retain(|t| *t != target);
                // A start that nothing waits for any more is given up as well.
                if running || (self.starting.is_some() && self.queue.is_empty()) {
                    self.stop().await;
                }
                match target {
                    Target::Folder => self.view.folder = FolderState::Cancelled,
                    _ => self.set(target, Panel::Cancelled),
                }
                self.publish();
            }
            Cmd::VaultZone(zone) => {
                if zone.as_deref().is_none_or(|z| ZONES.contains(&z)) {
                    let project = self.view.vault_query.project.clone();
                    self.show_list(VaultQuery {
                        zone,
                        project,
                        ..VaultQuery::default()
                    })
                    .await;
                }
            }
            Cmd::VaultProject(pick) => {
                let project = match pick {
                    Some((list, index)) => {
                        let name = Self::shown_data(&self.view.vault_status, list)
                            .and_then(|d| d["projects"].get(index)?["name"].as_str());
                        let Some(name) = name else {
                            return;
                        };
                        Some(name.to_string())
                    }
                    None => None,
                };
                let zone = self.view.vault_query.zone.clone();
                self.show_list(VaultQuery {
                    zone,
                    project,
                    ..VaultQuery::default()
                })
                .await;
            }
            Cmd::VaultPage { list, forward } => {
                let Some(data) = Self::shown_data(&self.view.vault_list, list) else {
                    return;
                };
                let (Some(offset), Some(limit)) = (data["offset"].as_u64(), data["limit"].as_u64())
                else {
                    return;
                };
                let offset = match forward {
                    true if data["truncated"] == true => offset.saturating_add(limit),
                    false if offset > 0 => offset.saturating_sub(limit),
                    _ => return,
                };
                self.drop_panels(&[Target::VaultList]).await;
                self.view.vault_query.offset = offset;
                // The page is part of the place shown, not a place of its own.
                if let Some(position) = self.definition_position {
                    self.definition_history[position].vault_query = self.view.vault_query.clone();
                }
                self.enqueue(Target::VaultList);
                self.publish();
            }
            Cmd::VaultSearch(text) => {
                let text = text.trim().to_string();
                if !text.is_empty()
                    && text.chars().count() <= 200
                    && !text.chars().any(char::is_control)
                {
                    self.show_list(VaultQuery {
                        text: Some(text),
                        ..VaultQuery::default()
                    })
                    .await;
                }
            }
            Cmd::VaultOpen {
                from,
                list,
                index,
                path,
            } => {
                // Read first: the links are dropped next.
                if let Some(named) = self.vault_named(from, list, index, path) {
                    self.drop_panels(&OF_VAULT_NOTE).await;
                    self.show_note(named);
                    self.publish();
                }
            }
            Cmd::VaultShow => {
                if self.reachable(Screen::Vault) && self.view.vault_status == Panel::Idle {
                    self.enqueue(Target::VaultStatus);
                    self.publish();
                }
            }
            Cmd::VaultTree(zone) => {
                let Some(zone) = ZONES.iter().position(|z| *z == zone) else {
                    return;
                };
                let asked = matches!(
                    self.view.vault_tree[zone],
                    Panel::Done { .. } | Panel::Queued | Panel::Loading
                );
                if self.reachable(Screen::Vault) && !asked {
                    self.tree_rows[zone].clear();
                    self.enqueue(TREES[zone]);
                    self.publish();
                }
            }
            Cmd::TabSearch { .. } => unreachable!("made a search above"),
            Cmd::VaultWrite { id, note } if self.write.is_none() => {
                let (tool, args, of) = match note {
                    NoteWrite::Create {
                        zone,
                        name,
                        content,
                    } => (
                        "riltra_ui_note_create",
                        json!({ "zone": zone, "name": name, "content": content }),
                        Wrote::Create {
                            zone,
                            sent: self.view.location_generation,
                        },
                    ),
                    NoteWrite::Update {
                        path,
                        expected_hash,
                        content,
                    } => (
                        "riltra_ui_note_update",
                        json!({ "path": path, "expected_hash": expected_hash,
                            "content": content }),
                        Wrote::Update { path },
                    ),
                    NoteWrite::Move {
                        path,
                        expected_hash,
                        to,
                    } => (
                        "riltra_ui_note_move",
                        json!({ "path": path, "expected_hash": expected_hash, "to": to }),
                        Wrote::Move { from: path, to },
                    ),
                };
                let other = |path: &String| {
                    self.view.screen != Screen::Vault || self.view.vault_path.as_ref() != Some(path)
                };
                let unseen = match &of {
                    Wrote::Update { path } => other(path),
                    // A move takes what is shown, so the hash must be that of the text shown.
                    Wrote::Move { from, .. } => {
                        other(from)
                            || !matches!(&self.view.vault_note, Panel::Done { data: Some(d), .. }
                                if d["hash"] == args["expected_hash"])
                    }
                    Wrote::Create { .. } | Wrote::Init => false,
                };
                if unseen {
                    let message = "that note is not the one on screen";
                    self.refuse_write(id, "not_on_screen", message);
                } else if self.reachable(Screen::Vault) {
                    self.send_write(id, tool, args, of);
                } else {
                    self.refuse_write(id, "not_ready", "the data folder is not ready");
                }
                self.publish();
            }
            Cmd::VaultInit { id, path } if self.write.is_none() => {
                match path.to_str() {
                    Some(path) if self.reachable(Screen::Vault) => {
                        let args = json!({ "path": path });
                        self.send_write(id, "riltra_ui_vault_init", args, Wrote::Init);
                    }
                    Some(_) => self.refuse_write(id, "not_ready", "the data folder is not ready"),
                    None => self.refuse_write(id, "invalid_path", "the path is not plain text"),
                }
                self.publish();
            }
            Cmd::VaultWrite { .. } | Cmd::VaultInit { .. } => {}
            Cmd::Timeout(timeout) => self.config.timeout = timeout,
            Cmd::Shutdown => unreachable!("handled by the loop"),
        }
    }

    fn fail(&mut self, target: Target, error: &str, message: &str) {
        let (error, message) = (error.to_string(), clean(message));
        match target {
            Target::Folder => self.view.folder = FolderState::Failed { error, message },
            _ => self.set(
                target,
                Panel::Failed {
                    error,
                    message,
                    command: None,
                },
            ),
        }
    }

    /// A failure whose error payload named a command: kept beside the message, unchanged.
    fn fail_with_command(
        &mut self,
        target: Target,
        error: &str,
        message: &str,
        command: Option<String>,
    ) {
        self.fail(target, error, message);
        if let Some(Panel::Failed { command: slot, .. }) = self.panel(target) {
            *slot = command;
        }
    }

    /// Start the next queued request. A sidecar is started when there is none.
    async fn start_next(&mut self) {
        if self.sidecar.is_none() {
            let (abort, aborted) = oneshot::channel();
            let launch = self.config.launch.clone();
            let (home, limit) = (self.home.clone(), self.config.timeout);
            let task = tokio::spawn(async move {
                Sidecar::spawn(&launch, home.as_deref(), limit, aborted).await
            });
            self.starting = Some(Starting { abort, task });
            return;
        }
        let Some(target) = self.queue.pop_front() else {
            return;
        };
        let repo = self.view.repo.clone().unwrap_or_default();
        let (tool, args) = match target {
            Target::Folder => ("riltra_repo_list", json!({})),
            Target::Status => ("riltra_repo_status", json!({ "repo": repo })),
            // The Overview shows no flows, and building them more than doubles the wait.
            Target::Map => (
                "riltra_project_map",
                json!({ "repo": repo, "flows": false, "depth": self.view.depth }),
            ),
            Target::Search => match &self.view.query {
                Some(Query {
                    text,
                    mode: Mode::Words,
                }) => ("riltra_code_query", json!({ "repo": repo, "text": text })),
                query => (
                    "riltra_code_search",
                    json!({ "repo": repo, "query": query.as_ref().map(|q| &q.text) }),
                ),
            },
            Target::Detail => (
                "riltra_code_packet",
                json!({ "repo": repo, "anchors": [self.selector] }),
            ),
            Target::Callers | Target::Callees | Target::Impact => {
                let mut args = self.anchor().unwrap_or_else(|| json!({}));
                args["repo"] = json!(repo);
                let tool = match target {
                    Target::Callers => "riltra_code_callers",
                    Target::Callees => "riltra_code_callees",
                    _ => "riltra_code_impact",
                };
                (tool, args)
            }
            Target::Changes | Target::Checks => {
                let mut args = json!({ "repo": repo });
                if let Some(set) = &self.view.changeset {
                    args["scope"] = json!(set.scope);
                    if let Some(base) = &set.base {
                        args["base"] = json!(base);
                    }
                }
                let tool = match target {
                    Target::Changes => "riltra_code_changes",
                    _ => "riltra_change_checks",
                };
                (tool, args)
            }
            Target::Notes => {
                let Some(query) = &self.view.note_query else {
                    return;
                };
                let mut args = json!({
                    "repo": repo,
                    "include_archived": query.archived,
                    "include_superseded": query.superseded,
                    "include_retracted": query.retracted,
                    "limit": LADDER[self.notes_page.rung],
                });
                let by = match query.by {
                    NoteBy::Text => "query",
                    NoteBy::Path => "path",
                };
                args[by] = json!(query.text);
                if let Some(kind) = &query.kind {
                    args["kind"] = json!(kind);
                }
                if let Some((offset, generation)) = self.notes_page.from {
                    args["offset"] = json!(offset);
                    args["generation"] = json!(generation);
                }
                ("riltra_knowledge_search", args)
            }
            Target::Note => {
                let Some(mut args) = self.note_selector.clone() else {
                    return;
                };
                args["repo"] = json!(repo);
                ("riltra_knowledge_show", args)
            }
            Target::Outbound | Target::Inbound => {
                let Some(mut args) = self.shown_note() else {
                    return;
                };
                let (direction, rung) = match target {
                    Target::Outbound => ("outbound", self.outbound_page.rung),
                    _ => ("inbound", self.inbound_page.rung),
                };
                args["repo"] = json!(repo);
                args["direction"] = json!(direction);
                args["limit"] = json!(LADDER[rung]);
                ("riltra_knowledge_related", args)
            }
            Target::VaultStatus => ("riltra_vault_status", json!({})),
            Target::VaultList if self.view.vault_query.text.is_some() => (
                "riltra_note_search",
                json!({
                    "query": self.view.vault_query.text,
                    "limit": LADDER[self.vault_page.rung],
                    "offset": self.view.vault_query.offset,
                }),
            ),
            Target::VaultList => {
                let query = &self.view.vault_query;
                let mut args = json!({
                    "limit": LADDER[self.vault_page.rung],
                    "offset": query.offset,
                });
                if let Some(zone) = &query.zone {
                    args["zone"] = json!(zone);
                }
                if let Some(project) = &query.project {
                    args["project"] = json!(project);
                }
                ("riltra_note_list", args)
            }
            Target::TreeScratch | Target::TreeWorkspace | Target::TreeWiki => {
                let zone = TREES.iter().position(|t| *t == target).unwrap_or(0);
                let have = self.tree_rows[zone].len();
                (
                    "riltra_note_list",
                    json!({ "zone": ZONES[zone], "offset": have,
                        "limit": TREE_PAGE.min(TREE_MAX - have) }),
                )
            }
            Target::VaultWrite => match &self.write {
                Some(write) => (write.tool, write.args.clone()),
                None => return,
            },
            Target::VaultNote => ("riltra_note_read", json!({ "path": self.view.vault_path })),
            Target::VaultLinks => ("riltra_note_links", json!({ "path": self.view.vault_path })),
            Target::VaultHistory => (
                "riltra_note_history",
                json!({ "path": self.view.vault_path }),
            ),
        };
        let sent = match &self.sidecar {
            Some(sidecar) => sidecar.send(tool, args).await,
            None => Err("no sidecar".into()),
        };
        match sent {
            Ok(handle) => {
                self.flight = Some(Flight {
                    target,
                    reply: handle.rx,
                    deadline: Instant::now() + self.limit(target),
                });
                match target {
                    Target::Folder => self.view.folder = FolderState::Checking,
                    _ => self.set(target, Panel::Loading),
                }
            }
            Err(e) => {
                self.stop().await;
                self.fail(target, "sidecar_lost", &e);
            }
        }
        self.publish();
    }

    /// `changes` and `checks` run Git over the whole change: 60 s where others get 10 s.
    fn limit(&self, target: Target) -> Duration {
        match target {
            Target::Changes | Target::Checks => self.config.timeout * 6,
            t if OF_VAULT.contains(&t) => self.config.timeout * 6,
            _ => self.config.timeout,
        }
    }

    /// A start ended on its own. A failure belongs to the request that waits first.
    fn started(&mut self, got: Result<Result<Sidecar, Startup>, JoinError>) {
        self.starting = None;
        let failed = match got {
            Ok(Ok(sidecar)) => {
                self.view.core_version = sidecar.version.clone();
                self.sidecar = Some(sidecar);
                return;
            }
            Ok(Err(failed)) => failed,
            Err(e) => Startup::Failed(e.to_string()),
        };
        let Some(target) = self.queue.pop_front() else {
            return;
        };
        match failed {
            Startup::TimedOut => self.timed_out(target),
            Startup::Failed(e) => self.fail(target, "sidecar_start", &e),
        }
        self.publish();
    }

    async fn finish(&mut self, target: Target, outcome: Result<(bool, String), String>) {
        self.flight = None;
        let (is_error, text) = match outcome {
            Ok(reply) => reply,
            Err(e) => {
                // A sidecar that died is replaced before the next request.
                let too_long = self.sidecar.as_ref().is_some_and(Sidecar::overflowed);
                self.stop().await;
                if too_long {
                    // A smaller page of the same list may still fit.
                    if let Some(page) = self.page(target).filter(|p| p.rung + 1 < LADDER.len()) {
                        page.rung += 1;
                        self.enqueue(target);
                        return self.publish();
                    }
                    let message = "the answer is larger than this viewer reads";
                    self.fail(target, "payload_too_large", message);
                } else {
                    self.fail(target, "sidecar_lost", &e);
                }
                return self.publish();
            }
        };
        let payload: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if target == Target::VaultNote {
            let answer = match is_error {
                true => Err(payload["kind"].as_str().unwrap_or("error")),
                false => Ok(()),
            };
            if self.settle_lost(answer) {
                return self.publish();
            }
        }
        if is_error {
            let kind = payload["kind"].as_str().unwrap_or("error");
            // `schema_outdated` of a vault is not the state of an index.
            let index = verdict::from_error(kind).filter(|_| !OF_VAULT.contains(&target));
            match index {
                Some(index) if target != Target::Folder => {
                    self.accept(target, index, None, verdict::repair_of_error(&payload));
                }
                _ => self.fail_with_command(
                    target,
                    kind,
                    payload["message"].as_str().unwrap_or(&text),
                    payload["command"].as_str().map(String::from),
                ),
            }
        } else if !payload.is_object() {
            self.fail(
                target,
                "invalid_response",
                "the core did not answer with JSON",
            );
        } else {
            let index = match target {
                Target::Folder => None,
                Target::Status => Some(verdict::from_status(&payload)),
                Target::Map => Some(verdict::from_map(&payload)),
                Target::Search
                | Target::Detail
                | Target::Callers
                | Target::Callees
                | Target::Impact => Some(verdict::from_code(&payload)),
                Target::Changes | Target::Checks => Some(verdict::from_change(&payload)),
                Target::Notes
                | Target::Note
                | Target::Outbound
                | Target::Inbound
                | Target::VaultStatus
                | Target::VaultList
                | Target::VaultNote
                | Target::VaultLinks
                | Target::VaultHistory
                | Target::VaultWrite
                | Target::TreeScratch
                | Target::TreeWorkspace
                | Target::TreeWiki => Some(IndexState::NotApplicable),
            };
            let repair = match target {
                Target::Status => verdict::repair_of_status(&payload),
                Target::Map => verdict::repair_of_map(&payload),
                _ => None,
            };
            if let Some(zone) = TREES.iter().position(|t| *t == target) {
                self.grow_tree(zone, &payload);
                return self.publish();
            }
            match index {
                Some(index) => self.accept(target, index, Some(payload), repair),
                None => self.accept_repos(&payload),
            }
            if target == Target::Note {
                // Asked for at the id and revision this answer names.
                self.outbound_page = Page::default();
                self.inbound_page = Page::default();
                self.enqueue(Target::Outbound);
                self.enqueue(Target::Inbound);
            }
            if target == Target::VaultNote {
                self.enqueue(Target::VaultLinks);
                self.enqueue(Target::VaultHistory);
            }
        }
        self.publish();
    }

    fn accept(
        &mut self,
        target: Target,
        index: IndexState,
        data: Option<Value>,
        repair: Option<Repair>,
    ) {
        let listed = matches!(
            index,
            IndexState::Fresh | IndexState::Stale { .. } | IndexState::Unknown { .. }
        );
        let keeps = listed && data.is_some();
        // The first map of a project settles its depth: a map whose folders the core cut is
        // not shown, and the fallback depth is asked instead.
        if target == Target::Map && keeps {
            let new = self.view.repo.clone();
            if let Some(repo) = new.filter(|r| !self.depths.contains_key(r)) {
                let omissions = data.as_ref().and_then(|d| d["omissions"].as_array());
                let cut = omissions.is_some_and(|all| {
                    all.iter()
                        .any(|o| o["section"] == "areas" && o["reason"] == "item_limit")
                });
                let depth = if cut { FALLBACK_DEPTH } else { self.view.depth };
                self.depths.insert(repo, depth);
                if cut {
                    self.view.depth = depth;
                    return self.enqueue(Target::Map);
                }
            }
        }
        // A new depth or a reload may leave the picked folder out of the report.
        let areas = data.as_ref().and_then(|d| d["areas"].as_array());
        if let (Target::Map, true, Some(chosen), Some(areas)) =
            (target, listed, &self.view.selected_area, areas)
        {
            if !areas.iter().any(|a| a["area"] == chosen.as_str()) {
                self.view.selected_area = None;
            }
        }
        // The sequence number of the snapshot that first shows this answer.
        let list = self.view.seq + 1;
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        let done = Panel::Done {
            list,
            at,
            index,
            data,
            repair,
        };
        if let (Target::Map, Some(repo)) = (target, &self.view.repo) {
            if keeps {
                let at = (repo.clone(), self.view.depth);
                self.last_maps.insert(at, done.clone());
            } else {
                // The index is gone: no depth has a map to show any more.
                self.last_maps.retain(|(of, _), _| of != repo);
            }
        }
        self.set(target, done);
    }

    /// Add a page to a tree, and ask for the next one while there is one under the cap.
    fn grow_tree(&mut self, zone: usize, payload: &Value) {
        let Some(notes) = payload["notes"].as_array() else {
            return self.fail(TREES[zone], "invalid_response", "no note list");
        };
        let rows = &mut self.tree_rows[zone];
        rows.extend(
            notes
                .iter()
                .map(|n| json!({ "path": n["path"], "title": n["title"] })),
        );
        let more = payload["truncated"] == true;
        if more && !notes.is_empty() && rows.len() < TREE_MAX {
            return self.enqueue(TREES[zone]);
        }
        let data = json!({
            "notes": std::mem::take(rows),
            "total": payload["total"], "truncated": more,
            "complete": payload["complete"], "omitted": payload["omitted"],
        });
        self.accept(TREES[zone], IndexState::NotApplicable, Some(data), None);
    }

    fn accept_repos(&mut self, payload: &Value) {
        let Some(list) = payload["repos"].as_array() else {
            return self.fail(Target::Folder, "invalid_response", "no repository list");
        };
        self.view.repos = list
            .iter()
            .filter_map(|r| {
                Some(Repo {
                    name: r["name"].as_str()?.into(),
                    root: r["root"].as_str().unwrap_or_default().into(),
                })
            })
            .collect();
        self.view.folder = if self.view.repos.is_empty() {
            FolderState::Empty
        } else {
            FolderState::Ready
        };
    }

    async fn time_out(&mut self, target: Target) {
        self.stop().await;
        self.timed_out(target);
        self.publish();
    }

    fn timed_out(&mut self, target: Target) {
        match target {
            Target::Folder => self.view.folder = FolderState::TimedOut,
            _ => self.set(target, Panel::TimedOut),
        }
    }
}

/// Run until `Shutdown` or until the sender is dropped; the sidecar is gone on return.
/// The first command should be `Cmd::Folder`.
pub async fn run(
    config: Config,
    mut cmds: mpsc::UnboundedReceiver<Cmd>,
    emit: impl Fn(View) + Send + 'static,
) {
    let mut session = Session::new(config, emit);
    loop {
        // Take every waiting command before starting the next request.
        let idle = session.flight.is_none() && session.starting.is_none();
        if idle && cmds.is_empty() && !session.queue.is_empty() {
            session.start_next().await;
            continue;
        }
        let wake = tokio::select! {
            biased;
            cmd = cmds.recv() => Wake::Cmd(cmd),
            wake = answer(&mut session.flight) => wake,
            wake = startup(&mut session.starting) => wake,
        };
        match wake {
            Wake::Cmd(None | Some(Cmd::Shutdown)) => break,
            Wake::Cmd(Some(cmd)) => session.command(cmd).await,
            Wake::Started(got) => session.started(got),
            Wake::Reply(target, outcome) => session.finish(target, outcome).await,
            Wake::Timeout(target) => session.time_out(target).await,
        }
    }
    session.stop().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn area_selector_rule() {
        let at = json!({ "path": "a.rs", "line": 3, "col": 1, "name": "main" });
        assert_eq!(
            area_selector(&at),
            Some(json!({ "path": "a.rs", "line": 3, "col": 1 }))
        );
        // A conventional entry file: no position, so only its name can be looked up.
        let named = json!({ "path": "a.rs", "line": null, "col": null, "name": "run" });
        assert_eq!(
            area_selector(&named),
            Some(json!({ "target": "run", "in": "a.rs" }))
        );
        let bare = json!({ "path": "a.rs", "line": null, "col": null, "name": null });
        assert_eq!(area_selector(&bare), None);
    }

    fn bare() -> Session<fn(View)> {
        let config = Config {
            launch: Launch {
                bin: "unused".into(),
                temp_root: "unused".into(),
                max_line: 0,
                env: Vec::new(),
            },
            env_home: None,
            base: None,
            timeout: Duration::from_secs(1),
        };
        Session::new(config, |_| {})
    }

    #[tokio::test]
    async fn stop_does_not_wait_again_for_a_late_reply() {
        let mut session = bare();
        // `select!` picks at random between a reply and a deadline that are both due.
        for _ in 0..32 {
            let (_, reply) = oneshot::channel();
            session.flight = Some(Flight {
                target: Target::VaultWrite,
                reply,
                deadline: Instant::now(),
            });
            answer(&mut session.flight).await;
            // Polling a finished receiver again would panic.
            session.stop().await;
        }
    }

    /// A session whose move of `Wiki/a.md` was never answered, at its read of the old path.
    async fn after_a_lost_move() -> Session<fn(View)> {
        let mut session = bare();
        session.view.screen = Screen::Vault;
        session.view.vault_path = Some("Wiki/b.md".into());
        session.remember(Screen::Vault, true);
        session.view.vault_path = Some("Wiki/a.md".into());
        session.remember(Screen::Vault, true);
        session.write = Some(Write {
            tool: "riltra_ui_note_move",
            args: json!({}),
            of: Wrote::Move {
                from: "Wiki/a.md".into(),
                to: "Scratch".into(),
            },
        });
        session.view.vault_write = Panel::TimedOut;
        session.publish();
        session
    }

    async fn read(session: &mut Session<fn(View)>, found: bool) {
        session.queue.retain(|t| *t != Target::VaultNote);
        let answer = match found {
            true => (false, r#"{"path":"x","hash":"0"}"#.to_string()),
            false => (
                true,
                r#"{"kind":"not_found","message":"no note"}"#.to_string(),
            ),
        };
        session.finish(Target::VaultNote, Ok(answer)).await;
    }

    #[tokio::test]
    async fn a_lost_move_that_landed_follows_the_note() {
        let mut session = after_a_lost_move().await;
        read(&mut session, false).await;
        assert_eq!(session.view.vault_path.as_deref(), Some("Scratch/a.md"));
        assert!(session.queue.contains(&Target::VaultNote));
        read(&mut session, true).await;
        assert_eq!(session.view.vault_path.as_deref(), Some("Scratch/a.md"));
        assert_eq!(session.view.vault_write, Panel::Idle);
        let places = session
            .definition_history
            .iter()
            .map(|l| l.vault_path.as_deref());
        assert_eq!(
            places.collect::<Vec<_>>(),
            [Some("Wiki/b.md"), Some("Scratch/a.md")]
        );
        for target in [Target::VaultStatus, Target::TreeScratch, Target::TreeWiki] {
            assert!(session.queue.contains(&target), "{target:?}");
        }
    }

    #[tokio::test]
    async fn a_lost_move_that_did_not_stays() {
        // The note is still at the old path: the new one is never read.
        let mut session = after_a_lost_move().await;
        read(&mut session, true).await;
        assert_eq!(session.view.vault_path.as_deref(), Some("Wiki/a.md"));
        assert!(session.lost.is_none());
        // It is at neither path: the new one is tried once, then the old one is shown.
        let mut session = after_a_lost_move().await;
        read(&mut session, false).await;
        read(&mut session, false).await;
        assert_eq!(session.view.vault_path.as_deref(), Some("Wiki/a.md"));
        read(&mut session, false).await;
        assert_eq!(session.view.vault_path.as_deref(), Some("Wiki/a.md"));
        assert!(matches!(session.view.vault_note, Panel::Failed { .. }));
        assert_eq!(session.view.vault_write, Panel::TimedOut);
        let places = session
            .definition_history
            .iter()
            .map(|l| l.vault_path.as_deref());
        assert_eq!(
            places.collect::<Vec<_>>(),
            [Some("Wiki/b.md"), Some("Wiki/a.md")]
        );
    }

    /// A session with two projects and no core: answers are handed to it.
    fn two_projects() -> Session<fn(View)> {
        let mut session = bare();
        session.view.folder = FolderState::Ready;
        session.view.repos = ["a", "b"]
            .map(|name| Repo {
                name: name.into(),
                root: String::new(),
            })
            .into();
        session
    }

    async fn select(session: &mut Session<fn(View)>, repo: &str) {
        session.command(Cmd::Select(repo.into())).await;
    }

    async fn reply(session: &mut Session<fn(View)>, is_error: bool, payload: Value) {
        session.queue.retain(|t| *t != Target::Map);
        let answer = (is_error, payload.to_string());
        session.finish(Target::Map, Ok(answer)).await;
    }

    async fn answer_map(session: &mut Session<fn(View)>, mark: &str) {
        let payload = json!({ "snapshot": { "status": "fresh", "reasons": [] }, "mark": mark,
            "areas": [{ "area": "src", "hubs": [],
                "entry_points": [{ "path": "m.rs", "line": 1, "col": 2, "name": "main" }] }] });
        reply(session, false, payload).await;
    }

    fn mark(panel: Option<&Panel>) -> Option<(&str, u64)> {
        match panel? {
            Panel::Done {
                list,
                data: Some(data),
                ..
            } => Some((data["mark"].as_str()?, *list)),
            _ => None,
        }
    }

    /// `a` was answered, then `b`, and `a` is asked for again.
    async fn back_at_a() -> (Session<fn(View)>, u64) {
        let mut session = two_projects();
        select(&mut session, "a").await;
        answer_map(&mut session, "A1").await;
        let list = mark(Some(&session.view.map)).unwrap().1;
        select(&mut session, "b").await;
        assert_eq!(session.view.last_map, None, "nothing of a under b");
        answer_map(&mut session, "B1").await;
        select(&mut session, "a").await;
        (session, list)
    }

    #[tokio::test]
    async fn a_project_seen_before_shows_its_last_map_at_once() {
        let (mut session, list) = back_at_a().await;
        assert_eq!(session.view.map, Panel::Queued);
        assert_eq!(session.view.status, Panel::Queued);
        assert_eq!(mark(session.view.last_map.as_ref()), Some(("A1", list)));
        answer_map(&mut session, "A2").await;
        let now = mark(Some(&session.view.map)).unwrap();
        assert!(now.0 == "A2" && now.1 > list, "{now:?}");
        assert_eq!(session.view.last_map, None);
    }

    #[tokio::test]
    async fn the_last_map_stays_beside_a_failed_refresh() {
        let (mut session, list) = back_at_a().await;
        session.time_out(Target::Map).await;
        assert_eq!(session.view.map, Panel::TimedOut);
        assert_eq!(mark(session.view.last_map.as_ref()), Some(("A1", list)));
        session.finish(Target::Map, Err("gone".into())).await;
        assert!(matches!(session.view.map, Panel::Failed { .. }));
        assert_eq!(mark(session.view.last_map.as_ref()), Some(("A1", list)));
    }

    #[tokio::test]
    async fn a_map_whose_index_is_gone_is_forgotten() {
        let (mut session, _) = back_at_a().await;
        let gone = json!({ "kind": "no_index", "message": "no index" });
        reply(&mut session, true, gone).await;
        assert!(matches!(session.view.map, Panel::Done { data: None, .. }));
        assert_eq!(session.view.last_map, None);
        select(&mut session, "b").await;
        select(&mut session, "a").await;
        assert_eq!(session.view.last_map, None);
    }

    async fn answer_cut(session: &mut Session<fn(View)>, mark: &str, section: &str, reason: &str) {
        let payload = json!({ "snapshot": { "status": "fresh", "reasons": [] }, "mark": mark,
            "areas": [],
            "omissions": [{ "section": section, "reason": reason, "omitted_count": 3 }] });
        reply(session, false, payload).await;
    }

    async fn answer_cut_areas(session: &mut Session<fn(View)>, mark: &str) {
        answer_cut(session, mark, "areas", "item_limit").await;
    }

    /// The depth, and whether a map is waiting to be asked for.
    fn asking(session: &Session<fn(View)>) -> (u8, bool) {
        (session.view.depth, session.queue.contains(&Target::Map))
    }

    /// `a` opened, its map cut at depth 4, and the depth 2 map answered as `A2`.
    async fn settled_at_2() -> Session<fn(View)> {
        let mut session = two_projects();
        select(&mut session, "a").await;
        answer_cut_areas(&mut session, "cut").await;
        answer_map(&mut session, "A2").await;
        session
    }

    fn marked(panel: Option<&Panel>) -> Option<&str> {
        mark(panel).map(|m| m.0)
    }

    #[tokio::test]
    async fn a_cut_map_is_asked_again_at_depth_2_and_never_shown() {
        let mut session = two_projects();
        select(&mut session, "a").await;
        answer_cut_areas(&mut session, "cut").await;
        assert_eq!(asking(&session), (2, true));
        assert_eq!(session.view.map, Panel::Queued);
        assert_eq!(session.view.last_map, None);
        // Cut at 2 as well: it is shown, there is no further fallback.
        answer_cut_areas(&mut session, "A2").await;
        assert_eq!(marked(Some(&session.view.map)), Some("A2"));
        session.command(Cmd::Reload).await;
        assert_eq!(asking(&session), (2, true));
        assert_eq!(marked(session.view.last_map.as_ref()), Some("A2"));
        select(&mut session, "b").await;
        assert_eq!(asking(&session), (4, true));
        select(&mut session, "a").await;
        assert_eq!(asking(&session), (2, true));
        assert_eq!(marked(session.view.last_map.as_ref()), Some("A2"));
    }

    #[tokio::test]
    async fn only_cut_areas_lower_the_depth() {
        for (section, reason) in [("hubs", "item_limit"), ("areas", "json_budget")] {
            let mut session = two_projects();
            select(&mut session, "a").await;
            answer_cut(&mut session, "A4", section, reason).await;
            assert_eq!(session.view.depth, 4, "{section} {reason}");
            assert_eq!(marked(Some(&session.view.map)), Some("A4"));
        }
    }

    #[tokio::test]
    async fn the_automatic_depth_is_settled_once() {
        let mut session = two_projects();
        select(&mut session, "a").await;
        answer_map(&mut session, "A4").await;
        session.command(Cmd::Reload).await;
        answer_cut_areas(&mut session, "grown").await;
        assert_eq!(session.view.depth, 4);
        assert_eq!(marked(Some(&session.view.map)), Some("grown"));
    }

    #[tokio::test]
    async fn a_depth_chosen_by_hand_is_kept() {
        let mut session = settled_at_2().await;
        session.command(Cmd::SetDepth { depth: 4 }).await;
        answer_cut_areas(&mut session, "A4").await;
        assert_eq!(session.view.depth, 4);
        assert_eq!(marked(Some(&session.view.map)), Some("A4"));
        session.command(Cmd::Reload).await;
        assert_eq!(asking(&session), (4, true));
        assert_eq!(marked(session.view.last_map.as_ref()), Some("A4"));
        select(&mut session, "b").await;
        select(&mut session, "a").await;
        assert_eq!(asking(&session), (4, true));
        assert_eq!(marked(session.view.last_map.as_ref()), Some("A4"));
        // Each depth shows its own map, and only that one.
        session.command(Cmd::SetDepth { depth: 2 }).await;
        assert_eq!(marked(session.view.last_map.as_ref()), Some("A2"));
        session.command(Cmd::SetDepth { depth: 3 }).await;
        assert_eq!(session.view.last_map, None);
    }

    #[tokio::test]
    async fn a_reload_at_a_chosen_depth_keeps_its_last_map() {
        for depth in 1..=3 {
            let mut session = two_projects();
            select(&mut session, "a").await;
            answer_map(&mut session, "A4").await;
            session.command(Cmd::SetDepth { depth }).await;
            answer_map(&mut session, "chosen").await;
            session.command(Cmd::Reload).await;
            assert_eq!(asking(&session), (depth, true));
            assert_eq!(marked(session.view.last_map.as_ref()), Some("chosen"));
            session.time_out(Target::Map).await;
            assert_eq!(session.view.map, Panel::TimedOut);
            assert_eq!(marked(session.view.last_map.as_ref()), Some("chosen"));
            session.finish(Target::Map, Err("gone".into())).await;
            assert!(matches!(session.view.map, Panel::Failed { .. }));
            assert_eq!(marked(session.view.last_map.as_ref()), Some("chosen"));
        }
    }

    #[tokio::test]
    async fn another_project_picked_during_the_fallback_starts_at_depth_4() {
        let mut session = two_projects();
        select(&mut session, "a").await;
        answer_cut_areas(&mut session, "cut").await;
        select(&mut session, "b").await;
        assert_eq!(asking(&session), (4, true));
        assert_eq!(session.view.last_map, None);
        answer_map(&mut session, "B4").await;
        assert_eq!(session.view.depth, 4);
        select(&mut session, "a").await;
        assert_eq!(asking(&session), (2, true));
        assert_eq!(session.view.last_map, None);
    }

    #[tokio::test]
    async fn a_first_map_without_an_answer_settles_no_depth() {
        let mut session = two_projects();
        select(&mut session, "a").await;
        session.time_out(Target::Map).await;
        session.command(Cmd::Reload).await;
        let gone = json!({ "kind": "no_index", "message": "no index" });
        reply(&mut session, true, gone).await;
        session.command(Cmd::Reload).await;
        assert_eq!(asking(&session), (4, true));
        answer_cut_areas(&mut session, "cut").await;
        assert_eq!(asking(&session), (2, true));
        // The second request fails: the failure stays, and a retry asks depth 2.
        session.time_out(Target::Map).await;
        assert_eq!(session.view.map, Panel::TimedOut);
        assert_eq!(session.view.last_map, None);
        session.command(Cmd::Reload).await;
        assert_eq!(asking(&session), (2, true));
    }

    #[tokio::test]
    async fn a_new_tab_opens_a_project_at_its_depth() {
        let mut session = settled_at_2().await;
        select(&mut session, "b").await;
        let place = Place::Project {
            repo: "a".into(),
            screen: Screen::Overview,
        };
        session.command(Cmd::NewTabAt(place)).await;
        assert_eq!(asking(&session), (2, true));
        assert_eq!(marked(session.view.last_map.as_ref()), Some("A2"));
    }

    #[tokio::test]
    async fn the_last_map_is_of_the_same_depth_and_folder() {
        let (mut session, _) = back_at_a().await;
        answer_map(&mut session, "A2").await;
        session.command(Cmd::SetDepth { depth: 2 }).await;
        assert_eq!(session.view.map, Panel::Queued);
        assert_eq!(session.view.last_map, None, "another depth");
        answer_map(&mut session, "shallow").await;
        // The project opens again at the chosen depth.
        select(&mut session, "b").await;
        select(&mut session, "a").await;
        assert_eq!(marked(session.view.last_map.as_ref()), Some("shallow"));
        session.command(Cmd::Folder(Ok(None))).await;
        session.view.folder = FolderState::Ready;
        session.view.repos = vec![Repo {
            name: "a".into(),
            root: String::new(),
        }];
        select(&mut session, "a").await;
        assert_eq!(
            asking(&session),
            (4, true),
            "the depth went with the folder"
        );
        assert_eq!(session.view.map, Panel::Queued);
        assert_eq!(session.view.last_map, None, "another folder");
    }

    #[tokio::test]
    async fn rows_of_the_last_map_open() {
        let (mut session, list) = back_at_a().await;
        session.command(Cmd::SelectArea { list, index: 0 }).await;
        assert_eq!(session.view.selected_area.as_deref(), Some("src"));
        let open = Cmd::Open {
            from: Pick::Entries,
            list,
            index: 0,
        };
        session.command(open).await;
        assert_eq!(session.view.screen, Screen::Code);
        assert_eq!(
            session.selector,
            Some(json!({ "path": "m.rs", "line": 1, "col": 2 }))
        );
    }

    #[tokio::test]
    async fn a_reload_keeps_the_map_on_screen_while_it_is_asked_again() {
        let mut session = two_projects();
        select(&mut session, "a").await;
        answer_map(&mut session, "A1").await;
        session.command(Cmd::Reload).await;
        assert_eq!(session.view.map, Panel::Queued);
        assert_eq!(mark(session.view.last_map.as_ref()).unwrap().0, "A1");
    }
}
