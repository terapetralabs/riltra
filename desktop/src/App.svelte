<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import Changes from "./Changes.svelte";
  import Code from "./Code.svelte";
  import { shellArg } from "./command";
  import Knowledge from "./Knowledge.svelte";
  import { noteError, notesEmpty } from "./notes";
  import Overview from "./Overview.svelte";
  import type { NoteFilters, NoteQuery, View } from "./types";
  import { busy, focusLater, indexWords, stateWords as words } from "./words";

  // The window renders snapshots from the adapter and keeps no results of its own.
  let view = $state<View | null>(null);
  let settings = $state(false);
  let problem = $state("");

  const show = (next: View | null) => {
    if (next && (!view || next.seq > view.seq)) view = next;
  };
  const call = (name: string, args?: Record<string, unknown>) =>
    invoke(name, args).then(
      () => (problem = ""),
      (e) => (problem = String(e)),
    );
  listen<View>("view", (e) => show(e.payload)).then(async () => show(await invoke<View | null>("view")));
  listen<string>("problem", (e) => (problem = e.payload));

  let screen = $state<"overview" | "changes" | "code" | "knowledge">("overview");
  // Set when a view is entered with something already chosen: a definition from Changes or
  // from a note, or a note from a definition.
  let follow = $state(false);
  let text = $state("");
  let mode = $state<"name" | "words">("name");
  // The Knowledge view has its own choice, so the others keep theirs.
  let by = $state<NoteQuery["by"]>("text");
  let filters = $state<NoteFilters>({ kind: null, archived: false, superseded: false, retracted: false });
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
    if (!view?.repo || (asPath ? text === "" : !text.trim())) return;
    // The adapter drops a longer query without a word, and the box keeps its text across
    // views with other limits. So say it here and stay.
    if (asPath ? new TextEncoder().encode(text).length > 4096 : [...text.trim()].length > 200) {
      problem = asPath ? "Path is longer than 4096 bytes." : "Search text is longer than 200 characters.";
      return;
    }
    if (notes) {
      call("search_notes", { query: { text, by, ...filters } });
      return;
    }
    follow = false;
    screen = "code";
    call("search", { text, mode });
  }
  function openTouched(list: number, index: number) {
    follow = true;
    call("open", { from: "changes", list, index });
    screen = "code";
    focusLater("#detail-title");
  }
  function openLinked(index: number) {
    if (view?.detail.state !== "done") return;
    follow = true;
    call("open_note", { from: "linked", list: view.detail.list, index });
    screen = "knowledge";
    focusLater("#note-title");
  }
  function toDefinition() {
    follow = true;
    screen = "code";
    focusLater("#detail-title");
  }
  function shortcut(event: KeyboardEvent) {
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
      event.preventDefault();
      document.querySelector<HTMLInputElement>("#query")?.select();
      focusLater("#query");
    }
  }

  const ready = $derived(view?.folder.state === "ready");
  const repo = $derived(view?.repos.find((r) => r.name === view?.repo));
  const plain = (path: string) => path.replace(/^\\\\\?\\/, "");
  const sameHome = $derived(view && view.folder_origin !== "Default");
  const strip = $derived(
    view?.status.state === "done" && view.status.index.kind !== "fresh" ? view.status.index : null,
  );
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

<svelte:window onkeydown={shortcut} />

{#snippet command(text: string)}
  <p class="command">
    <code>{text}</code>
    <button onclick={() => copy(text)}>Copy PowerShell command</button>
  </p>
  {#if sameHome}
    <p class="muted">Run it with the same RILTRA_HOME: <span class="mono">{view!.folder_path}</span></p>
  {/if}
{/snippet}

<header>
  <label>
    Repository
    <select
      id="repo"
      disabled={!ready}
      value={view?.repo ?? ""}
      onchange={(e) => { follow = false; call("select", { name: e.currentTarget.value }); }}
    >
      <option value="" disabled>Choose…</option>
      {#each view?.repos ?? [] as r (r.name)}<option value={r.name}>{r.name}</option>{/each}
    </select>
  </label>
  <nav aria-label="Views">
    <button id="nav-overview" aria-current={screen === "overview" ? "page" : undefined} onclick={() => (screen = "overview")}>Overview</button>
    <button id="nav-changes" aria-current={screen === "changes" ? "page" : undefined} onclick={() => (screen = "changes")}>Changes</button>
    <button id="nav-code" aria-current={screen === "code" ? "page" : undefined} onclick={() => { follow = false; screen = "code"; }}>Code</button>
    <button id="nav-knowledge" aria-current={screen === "knowledge" ? "page" : undefined} onclick={() => { follow = false; screen = "knowledge"; }}>Knowledge</button>
  </nav>
  <form role="search" onsubmit={search}>
    <input
      id="query"
      aria-label={notes ? "Search notes (Ctrl+K)" : "Search definitions (Ctrl+K)"}
      aria-describedby={asPath ? "query-hint" : undefined}
      placeholder="Search (Ctrl+K)"
      maxlength={asPath ? 4096 : 200}
      disabled={!view?.repo}
      bind:value={text}
    />
    {#if notes}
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
  <span id="index-status" class="grow">
    {#if view?.repo}
      Index:
      {view.status.state === "done"
        ? indexWords(view.status.index)
        : view.status.state === "failed" ? view.status.error : words[view.status.state]}
    {/if}
  </span>
  {#if view && busy(view.status)}<button id="cancel-status" onclick={() => call("cancel", { target: "status" })}>Cancel status</button>{/if}
  <button id="reload" disabled={!view?.repo} onclick={() => call("reload")}>Reload data</button>
  <button id="settings" aria-expanded={settings} onclick={() => (settings = !settings)}>Settings</button>
</header>

<p class="visually-hidden" aria-live="polite">{announcement}</p>
{#if problem}<p class="strip err" role="alert">{problem}</p>{/if}

{#if view && (settings || !ready)}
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

{#if view && ready}
  {#if strip && view.repo}
    <div id="strip" class="strip warn">
      <strong>{indexWords(strip)}</strong>
      {#if strip.kind === "schema-newer"}
        <p>Update the viewer. Do not reindex with this core.</p>
      {:else}
        {@render command(`riltra index --repo ${shellArg(view.repo)}`)}
      {/if}
    </div>
  {/if}

  {#if view.repo && view.map.state === "done" && view.map.data?.graph_proof === "incompatible"}
    <div id="proof-strip" class="strip warn">
      <strong>Relations are withheld: graph_proof incompatible</strong>
      <p>The relations stored in this index do not pass the core's graph proof check, so none are shown. A full reindex rebuilds them.</p>
      {@render command(`riltra index --full --repo ${shellArg(view.repo)}`)}
    </div>
  {/if}

  <main>
    {#if !view.repo}
      <p>Choose a repository.</p>
    {:else}
      <p class="muted mono">{plain(repo?.root ?? "")}</p>
      {#if screen === "code"}
        {#key view.repo}<Code {view} {call} {copy} {follow} openNote={openLinked} />{/key}
      {:else if screen === "changes"}
        {#key view.repo}<Changes {view} {call} {copy} open={openTouched} />{/key}
      {:else if screen === "knowledge"}
        {#key view.repo}<Knowledge {view} {call} {copy} {filters} {filter} {follow} {toDefinition} />{/key}
      {:else if view.map.state === "done"}
        {#if view.map.data && (view.map.index.kind === "fresh" || view.map.index.kind === "stale" || view.map.index.kind === "unknown")}
          {#key view.repo}<Overview map={view.map.data} />{/key}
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
