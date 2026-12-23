<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  import Detail from "./Detail.svelte";
  import { opens } from "./nav";
  import Waiting from "./Waiting.svelte";
  import type { View } from "./types";
  import { focusLater, indexWords } from "./words";

  // Search results, or the definition picked from them. Every list is a backend payload in
  // backend order; a click names a row of it and nothing else.
  let { view, call, copy, openNote }: {
    openNote: (index: number) => void;
    view: View;
    call: (command: string, args?: Record<string, unknown>) => void;
    copy: (text: string) => void;
  } = $props();

  // The core's own message and command for a refused search, shown as they came.
  const repair = $derived(view.search.state === "failed" && view.search.command ? view.search : null);
  const results = $derived(view.search.state === "done" ? view.search.data : null);
  const rows = $derived((results?.results ?? []) as any[]);
  const line = (row: any) => row.span?.start_line ?? row.line;
  // A words result has no column, so its anchor stops at the line.
  const anchorOf = (row: any) => `${row.path}:${line(row)}${row.span ? `:${row.span.start_col}` : ""}`;

  function pick(index: number) {
    if (view.search.state !== "done") return;
    call("open", { from: "results", list: view.search.list, index });
    focusLater("#detail-title");
  }
  const openRow = (index: number) => opens(() => pick(index), () => view.search.state === "done" &&
    call("new_tab_at", { place: { kind: "open", from: "results", list: view.search.list, index } }));
</script>

<div class="code cols">
  {#if view.detail.state !== "idle"}
    <Detail {view} {call} {copy} {openNote} />
  {:else}
    <section id="results" class="results col middle" aria-labelledby="results-title">
      <h2 id="results-title" tabindex="-1">Results</h2>
      {#if !view.query}
        <p class="muted">Search a definition with Ctrl+K or Ctrl+L, then press Enter.</p>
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
              <button id={`result-${i}`} class="row" {@attach openRow(i)}>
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
  {/if}
</div>
