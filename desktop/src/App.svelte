<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import Overview from "./Overview.svelte";
  import type { IndexState, Panel, View } from "./types";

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

  const words: Record<string, string> = {
    queued: "Queued",
    loading: "Loading",
    cancelled: "Cancelled",
    "timed-out": "Timed out",
  };
  const busy = (p: Panel) => p.state === "loading" || p.state === "queued";

  function indexWords(index: IndexState): string {
    switch (index.kind) {
      case "fresh": return "fresh";
      case "stale": return `stale: ${index.reasons.join(", ")}`;
      case "no-index": return "No index for this repository";
      case "schema-older": return "Index schema is older than this viewer";
      case "schema-newer": return "Index schema is newer than this viewer";
      case "unknown": return `${index.status} (unknown to this viewer): ${index.reasons.join(", ")}`;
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
    return `Data folder ${view.folder.state}. ${view.repo ? `${view.repo}: ${status}` : "No repository selected"}`;
  });
</script>

{#snippet command(text: string)}
  <p class="command">
    <code>{text}</code>
    <button onclick={() => copy(text)}>Copy command</button>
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
      onchange={(e) => call("select", { name: e.currentTarget.value })}
    >
      <option value="" disabled>Choose…</option>
      {#each view?.repos ?? [] as r (r.name)}<option value={r.name}>{r.name}</option>{/each}
    </select>
  </label>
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
        {@render command(`riltra index --repo ${view.repo}`)}
      {/if}
    </div>
  {/if}

  <main>
    {#if !view.repo}
      <p>Choose a repository.</p>
    {:else}
      <p class="muted mono">{plain(repo?.root ?? "")}</p>
      {#if view.map.state === "done"}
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
