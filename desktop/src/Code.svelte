<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  import { tick, untrack } from "svelte";
  import Detail from "./Detail.svelte";
  import Waiting from "./Waiting.svelte";
  import type { View } from "./types";
  import { focusLater, indexWords } from "./words";

  // Search results and the definition picked from them. Every list is a backend payload in
  // backend order; a click names a row of it and nothing else.
  let { view, call, copy, openNote, follow = false }: {
    openNote: (index: number) => void;
    follow?: boolean;
    view: View;
    call: (command: string, args?: Record<string, unknown>) => void;
    copy: (text: string) => void;
  } = $props();

  let chosen = $state<{ list: number; index: number } | null>(null);
  // Below 1200 px the detail replaces the results; "Back to results" brings them back.
  let away = $state(untrack(() => follow));
  // A definition chosen elsewhere may still be on its way when this view opens.
  let expected = untrack(() => follow);
  let lastMove = untrack(() => view.history_move);
  let lastLocation = untrack(() => view.location_generation);
  let pendingBack = $state<{ generation: number; selector: string; list: number | null } | null>(null);
  $effect(() => {
    const pending = pendingBack;
    if (!pending) return;
    if (view.location_generation !== pending.generation || view.screen !== "code") {
      pendingBack = null;
    } else if (!view.history_inspector) {
      pendingBack = null;
      tick().then(() => {
        if (view.location_generation === pending.generation && view.screen === "code" && !view.history_inspector) {
          const current = pending.list === null || (view.search.state === "done" && view.search.list === pending.list);
          const target = current ? document.querySelector<HTMLElement>(pending.selector) : null;
          (target ?? document.querySelector<HTMLElement>("#results-title"))?.focus();
        }
      });
    }
  });
  $effect(() => {
    if (view.history_move !== lastMove) {
      lastMove = view.history_move;
      chosen = null;
    }
    if (view.location_generation !== lastLocation) {
      lastLocation = view.location_generation;
      away = view.history_inspector;
    }
  });
  $effect(() => {
    if (view.detail.state !== "idle") expected = false;
    else if (!expected) away = false;
  });

  // The core's own message and command for a refused search, shown as they came.
  const repair = $derived(view.search.state === "failed" && view.search.command ? view.search : null);
  const results = $derived(view.search.state === "done" ? view.search.data : null);
  const rows = $derived((results?.results ?? []) as any[]);
  const line = (row: any) => row.span?.start_line ?? row.line;
  // A words result has no column, so its anchor stops at the line.
  const anchorOf = (row: any) => `${row.path}:${line(row)}${row.span ? `:${row.span.start_col}` : ""}`;

  function pick(index: number) {
    if (view.search.state !== "done") return;
    chosen = { list: view.search.list, index };
    away = true;
    call("open", { from: "results", list: view.search.list, index });
    focusLater("#detail-title");
  }
  function back() {
    away = false;
    const row = view.search.state === "done" && chosen?.list === view.search.list ? chosen : null;
    pendingBack = { generation: view.location_generation, selector: row ? `#result-${row.index}` : "#results-title", list: row?.list ?? null };
    call("show_results", { screen: "code", generation: view.location_generation });
  }
</script>

<div class="code cols" class:away>
  <section id="results" class="results col" aria-labelledby="results-title">
    <h2 id="results-title" tabindex="-1">Results</h2>
    {#if !view.query}
      <p class="muted">Search a definition with the box above (Ctrl+K), then press Enter.</p>
    {:else if repair}
      <p id="search-state" class="warn">{repair.message}</p>
      <p class="command"><code>{repair.command}</code> <button onclick={() => copy(repair.command!)}>Copy command</button></p>
      {#if view.folder_origin !== "Default"}
        <p class="muted">Run it with the same RILTRA_HOME: <span class="mono">{view.folder_path}</span></p>
      {/if}
      <button onclick={() => call("reload")}>Retry</button>
    {:else if view.search.state !== "done"}
      <Waiting panel={view.search} name="search" label="Search" {call} />
    {:else if !results || view.search.index.kind === "no-index"}
      <p id="search-state">Search unavailable. {indexWords(view.search.index)}</p>
    {:else}
      <p id="search-state" class="muted">
        {results.total} for “{view.query.text}” ({view.query.mode}) · freshness: {results.freshness}
        {#if results.reasons?.length}({results.reasons.join(", ")}){/if}
        {#if results.truncated}· showing {rows.length}{/if}
      </p>
      {#if rows.length === 0}
        <p>
          No results.
          {#if results.empty}Searched {results.empty.searched}, match {results.empty.match}.{/if}
          {#if results.reason}Reason: {results.reason}.{/if}
        </p>
      {/if}
      <ul>
        {#each rows as row, i}
          <li class="hit">
            <button id={`result-${i}`} class="row" aria-pressed={view.detail.state !== "idle" && view.search.state === "done" && chosen?.list === view.search.list && i === chosen.index} onclick={() => pick(i)}>
              <span class="mono">{row.name}</span>
              <span class="muted">{row.kind} · <span class="mono">{row.path}:{line(row)}</span></span>
              {#if row.why}<span class="muted">matched: {row.why.join(", ")}</span>{/if}
            </button>
            <button id={`copy-${i}`} aria-label={`Copy anchor ${anchorOf(row)}`} onclick={() => copy(anchorOf(row))}>Copy anchor</button>
          </li>
        {/each}
      </ul>
    {/if}
  </section>

  {#if view.detail.state !== "idle"}
    <section class="detail" aria-labelledby="detail-title">
      <button id="back" class="back" onclick={back}>Back to results</button>
      <Detail {view} {call} {copy} {openNote} />
    </section>
  {:else if rows.length}
    <section class="detail col middle"><p class="muted">Choose a result on the left.</p></section>
  {/if}
</div>
