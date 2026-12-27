<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  import { tick, untrack } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { prefersReducedMotion } from "svelte/motion";
  import Changes from "./Changes.svelte";
  import Code from "./Code.svelte";
  import { dirty, held, keeps, newDraft, settle, startEdit, toDisk, type Draft } from "./edit";
  import Editor from "./Editor.svelte";
  import { freshUi, prune } from "./graph";
  import Icon from "./Icon.svelte";
  import Knowledge from "./Knowledge.svelte";
  import { animates, closesSettings, crumbs, detailsShown, folderCardShown, headingWait, opens, overlays, panelAfterMove, panelShown, projectChange, screenNames, setPanel, type Crumb } from "./nav";
  import { noteError, notesEmpty } from "./notes";
  import Overview from "./Overview.svelte";
  import Palette from "./Palette.svelte";
  import { setSide, type SideTab } from "./Side.svelte";
  import Tree from "./Tree.svelte";
  import Vault from "./Vault.svelte";
  import type { Mode, NoteFilters, View } from "./types";
  import { busy, focusLater, indexWords, listedMap, stateWords as words, statusWords, warningBlock } from "./words";

  // The window renders snapshots from the adapter and keeps no results of its own.
  let view = $state<View | null>(null);
  let settings = $state(false);
  let settingsDialog = $state<HTMLDialogElement>();
  let problem = $state("");
  let notice = $state("");
  // The explorer starts closed where there is no room beside the page.
  let treeChoice = $state<boolean | null>(null);
  let width = $state(1280);
  // The right panel: open or closed is kept for each of the two layouts.
  const side = $state({
    open: { narrow: false, wide: true },
    tab: "connections" as SideTab,
    panels: 0,
    get shown() {
      return detailsShown(graphView, graph.panel, panelShown(this.open, width));
    },
    set: (on: boolean) => {
      if (graphView) graph.panel = on;
      else side.open = setPanel(side.open, width, on);
    },
    close: () => {
      side.set(false);
      // The button pressed goes away with its panel.
      focusLater("#toggle-details");
    },
  });
  setSide(side);
  const detailsOpen = $derived(side.shown);
  let palette = $state<ReturnType<typeof Palette>>();
  // The switch in the settings; `null` until touched, and the system's setting applies.
  let animationChoice = $state<boolean | null>(null);
  const animate = $derived(animates(animationChoice, prefersReducedMotion.current));
  // The style sheet goes by this.
  $effect(() => {
    document.documentElement.dataset.motion = animate ? "on" : "off";
  });
  async function setAnimation() {
    const on = !animate;
    if (!(await call("set_animation", { on }))) return;
    animationChoice = on;
    // Turned on, the style sheet starts every entrance again, this dialog's too: it would
    // blink. What is on screen is already in place.
    await tick();
    document.getAnimations().forEach((animation) => animation.finish());
  }
  // The window has no native title bar: the header is it, and these are its buttons.
  const windowDo = (action: "minimize" | "toggleMaximize" | "close") =>
    getCurrentWindow()[action]().catch((e) => (problem = String(e)));

  // The Graph view's choices: kept across screens, dropped with the project.
  let graph = $state(freshUi());
  const show = (next: View | null) => {
    if (next && (!view || next.seq > view.seq)) {
      if (view && (next.repo !== view.repo || next.folder_path !== view.folder_path)) graph = freshUi();
      // A tab can reach the Overview of a remembered project after the project changed.
      if (next.last_map && !graph.places.size) graph.recalled = true;
      const map = listedMap(next.last_map ?? next.map);
      if (map) Object.assign(graph, prune(graph.selected, graph.hidden, map));
      if (view && next.repo !== view.repo) notice = projectChange(view.repo, next.repo) ?? "";
      if (view && next.location_generation !== view.location_generation) {
        side.open = panelAfterMove(side.open, width);
        if (overlays(width)) graph.panel = false;
      }
      if (settings && view && closesSettings(view, next)) settingsDialog?.close();
      view = next;
    }
  };
  // The dialog's body is there only while it is open: the page's card carries the same ids.
  async function openSettings() {
    settings = true;
    await tick();
    settingsDialog?.showModal();
  }
  // Every command of the window passes here, so unsaved text is guarded in one place.
  const call = (name: string, args?: Record<string, unknown>): Promise<boolean> => {
    // Untracked: an effect that sends a command must not run again on every key typed.
    const ask = untrack(() => {
      if (held(name, args, draft)) return true;
      if (draft && !keeps(name, args)) closeEditor();
      return false;
    });
    if (ask) {
      guard(() => call(name, args));
      return Promise.resolve(false);
    }
    return invoke(name, ["search_notes", "changes"].includes(name) ? {
      ...args, sourceScreen: view?.screen, sourceRepo: view?.repo, sourceFolder: view?.folder_path, sourceGeneration: view?.navigation_generation,
    } : args).then(
      () => ((problem = ""), true),
      (e) => ((problem = String(e)), false),
    );
  };

  // The one note being written; the window keeps no other result of its own.
  let draft = $state<Draft | null>(null);
  /** Why the last save or reload did not succeed, in the core's words. */
  let refused = $state("");
  let saved = $state(false);
  /** While "Load current version" waits: the number of the note answer on screen before it. */
  let loading = $state<number | null>(null);
  /** A command held back until the write on its way is answered. */
  let later: (() => unknown) | null = null;
  let question = $state<{ title: string; text: string; yes: string; no: string; then: () => void } | null>(null);
  let questionDialog = $state<HTMLDialogElement>();
  const unsaved = $derived(!!draft && dirty(draft));
  const saving = $derived(!!draft && draft.sent !== null);

  function closeEditor() {
    draft = null;
    refused = "";
    saved = false;
    loading = null;
    later = null;
  }
  async function ask(title: string, text: string, yes: string, then: () => void, no = "Keep editing") {
    question = { title, text, yes, no, then };
    await tick();
    if (!questionDialog?.open) questionDialog?.showModal();
  }
  function answer(yes: boolean) {
    const then = question?.then;
    questionDialog?.close();
    question = null;
    if (yes) then?.();
  }
  function guard(run: () => unknown) {
    if (!draft || !dirty(draft)) run();
    else if (draft.sent !== null) later = run;
    else {
      ask("Discard unsaved changes?", "The text you typed has not been saved.", "Discard", async () => {
        closeEditor();
        await call("set_dirty", { dirty: false });
        run();
      });
    }
  }
  // The close button and Alt+F4 are stopped in Rust while the flag is set.
  const closeWindow = async () => {
    await call("set_dirty", { dirty: false });
    windowDo("close");
  };
  listen("close-blocked", () => guard(closeWindow));
  $effect(() => {
    const value = unsaved;
    untrack(() => call("set_dirty", { dirty: value }));
  });

  function edit(note: { path: string; hash: string; content: string }) {
    closeEditor();
    draft = startEdit(note);
    focusLater("#note-text");
  }
  function create() {
    closeEditor();
    draft = newDraft();
    focusLater("#note-name");
  }
  // The hash is the one of the text on screen when asked: a newer file is refused.
  function move(note: { path: string; title: string; zone: string; hash: string }, to: string) {
    ask(`Move this note to ${to}?`, `${note.title}: ${note.zone} to ${to}`, "Move", () => {
      if (!view) return;
      call("vault_write", { id: view.vault_write_id + 1, note: { kind: "move", path: note.path, expected_hash: note.hash, to } });
      focusLater("#vault-note-title");
    }, "Cancel");
  }
  function done() {
    guard(() => {
      closeEditor();
      focusLater(view?.vault_path ? "#vault-note-title" : "#vault-list-title");
    });
  }
  function save() {
    if (!view || !draft || !dirty(draft) || draft.sent !== null || loading !== null || busy(view.vault_write)) return;
    const id = view.vault_write_id + 1;
    const note = { ...draft.note, content: toDisk(draft.text, draft.original) };
    draft.sent = id;
    refused = "";
    saved = false;
    call("vault_write", { id, note }).then((ok) => {
      if (!ok && draft?.sent === id) draft.sent = null;
    });
  }
  function loadCurrent() {
    ask("Load current version?", "Your unsaved text will be replaced by the file as it is now. Copy it first if you want to keep it.", "Load current version", () => {
      loading = view?.vault_note.state === "done" ? view.vault_note.list : -1;
      call("reload");
    });
  }
  const outcome = (panel: View["vault_write"]) => (panel.state === "failed" ? `${panel.error}: ${panel.message}` : (words[panel.state] ?? ""));
  // A snapshot answers the write, or brings the core's own text of what was saved.
  $effect(() => {
    if (!view || !draft) return;
    const { vault_write_id: id, vault_write: write, vault_note: note } = view;
    const next = settle(draft, id, write, note);
    if (next === draft) return;
    untrack(() => {
      const answered = draft!.sent !== null && next.sent === null;
      draft = next;
      if (!answered) return;
      saved = write.state === "done";
      refused = saved ? "" : outcome(write);
      const run = later;
      later = null;
      if (run) guard(run);
    });
  });
  $effect(() => {
    const note = view?.vault_note;
    if (!note || loading === null) return;
    const since = loading;
    untrack(() => {
      if (note.state === "done" && note.list !== since) {
        loading = null;
        // A cut note would be saved without its end.
        if (note.data?.truncated) refused = "truncated: true";
        else if (draft?.note.kind === "update" && note.data?.path === draft.note.path) {
          draft = startEdit(note.data);
          refused = "";
          saved = false;
        }
      } else if (["failed", "cancelled", "timed-out"].includes(note.state)) {
        loading = null;
        refused = outcome(note);
      }
    });
  });
  // The switch is read first: the first picture is drawn the way it says.
  invoke<boolean | null>("animation")
    .then((choice) => (animationChoice = choice), (e) => (problem = String(e)))
    .then(() => listen<View>("view", (e) => show(e.payload)))
    .then(async () => show(await invoke<View | null>("view")));
  listen<string>("problem", (e) => (problem = e.payload));

  const screen = $derived(view?.screen ?? "overview");
  // What the pages draw: the project's last map while the one asked for is not there.
  const shownMap = $derived(view?.last_map ?? view?.map);
  // The map as a graph is what the page shows.
  const graphView = $derived(!!view && !draft && view.folder.state === "ready" && !!view.repo && screen === "overview" &&
    !!shownMap && !!listedMap(shownMap) && graph.view === "graph" && !view.selected_area);
  // The Knowledge view's filters; the other views keep theirs.
  let filters = $state<NoteFilters>({ kind: null, archived: false, superseded: false, retracted: false });
  let lastHistoryMove = 0;
  let lastScreen: View["screen"] | null = null;
  let awaited: { at: number; target: string } | null = null;
  $effect(() => {
    if (view && (view.history_move !== lastHistoryMove || view.screen !== lastScreen)) {
      lastScreen = view.screen;
      if (view.screen === "knowledge" && view.note_query) {
        filters = { kind: view.note_query.kind, archived: view.note_query.archived,
          superseded: view.note_query.superseded, retracted: view.note_query.retracted };
      } else if (view.screen === "knowledge") {
        filters = { kind: null, archived: false, superseded: false, retracted: false };
      }
    }
    if (view && view.history_move !== lastHistoryMove) {
      lastHistoryMove = view.history_move;
      const move = view.history_move;
      const repository = view.repo;
      const folder = view.folder_path;
      const at = view.location_generation;
      awaited = null;
      tick().then(() => {
        if (view?.history_move === move && view.repo === repository && view.folder_path === folder) {
          // The heading of the page the place shows: its list, or the thing opened from it.
          const target = screen === "code" ? (view.history_inspector ? "#detail-title" : "#results-title")
            : screen === "knowledge" ? (view.history_inspector ? "#note-title" : "#notes-title")
            : screen === "changes" ? "#changes-title"
            : screen === "vault" ? (view.vault_path ? "#vault-note-title" : "#vault-list-title")
            : view.selected_area ? "#area-title" : "#areas-title";
          const heading = document.querySelector<HTMLElement>(target);
          (heading ?? document.querySelector<HTMLElement>("#workspace"))?.focus();
          if (!heading) awaited = { at, target };
        }
      });
    }
  });
  $effect(() => {
    const now = view;
    if (!now) return;
    // Its tick follows the one above, which has moved focus for this snapshot.
    tick().then(() => {
      if (!awaited) return;
      // The session drops a picked folder the new map lacks: the list is shown then.
      if (awaited.target === "#area-title" && !now.selected_area) awaited.target = "#areas-title";
      const heading = document.querySelector<HTMLElement>(awaited.target);
      const next = headingWait(awaited.at, now, document.activeElement?.id === "workspace", !!heading);
      if (next === "focus") heading?.focus();
      if (next !== "wait") awaited = null;
    });
  });
  const notes = $derived(screen === "knowledge");

  // A changed filter repeats the search the backend holds, not what is being typed.
  function filter(change: Partial<NoteFilters>) {
    Object.assign(filters, change);
    if (view?.note_query) call("search_notes", { query: { ...view.note_query, ...filters } });
  }

  // In the same tab the page changes under the closed dialog, which gives focus back to what
  // opened it; a new tab counts as a move, so its heading gets focus on its own.
  function searchFromDialog(text: string, mode: Mode | null, newTab: boolean) {
    call("tab_search", { text, mode, newTab });
    if (!newTab) focusLater(mode ? "#results-title" : "#vault-list-title");
  }
  function openTouched(list: number, index: number) {
    call("open", { from: "changes", list, index });
    focusLater("#detail-title");
  }
  function openLinked(index: number) {
    if (view?.detail.state !== "done") return;
    call("open_note", { from: "linked", list: view.detail.list, index });
    focusLater("#note-title");
  }
  function toDefinition() {
    if (view?.note.state !== "done" || view.detail.state !== "done") return;
    call("linked_definition", { noteList: view.note.list, detailList: view.detail.list });
    focusLater("#detail-title");
  }
  // A tab is the adapter's: the window names it by its place in the strip.
  const newTab = () => call("tab_new", { screen: openable ? "vault" : "overview" });
  const closeTab = (index: number) => call("tab_close", { index });
  function tabKeys(event: KeyboardEvent): boolean {
    if (!view || !(event.ctrlKey || event.metaKey) || event.altKey) return false;
    const key = event.key.toLowerCase();
    const step = key === "pagedown" ? 1 : key === "pageup" ? -1 : 0;
    const count = view.tabs.length;
    if (step && event.shiftKey) {
      const to = view.active + step;
      if (to >= 0 && to < count) call("tab_move", { from: view.active, to });
    } else if (step) call("tab_select", { index: (view.active + step + count) % count });
    else if (key === "t" && !event.shiftKey) newTab();
    else if (key === "w" && !event.shiftKey) closeTab(view.active);
    else return false;
    return true;
  }
  function shortcut(event: KeyboardEvent) {
    // Ctrl+S is the editor's, never the webview's "save page".
    if (draft && (event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "s") {
      event.preventDefault();
      if (!question && !settings) save();
      return;
    }
    // Under the settings dialog there is no page to drive; its keys stay off the webview.
    if (settings) {
      const key = event.key.toLowerCase();
      const command = (event.ctrlKey || event.metaKey) && ["k", "l", "t", "w", "pageup", "pagedown", "[", "]"].includes(key);
      if (command || (event.altKey && ["arrowleft", "arrowright"].includes(key))) event.preventDefault();
      return;
    }
    if (tabKeys(event)) {
      event.preventDefault();
      return;
    }
    const back = (event.altKey && !event.ctrlKey && !event.metaKey && event.key === "ArrowLeft") ||
      (event.metaKey && !event.altKey && !event.ctrlKey && event.key === "[");
    const forward = (event.altKey && !event.ctrlKey && !event.metaKey && event.key === "ArrowRight") ||
      (event.metaKey && !event.altKey && !event.ctrlKey && event.key === "]");
    if (!event.shiftKey && (back || forward)) {
      event.preventDefault();
      if (back && view?.can_go_back) call("back");
      if (forward && view?.can_go_forward) call("forward");
      return;
    }
    if ((event.ctrlKey || event.metaKey) && ["k", "l"].includes(event.key.toLowerCase())) {
      event.preventDefault();
      palette?.open();
    }
  }

  const ready = $derived(view?.folder.state === "ready");
  // The vault is global: it needs a readable data folder, not a repository.
  const openable = $derived(view?.folder.state === "ready" || view?.folder.state === "empty");
  const vault = $derived(screen === "vault" && openable);
  // The first tab is the notes list. Once: a later folder keeps the screen on show.
  let started = false;
  $effect(() => {
    if (started || !view || !openable) return;
    started = true;
    if (!view.repo && view.screen !== "vault") call("navigate", { screen: "vault" });
  });
  function dismiss() {
    notice = "";
    focusLater("#workspace");
  }
  const treeOpen = $derived(treeChoice ?? width >= 760);
  function showTree(on: boolean) {
    treeChoice = on;
    focusLater(on ? "#hide-left" : "#show-left");
  }
  const tabTitle = (tab: View["tabs"][number]) => {
    const name = screenNames[tab.screen];
    return tab.label ? `${name}: ${tab.label}` : name;
  };
  const creating = $derived(draft?.note.kind === "create");
  // A note that is not saved yet has no place of its own.
  const trail = $derived(!view ? [] : creating ? [{ text: "Notes", to: null }, { text: "New note", to: null }] : crumbs(view));
  // A step of the location that leads back: a project to its Overview, a zone to its list.
  function way(to: NonNullable<Crumb["to"]>) {
    if ("zone" in to) {
      const zone = () => {
        call("vault_zone", { zone: to.zone });
        focusLater("#vault-list-title");
      };
      return (node: EventTarget) => {
        node.addEventListener("click", zone);
        return () => node.removeEventListener("click", zone);
      };
    }
    return opens(
      () => {
        call("open_project", { repo: to.repo, screen: "overview" });
        focusLater("#areas-title");
      },
      () => call("new_tab_at", { place: { kind: "project", repo: to.repo, screen: "overview" } }));
  }
  const sameHome = $derived(view && view.folder_origin !== "Default");
  // The core's own words and commands, shown as they came. A core that sends none (older
  // than the repair contract) leaves only the state label.
  const block = $derived(view && ready && !vault && view.repo ? warningBlock(view.status, view.map, screen === "overview" ? shownMap : view.map) : null);
  const copy = (text: string) =>
    navigator.clipboard.writeText(text).then(
      () => (problem = ""),
      () => (problem = "Copy failed. Select the command and copy it."),
    );
  const announcement = $derived.by(() => {
    if (!view) return "Starting";
    const status = view.status.state === "done" ? indexWords(view.status.index) : (words[view.status.state] ?? view.status.state);
    const code = screen === "changes" ? `Changes ${view.changes.state}. Test candidates ${view.checks.state}.` : screen !== "code" ? "" : view.detail.state !== "idle"
      ? `Definition ${view.detail.state === "done" ? (view.detail.data?.anchors?.[0]?.status ?? "") : view.detail.state}.`
      : view.search.state === "done" ? `${view.search.data?.total ?? 0} results.` : `Search ${view.search.state}.`;
    if (draft) return saving ? "Saving." : refused || (saved ? "Saved." : "");
    const old = view.last_map ? ` Overview: ${statusWords(view.map)}.` : "";
    if (vault) {
      const note = view.vault_note;
      if (view.vault_path) {
        return note.state === "done" ? "Note shown." : note.state === "failed" ? `${note.error}: ${note.message}` : `Note ${note.state}.`;
      }
      const list = view.vault_list;
      return list.state === "done" ? `${list.data.total} notes.`
        : list.state === "failed" ? `${list.error}: ${list.message}` : `Notes ${list.state}.`;
    }
    const found = !notes
      ? ""
      : view.note.state !== "idle"
      ? view.note.state === "done" ? "Note shown." : view.note.state === "failed" ? (noteError(view.note.error) ?? "Note failed.") : `Note ${view.note.state}.`
      : !view.note_query
      ? ""
      : view.notes.state === "done" ? (notesEmpty(view.notes.data, view.note_query) ?? `${view.notes.data.pagination.total} notes.`)
      : view.notes.state === "failed" ? (noteError(view.notes.error) ?? "Notes failed.") : `Notes ${view.notes.state}.`;
    return `Data folder ${view.folder.state}. ${view.repo ? `${view.repo}: ${status}.` : "No repository selected."}${old} ${code}${found}`;
  });
</script>

<svelte:window onkeydown={shortcut} onbeforeunload={(e) => unsaved && e.preventDefault()} bind:innerWidth={width} />

{#snippet command(text: string)}
  <p class="command">
    <code>{text}</code>
    <button onclick={() => copy(text)}>Copy PowerShell command</button>
  </p>
  {#if sameHome}
    <p class="muted">Run it with the same RILTRA_HOME: <span class="mono">{view!.folder_path}</span></p>
  {/if}
{/snippet}

{#snippet dataFolder(now: View, inDialog: boolean)}
  <section id="folder" aria-labelledby="folder-title" class:card={!inDialog}>
    <h2 id="folder-title">Riltra data folder</h2>
    <dl>
      <dt>Folder</dt><dd class="mono" id="folder-path">{now.folder_path}</dd>
      <dt>Source</dt><dd id="folder-origin">{now.folder_origin}</dd>
      <dt>Core</dt><dd>riltra {now.core_version}</dd>
    </dl>
    <div id="folder-state" role={inDialog ? "status" : undefined}>
      {#if now.folder.state === "queued" || now.folder.state === "checking"}
        <p>Checking folder…</p>
        <button id="cancel-folder" onclick={() => call("cancel", { target: "folder" })}>Cancel</button>
      {:else if now.folder.state === "unavailable"}
        <p class="err">Data folder unavailable: {now.folder.cause}</p>
      {:else if now.folder.state === "empty"}
        <p>No registered repositories</p>
        {@render command("riltra init --repo <path>")}
      {:else if now.folder.state === "failed"}
        <p class="err">{now.folder.error}: {now.folder.message}</p>
      {:else if now.folder.state === "cancelled"}
        <p class="warn">Folder check cancelled</p>
      {:else if now.folder.state === "timed-out"}
        <p class="warn">Folder check timed out</p>
      {:else}
        <p>{now.repos.length} registered repositories</p>
      {/if}
    </div>
    <button id="choose" onclick={() => call("choose_folder")}>Choose folder</button>
    <button id="use-default" onclick={() => call("use_default")}>Use default</button>
    <button id="retry" onclick={() => call("retry")}>Retry</button>
  </section>
{/snippet}

<!-- The map that is asked for and not there: alone, or beside the last one. -->
{#snippet mapState()}
  {#if view?.map.state === "failed"}
    <p id="map-state" class="err">{view.map.error}: {view.map.message}</p>
    <button onclick={() => call("reload")}>Retry</button>
  {:else if view}
    <p id="map-state">Overview: {words[view.map.state] ?? view.map.state}</p>
    {#if busy(view.map)}
      <button id="cancel-map" onclick={() => call("cancel", { target: "map" })}>Cancel</button>
    {:else}
      <button onclick={() => call("reload")}>Retry</button>
    {/if}
  {/if}
{/snippet}

<dialog bind:this={settingsDialog} id="settings-dialog" aria-labelledby="settings-title" onclose={() => (settings = false)}>
  {#if settings && view}
    <button id="close-settings" class="icon" title="Close (Esc)" aria-label="Close settings" onclick={() => settingsDialog?.close()}><Icon name="close" /></button>
    <h2 id="settings-title">Settings</h2>
    {@render dataFolder(view, true)}
    <button id="animation" role="switch" aria-checked={animate} onclick={setAnimation}>Animation</button>
    {#if problem}<p class="err" role="alert">{problem}</p>{/if}
  {/if}
</dialog>

<dialog bind:this={questionDialog} id="question" aria-labelledby="question-title"
  onclose={() => { if (!questionDialog?.open) question = null; }}>
  {#if question}
    <h3 id="question-title">{question.title}</h3>
    <p>{question.text}</p>
    <div class="actions end">
      <!-- svelte-ignore a11y_autofocus -->
      <button id="question-no" autofocus onclick={() => answer(false)}>{question.no}</button>
      <button id="question-yes" class="primary" onclick={() => answer(true)}>{question.yes}</button>
    </div>
  {/if}
</dialog>

<Palette bind:this={palette} canNotes={openable} canCode={!!view?.repo && ready}
  search={searchFromDialog} />

<nav class="rail" aria-label="Search and settings" data-tauri-drag-region>
  <button id="nav-search" title="Search (Ctrl+K or Ctrl+L)" aria-label="Search" disabled={!openable} onclick={() => palette?.open()}><Icon name="search" /></button>
  <button id="settings" class="rail-end" title="Settings" aria-label="Settings" aria-haspopup="dialog" aria-expanded={settings} disabled={!view} onclick={openSettings}><Icon name="settings" /></button>
</nav>

{#if view && openable && treeOpen}
  {#key view.folder_path}<Tree {view} {call} writing={creating} hide={() => showTree(false)} />{/key}
{/if}

<div class="content">
{#if view && openable}
  <div class="tabstrip" data-tauri-drag-region>
    {#if !treeOpen}<button id="show-left" class="icon" title="Show explorer" aria-label="Show explorer" onclick={() => showTree(true)}><Icon name="panel-left" /></button>{/if}
    <div class="tabs-open" role="tablist" aria-label="Open tabs">
    {#each view.tabs as tab, i}
      <span class="tabslot" class:active={i === view.active}>
        <button id={`wtab-${i}`} role="tab" aria-selected={i === view.active} title={tabTitle(tab)} onclick={() => call("tab_select", { index: i })}><Icon name={tab.screen} /><bdi>{creating && i === view.active ? "New note" : (tab.label ?? tabTitle(tab))}</bdi></button>
        {#if view.tabs.length > 1}
          <button id={`wtab-close-${i}`} class="icon" title="Close tab (Ctrl+W)" aria-label={`Close ${tabTitle(tab)}`} onclick={() => closeTab(i)}><Icon name="close" /></button>
        {/if}
      </span>
    {/each}
    </div>
    <button id="tab-new" class="icon" title="New tab (Ctrl+T)" aria-label="New tab" onclick={newTab}>+</button>
    <button id="toggle-details" class="icon grow-left" title="Show or hide details" aria-label="Show or hide details" aria-pressed={detailsOpen} disabled={!side.panels} onclick={() => side.set(!detailsOpen)}><Icon name="panel-right" /></button>
  </div>
{/if}

<header data-tauri-drag-region>
  <nav class="history" aria-label="Navigation history">
    <button id="history-back" class="icon" title="Back (Alt+Left)" aria-label="Back" disabled={!view?.can_go_back} onclick={() => call("back")}>←</button>
    <button id="history-forward" class="icon" title="Forward (Alt+Right)" aria-label="Forward" disabled={!view?.can_go_forward} onclick={() => call("forward")}>→</button>
  </nav>
  <span class="crumbs" data-tauri-drag-region title={trail.map((part) => part.text).join(" / ")}>
    {#each trail as part, i}
      {#if i}<span class="muted">/</span>{/if}
      {#if part.to}
        <button class="crumb" {@attach way(part.to)}><bdi>{part.text}</bdi></button>
      {:else}
        <bdi class:muted={i < trail.length - 1}>{part.text}</bdi>
      {/if}
    {/each}
  </span>
  <span id="index-status" data-tauri-drag-region>
    {#if view?.repo && !vault && !block?.index}
      Index:
      {statusWords(view.status)}
    {/if}
  </span>
  {#if view && busy(view.status)}<button id="cancel-status" onclick={() => call("cancel", { target: "status" })}>Cancel status</button>{/if}
  <button id="reload" disabled={!view?.repo && !vault} onclick={() => call("reload")}>Reload data</button>
</header>
<div class="win">
  <button id="win-minimize" title="Minimize" aria-label="Minimize" onclick={() => windowDo("minimize")}><Icon name="minimize" /></button>
  <button id="win-maximize" title="Maximize or restore" aria-label="Maximize or restore" onclick={() => windowDo("toggleMaximize")}><Icon name="maximize" /></button>
  <button id="win-close" title="Close" aria-label="Close" onclick={() => windowDo("close")}><Icon name="close" /></button>
</div>

<p class="visually-hidden" aria-live="polite">{announcement}</p>
{#if problem && !settings}<p class="strip err" role="alert">{problem}</p>{/if}
<!-- The status element stays: a live region that arrives with its text is often not read. -->
<div class="notice" class:strip={!!notice}>
  <span id="notice" role="status">{notice}</span>
  {#if notice}<button class="icon" title="Dismiss" aria-label="Dismiss" onclick={dismiss}><Icon name="close" /></button>{/if}
</div>

{#if view && !settings && folderCardShown(view)}
  {@render dataFolder(view, false)}
{/if}

<div class="tabarea" class:no-details={!detailsOpen} class:overlay={overlays(width)}>
{#if view && draft}
  <!-- Before any screen: text that is typed is never off the page without being asked about. -->
  <main id="workspace" tabindex="-1">
    <div class="vault"><section class="v-main" aria-label="Note editor">
      <Editor bind:draft {view} {refused} busy={saving || loading !== null} {saving} {save} {done} {loadCurrent} />
    </section></div>
  </main>
{:else if view && vault}
  <main id="workspace" tabindex="-1">
    {#key view.folder_path}<Vault {view} {call} {edit} {create} {move} />{/key}
  </main>
{:else if view && ready}
  {#if block}
    {@const action = block.proof?.action}
    {@const more = block.guide?.message || block.guide?.command || action?.reason || action?.command}
    {#snippet tokens()}
      {#if block.index}<strong>{block.index}</strong>{/if}
      {#if block.proof}<strong id={more ? undefined : "proof-strip"}>graph_proof: incompatible</strong>{/if}
    {/snippet}
    <div id="strip" class="strip warn">
      {#if more}
        <!-- Kept open or closed as the reader left it, until the project or the state changes. -->
        {#key `${view.repo} ${block.kind}`}
          <!-- Set once, not bound: each snapshot would write the default over the reader's choice. -->
          <details {@attach (node: HTMLDetailsElement) => { node.open = untrack(() => block.open); }}>
            <summary>{@render tokens()}</summary>
            {#if block.guide?.message}<p>{block.guide.message}</p>{/if}
            {#if block.guide?.command}{@render command(block.guide.command)}{/if}
            {#if block.proof}
              <div id="proof-strip">
                {#if action?.reason}<p>{action.reason}</p>{/if}
                {#if action?.command}{@render command(action.command)}{/if}
              </div>
            {/if}
          </details>
        {/key}
      {:else}
        {@render tokens()}
      {/if}
    </div>
  {/if}

  <main id="workspace" tabindex="-1">
    {#if !view.repo}
      <p>Choose a project on the left.</p>
    {:else}
      {#if screen === "code"}
        {#key view.repo}<Code {view} {call} {copy} openNote={openLinked} />{/key}
      {:else if screen === "changes"}
        {#key view.repo}<Changes {view} {call} {copy} open={openTouched} />{/key}
      {:else if screen === "knowledge"}
        {#key view.repo}<Knowledge {view} {call} {copy} {filters} {filter} {toDefinition} say={(message) => (problem = message)} />{/key}
      {:else if shownMap?.state === "done"}
        {#if listedMap(shownMap)}
          {#key view.repo}<Overview map={shownMap.data} list={shownMap.list} chosen={view.selected_area} depth={view.depth} bind:ui={graph} {call} asking={view.last_map ? mapState : undefined} still={!animate} />{/key}
        {:else}
          <p id="map-state">Map unavailable. {indexWords(shownMap.index)}</p>
        {/if}
      {:else}
        {@render mapState()}
      {/if}
    {/if}
  </main>
{/if}
</div>
</div>
