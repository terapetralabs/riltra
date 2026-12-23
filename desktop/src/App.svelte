<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  import { tick } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import Changes from "./Changes.svelte";
  import Code from "./Code.svelte";
  import Icon from "./Icon.svelte";
  import Knowledge from "./Knowledge.svelte";
  import { overlays, panelAfterMove, panelShown, projectChange, setPanel } from "./nav";
  import { noteError, notesEmpty } from "./notes";
  import Overview from "./Overview.svelte";
  import Palette from "./Palette.svelte";
  import { setSide, type SideTab } from "./Side.svelte";
  import Tree from "./Tree.svelte";
  import Vault from "./Vault.svelte";
  import type { NoteFilters, NoteQuery, View } from "./types";
  import { busy, focusLater, indexWords, listedMap, stateWords as words, statusWords } from "./words";

  // The window renders snapshots from the adapter and keeps no results of its own.
  let view = $state<View | null>(null);
  let settings = $state(false);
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
      return panelShown(this.open, width);
    },
    close: () => {
      side.open = setPanel(side.open, width, false);
      // The button pressed goes away with its panel.
      focusLater("#toggle-details");
    },
  });
  setSide(side);
  const detailsOpen = $derived(side.shown);
  let palette = $state<ReturnType<typeof Palette>>();
  // The window has no native title bar: the header is it, and these are its buttons.
  const windowDo = (action: "minimize" | "toggleMaximize" | "close") =>
    getCurrentWindow()[action]().catch((e) => (problem = String(e)));

  const show = (next: View | null) => {
    if (next && (!view || next.seq > view.seq)) {
      if (view && next.repo !== view.repo) notice = projectChange(view.repo, next.repo) ?? "";
      if (view && next.location_generation !== view.location_generation) side.open = panelAfterMove(side.open, width);
      view = next;
    }
  };
  const call = (name: string, args?: Record<string, unknown>) =>
    invoke(name, ["search", "search_notes", "changes"].includes(name) ? {
      ...args, sourceScreen: view?.screen, sourceRepo: view?.repo, sourceFolder: view?.folder_path, sourceGeneration: view?.navigation_generation,
    } : args).then(
      () => (problem = ""),
      (e) => (problem = String(e)),
    );
  listen<View>("view", (e) => show(e.payload)).then(async () => show(await invoke<View | null>("view")));
  listen<string>("problem", (e) => (problem = e.payload));

  const screen = $derived(view?.screen ?? "overview");
  let text = $state("");
  let mode = $state<"name" | "words">("name");
  // The Knowledge view has its own choice, so the others keep theirs.
  let by = $state<NoteQuery["by"]>("text");
  let filters = $state<NoteFilters>({ kind: null, archived: false, superseded: false, retracted: false });
  let lastHistoryMove = 0;
  let lastScreen: View["screen"] | null = null;
  $effect(() => {
    if (view && (view.history_move !== lastHistoryMove || view.screen !== lastScreen)) {
      lastScreen = view.screen;
      if (view.screen === "knowledge" && view.note_query) {
        text = view.note_query.text;
        by = view.note_query.by;
        filters = { kind: view.note_query.kind, archived: view.note_query.archived,
          superseded: view.note_query.superseded, retracted: view.note_query.retracted };
      } else if (view.screen === "knowledge") {
        text = "";
        by = "text";
        filters = { kind: null, archived: false, superseded: false, retracted: false };
      } else if (view.screen === "vault") {
        text = view.vault_query.text ?? "";
      } else if (view.screen === "code" && view.query) {
        text = view.query.text;
        mode = view.query.mode;
      }
    }
    if (view && view.history_move !== lastHistoryMove) {
      lastHistoryMove = view.history_move;
      const move = view.history_move;
      const repository = view.repo;
      const folder = view.folder_path;
      tick().then(() => {
        if (view?.history_move === move && view.repo === repository && view.folder_path === folder) {
          // The heading of the page the place shows: its list, or the thing opened from it.
          const target = screen === "code" ? (view.history_inspector ? "#detail-title" : "#results-title")
            : screen === "knowledge" ? (view.history_inspector ? "#note-title" : "#notes-title")
            : screen === "changes" ? "#changes-title"
            : screen === "vault" ? (view.vault_path ? "#vault-note-title" : "#vault-list-title")
            : view.selected_area ? "#area-title" : "#areas-title";
          (document.querySelector<HTMLElement>(target) ?? document.querySelector<HTMLElement>("#workspace"))?.focus();
        }
      });
    }
  });
  const notes = $derived(screen === "knowledge");
  // A path is compared byte for byte: it is not trimmed and may be long.
  const asPath = $derived(notes && by === "path");

  // A changed filter repeats the search the backend holds, not what is being typed.
  function filter(change: Partial<NoteFilters>) {
    Object.assign(filters, change);
    if (view?.note_query) call("search_notes", { query: { ...view.note_query, ...filters } });
  }

  function search(event: Event) {
    event.preventDefault();
    if (!(view?.repo || vault) || (asPath ? text === "" : !text.trim())) return;
    // The adapter drops a longer query without a word, and the box keeps its text across
    // views with other limits. So say it here and stay.
    if (asPath ? new TextEncoder().encode(text).length > 4096 : [...text.trim()].length > 200) {
      problem = asPath ? "Path is longer than 4096 bytes." : "Search text is longer than 200 characters.";
      return;
    }
    if (vault) {
      call("vault_search", { text });
      return;
    }
    if (notes) {
      call("search_notes", { query: { text, by, ...filters } });
      return;
    }
    call("search", { text, mode });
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
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
      event.preventDefault();
      palette?.open();
      return;
    }
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "l") {
      event.preventDefault();
      document.querySelector<HTMLInputElement>("#query")?.select();
      focusLater("#query");
    }
  }

  const ready = $derived(view?.folder.state === "ready");
  // The vault is global: it needs a readable data folder, not a repository.
  const openable = $derived(view?.folder.state === "ready" || view?.folder.state === "empty");
  const vault = $derived(screen === "vault" && openable);
  const views = [["overview", "Overview"], ["changes", "Changes"], ["code", "Code"], ["knowledge", "Project records"], ["vault", "Notes"]] as const;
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
    const name = views.find(([id]) => id === tab.screen)?.[1] ?? tab.screen;
    return tab.label ? `${name}: ${tab.label}` : name;
  };
  // Where the tab is: a note by its folders, anything else by its screen and label.
  const crumbs = $derived.by(() => {
    if (!view) return [];
    if (screen === "vault" && view.vault_path) return view.vault_path.replace(/\.md$/, "").split("/");
    const tab = view.tabs[view.active];
    const name = views.find(([id]) => id === screen)?.[1] ?? screen;
    return tab?.label ? [name, tab.label] : [name];
  });
  const sameHome = $derived(view && view.folder_origin !== "Default");
  const strip = $derived(
    view?.status.state === "done" && view.status.index.kind !== "fresh" ? view.status.index : null,
  );
  // The core's own words and command for the index state, shown as they came. A core that
  // sends none (older than the repair contract) leaves only the state label above.
  const guide = $derived(
    view?.status.state === "done" ? (view.status.repair ?? (view.map.state === "done" ? view.map.repair : null)) : null,
  );
  const proof = $derived.by(() => {
    const actions = view?.map.state === "done" ? ((view.map.data?.next_actions ?? []) as any[]) : [];
    return actions.find((a) => a.condition === "graph_proof_incompatible");
  });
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
    return `Data folder ${view.folder.state}. ${view.repo ? `${view.repo}: ${status}.` : "No repository selected."} ${code}${found}`;
  });
</script>

<svelte:window onkeydown={shortcut} bind:innerWidth={width} />

{#snippet command(text: string)}
  <p class="command">
    <code>{text}</code>
    <button onclick={() => copy(text)}>Copy PowerShell command</button>
  </p>
  {#if sameHome}
    <p class="muted">Run it with the same RILTRA_HOME: <span class="mono">{view!.folder_path}</span></p>
  {/if}
{/snippet}

<Palette bind:this={palette} canNotes={openable} canCode={!!view?.repo && ready}
  search={(text, mode) => call("tab_search", { text, mode, newTab: true })} />

<nav class="rail" aria-label="Search and settings" data-tauri-drag-region>
  <button id="nav-search" title="Search (Ctrl+K)" aria-label="Search" disabled={!openable} onclick={() => palette?.open()}><Icon name="search" /></button>
  <button id="settings" class="rail-end" title="Settings" aria-label="Settings" aria-expanded={settings} onclick={() => (settings = !settings)}><Icon name="settings" /></button>
</nav>

{#if view && openable && treeOpen}
  {#key view.folder_path}<Tree {view} {call} clearSearch={() => (text = "")} hide={() => showTree(false)} />{/key}
{/if}

<div class="content">
{#if view && openable}
  <div class="tabstrip" data-tauri-drag-region>
    {#if !treeOpen}<button id="show-left" class="icon" title="Show explorer" aria-label="Show explorer" onclick={() => showTree(true)}><Icon name="panel-left" /></button>{/if}
    <div class="tabs-open" role="tablist" aria-label="Open tabs">
    {#each view.tabs as tab, i}
      <span class="tabslot" class:active={i === view.active}>
        <button id={`wtab-${i}`} role="tab" aria-selected={i === view.active} title={tabTitle(tab)} onclick={() => call("tab_select", { index: i })}><Icon name={tab.screen} /><bdi>{tab.label ?? tabTitle(tab)}</bdi></button>
        {#if view.tabs.length > 1}
          <button id={`wtab-close-${i}`} class="icon" title="Close tab (Ctrl+W)" aria-label={`Close ${tabTitle(tab)}`} onclick={() => closeTab(i)}><Icon name="close" /></button>
        {/if}
      </span>
    {/each}
    </div>
    <button id="tab-new" class="icon" title="New tab (Ctrl+T)" aria-label="New tab" onclick={newTab}>+</button>
    <button id="toggle-details" class="icon grow-left" title="Show or hide details" aria-label="Show or hide details" aria-pressed={detailsOpen} disabled={!side.panels} onclick={() => (side.open = setPanel(side.open, width, !detailsOpen))}><Icon name="panel-right" /></button>
  </div>
{/if}

<header data-tauri-drag-region>
  <nav class="history" aria-label="Navigation history">
    <button id="history-back" class="icon" title="Back (Alt+Left)" aria-label="Back" disabled={!view?.can_go_back} onclick={() => call("back")}>←</button>
    <button id="history-forward" class="icon" title="Forward (Alt+Right)" aria-label="Forward" disabled={!view?.can_go_forward} onclick={() => call("forward")}>→</button>
  </nav>
  <span class="crumbs" data-tauri-drag-region title={crumbs.join(" / ")}>
    {#each crumbs as part, i}{#if i}<span class="muted">/</span>{/if}<bdi class:muted={i < crumbs.length - 1}>{part}</bdi>{/each}
  </span>
  <form role="search" onsubmit={search}>
    <input
      id="query"
      aria-label={vault ? "Search vault (Ctrl+L)" : notes ? "Search notes (Ctrl+L)" : "Search definitions (Ctrl+L)"}
      aria-describedby={asPath ? "query-hint" : undefined}
      placeholder={vault ? "Search vault (Ctrl+L)" : "Search (Ctrl+L)"}
      maxlength={asPath ? 4096 : 200}
      disabled={!view?.repo && !vault}
      bind:value={text}
    />
    {#if vault}
      <span class="visually-hidden">Searches the whole vault</span>
    {:else if notes}
      <select id="query-mode" aria-label="Search by" disabled={!view?.repo} bind:value={by}>
        <option value="text">Text</option>
        <option value="path">Path</option>
      </select>
    {:else}
      <select id="query-mode" aria-label="Search by" disabled={!view?.repo} bind:value={mode}>
        <option value="name">Name</option>
        <option value="words">Words</option>
      </select>
    {/if}
    {#if asPath}<span id="query-hint" class="muted">Matched byte for byte</span>{/if}
  </form>
  <span id="index-status" data-tauri-drag-region>
    {#if view?.repo && !vault}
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
{#if problem}<p class="strip err" role="alert">{problem}</p>{/if}
<!-- The status element stays: a live region that arrives with its text is often not read. -->
<div class="notice" class:strip={!!notice}>
  <span id="notice" role="status">{notice}</span>
  {#if notice}<button class="icon" title="Dismiss" aria-label="Dismiss" onclick={dismiss}><Icon name="close" /></button>{/if}
</div>

{#if view && (settings || (!ready && !vault))}
  <section id="folder" aria-labelledby="folder-title" class="card">
    <h2 id="folder-title">Riltra data folder</h2>
    <dl>
      <dt>Folder</dt><dd class="mono" id="folder-path">{view.folder_path}</dd>
      <dt>Source</dt><dd id="folder-origin">{view.folder_origin}</dd>
      <dt>Core</dt><dd>riltra {view.core_version}</dd>
    </dl>
    <div id="folder-state">
      {#if view.folder.state === "queued" || view.folder.state === "checking"}
        <p>Checking folder…</p>
        <button id="cancel-folder" onclick={() => call("cancel", { target: "folder" })}>Cancel</button>
      {:else if view.folder.state === "unavailable"}
        <p class="err">Data folder unavailable: {view.folder.cause}</p>
      {:else if view.folder.state === "empty"}
        <p>No registered repositories</p>
        {@render command("riltra init --repo <path>")}
      {:else if view.folder.state === "failed"}
        <p class="err">{view.folder.error}: {view.folder.message}</p>
      {:else if view.folder.state === "cancelled"}
        <p class="warn">Folder check cancelled</p>
      {:else if view.folder.state === "timed-out"}
        <p class="warn">Folder check timed out</p>
      {:else}
        <p>{view.repos.length} registered repositories</p>
      {/if}
    </div>
    <button id="choose" onclick={() => call("choose_folder")}>Choose folder</button>
    <button id="use-default" onclick={() => call("use_default")}>Use default</button>
    <button id="retry" onclick={() => call("retry")}>Retry</button>
  </section>
{/if}

<div class="tabarea" class:no-details={!detailsOpen} class:overlay={overlays(width)}>
{#if view && vault}
  <main id="workspace" tabindex="-1">
    {#key view.folder_path}<Vault {view} {call} />{/key}
  </main>
{:else if view && ready}
  {#if strip && view.repo}
    <div id="strip" class="strip warn">
      <strong>{indexWords(strip)}</strong>
      {#if guide?.message}<p>{guide.message}</p>{/if}
      {#if guide?.command}{@render command(guide.command)}{/if}
    </div>
  {/if}

  {#if view.repo && view.map.state === "done" && view.map.data?.graph_proof === "incompatible"}
    <div id="proof-strip" class="strip warn">
      <strong>graph_proof: incompatible</strong>
      {#if proof?.reason}<p>{proof.reason}</p>{/if}
      {#if proof?.command}{@render command(proof.command)}{/if}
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
        {#key view.repo}<Knowledge {view} {call} {copy} {filters} {filter} {toDefinition} />{/key}
      {:else if view.map.state === "done"}
        {#if listedMap(view.map)}
          {#key view.repo}<Overview map={view.map.data} list={view.map.list} chosen={view.selected_area} {call} />{/key}
        {:else}
          <p id="map-state">Map unavailable. {indexWords(view.map.index)}</p>
        {/if}
      {:else if view.map.state === "failed"}
        <p id="map-state" class="err">{view.map.error}: {view.map.message}</p>
        <button onclick={() => call("reload")}>Retry</button>
      {:else}
        <p id="map-state">Overview: {words[view.map.state] ?? view.map.state}</p>
        {#if busy(view.map)}
          <button id="cancel-map" onclick={() => call("cancel", { target: "map" })}>Cancel</button>
        {:else}
          <button onclick={() => call("reload")}>Retry</button>
        {/if}
      {/if}
    {/if}
  </main>
{/if}
</div>
</div>
