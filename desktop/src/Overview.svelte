<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  import type { Snippet } from "svelte";
  import Graph from "./Graph.svelte";
  import { model, type GraphUi } from "./graph";
  import { canOpen, opens } from "./nav";
  import Side from "./Side.svelte";
  import type { Area } from "./types";
  import { focusLater } from "./words";

  // One `riltra_project_map` payload: shown as it came, in backend order.
  let { map, list, chosen, depth, ui = $bindable(), call, asking, still }: {
    map: any;
    list: number;
    chosen: string | null;
    depth: number;
    ui: GraphUi;
    call: (command: string, args?: Record<string, unknown>) => void;
    /** Set while this map is the last one: how the new one is coming along. */
    asking?: Snippet;
    /** Animation is off: the graph stands still. */
    still: boolean;
  } = $props();
  const areas = $derived(map.areas as Area[]);
  const area = $derived(areas.find((a) => a.area === chosen) ?? null);
  const drawn = $derived(ui.view === "graph" && !area ? model(map, ui) : null);
  // The dot picked in the graph: the panel shows it, and the graph stays.
  const picked = $derived(
    drawn?.nodes.some((n) => n.id === ui.selected) ? (areas.find((a) => a.area === ui.selected) ?? null) : null,
  );
  const subject = $derived(area ?? picked);
  const links = $derived(
    (map.links as any[]).filter((l) => subject && (l.from === subject.area || l.to === subject.area)),
  );
  const nameMatches = $derived(
    (map.candidate_links as any[]).filter((l) => subject && (l.from === subject.area || l.to === subject.area)),
  );
  const incompatible = $derived(map.graph_proof === "incompatible");
  function choose(index: number) {
    call("select_area", { list, index });
    focusLater("#area-title");
  }
  const openArea = (index: number) => opens(() => choose(index),
    () => call("new_tab_at", { place: { kind: "area", list, index } }));
  // `index` counts the rows of the chosen area, as the adapter does.
  const definition = (from: "entries" | "hubs", index: number) => opens(
    () => {
      call("open", { from, list, index });
      focusLater("#detail-title");
    },
    () => call("new_tab_at", { place: { kind: "open", from, list, index } }));
  // What the report leaves out, in the core's own keys.
  const leftOut = $derived([
    map.omissions.length ? `omissions: ${map.omissions.length}` : "",
    map.completeness.proven_complete === false ? "proven_complete: false" : "",
  ].filter(Boolean).join(" · "));
  const n = (value: number | boolean | null) => (value === null ? "unavailable" : String(value));
</script>

{#snippet partial(middle = false)}
  {#if leftOut}<p class="warn" class:when-closed={middle}>{leftOut}</p>{/if}
{/snippet}

{#snippet title()}
  <div class="titlebar">
    <h2 id="areas-title" tabindex="-1">Overview</h2>
    {#if asking}<div class="asking">{@render asking()}</div>{/if}
    {@render views()}
  </div>
{/snippet}

{#snippet entry(e: Area["entry_points"][number])}
  <span>{e.name ?? ""} {e.path}{e.line === null ? "" : `:${e.line}`}</span><span class="muted">{e.basis}</span>
{/snippet}
{#snippet hub(h: Area["hubs"][number])}
  <span>{h.name ?? ""} {h.path}:{h.line}</span><span class="muted">{h.kind}, inbound_proven {h.inbound_proven}</span>
{/snippet}

{#snippet views()}
  <div class="tabs views" role="group" aria-label="Overview view">
    <button id="view-list" aria-pressed={ui.view === "list"} onclick={() => (ui.view = "list")}>List</button>
    <button id="view-graph" aria-pressed={ui.view === "graph"} onclick={() => (ui.view = "graph")}>Graph</button>
  </div>
{/snippet}

<div class="overview cols" class:recalled={ui.recalled}>
  {#if area}
    <section id="area-view" class="col middle" aria-label="Area">
      {@render partial(true)}
      {#if asking}<div class="asking">{@render asking()}</div>{/if}
      <h2 class="mono" id="area-title" tabindex="-1">{area.area}</h2>
      <p class="muted">{area.languages.join(", ")}</p>

      <h4>Entry points</h4>
      {#each area.entry_points as e, i}
        {#if canOpen(e)}
          <button id={`entry-${i}`} class="row mono" {@attach definition("entries", i)}>{@render entry(e)}</button>
        {:else}
          <div class="row mono">{@render entry(e)}</div>
        {/if}
      {:else}<p class="muted">None reported.</p>{/each}

      <h4>Hubs</h4>
      {#each area.hubs as h, i}
        {#if canOpen(h)}
          <button id={`hub-${i}`} class="row mono" {@attach definition("hubs", i)}>{@render hub(h)}</button>
        {:else}
          <div class="row mono">{@render hub(h)}</div>
        {/if}
      {:else}<p class="muted">None reported.</p>{/each}
    </section>
  {:else if drawn}
    <section aria-labelledby="areas-title" class="graph-page col middle">
      {@render title()}
      <Graph {map} {list} {drawn} {depth} bind:ui {call} {still} />
    </section>
  {:else}
    <section aria-labelledby="areas-title" class="areas results col middle">
      {@render title()}
      {@render partial(true)}
      <p class="muted">{map.grouping.note}</p>
      {#if areas.length === 0}
        <p>No areas in this report.</p>
      {/if}
      <ul>
        {#each areas as a, i (a.area)}
          <li>
            <button class="row" data-area={a.area} {@attach openArea(i)}>
              <span class="mono">{a.area}</span>
              <span class="muted">
                {a.files} files · {a.definitions} definitions
                {#if !incompatible}
                  · proven in {n(a.proven_in)} / out {n(a.proven_out)} · unresolved {n(a.unresolved_calls)}
                {/if}
              </span>
            </button>
          </li>
        {/each}
      </ul>
    </section>
  {/if}

  <Side label="Report" tabs={!!subject}>
    {#snippet head()}
      {@render partial()}
      {#if picked}
        <h3 class="mono">{picked.area}</h3>
        <p class="muted">{picked.languages.join(", ")}</p>
        {#if !incompatible}
          <dl>
            <dt>proven_in</dt><dd>{n(picked.proven_in)}</dd>
            <dt>proven_out</dt><dd>{n(picked.proven_out)}</dd>
            <dt>unresolved_calls</dt><dd>{n(picked.unresolved_calls)}</dd>
          </dl>
        {/if}
      {/if}
    {/snippet}
    {#snippet children(tab)}
      {#if subject && tab === "connections"}
        <h4>Proven relations</h4>
        {#if incompatible}
          <p class="muted">Withheld: graph_proof incompatible.</p>
        {:else}
          {#each links as l}
            <p class="mono">{l.from} → {l.to}<br /><span class="muted">{l.kind} × {l.count}</span></p>
          {:else}<p class="muted">No proven links for this area in this report.</p>{/each}

          <label><input type="checkbox" bind:checked={ui.candidates} /> Show name-match candidates</label>
          {#if ui.candidates}
            {#each nameMatches as l}
              <p class="mono">{l.from} → {l.to}<br /><span class="muted">{l.basis}, name_matches {l.name_matches}</span></p>
            {:else}<p class="muted">No candidates for this area.</p>{/each}
          {/if}
        {/if}
        {#if picked}
          <h4>Entry points</h4>
          {#each picked.entry_points as e}
            <div class="row mono">{@render entry(e)}</div>
          {:else}<p class="muted">None reported.</p>{/each}
          <h4>Hubs</h4>
          {#each picked.hubs as h}
            <div class="row mono">{@render hub(h)}</div>
          {:else}<p class="muted">None reported.</p>{/each}
        {/if}
      {:else}
        {#if map.omissions.length}
          <h3>Omissions</h3>
          <ul>
            {#each map.omissions as o}
              <li>{o.section}: {o.reason}, {o.omitted_count === null ? "Omitted count unavailable" : o.omitted_count}</li>
            {/each}
          </ul>
        {/if}
        <h4>Report</h4>
        <dl>
          <dt>snapshot</dt><dd>{map.snapshot.status} (id {n(map.snapshot.id)})</dd>
          <dt>graph_proof</dt><dd>{map.graph_proof ?? "unavailable"}</dd>
          <dt>edges read / total</dt><dd>{n(map.completeness.edges_read)} / {n(map.completeness.edges_total)}</dd>
          <dt>proven_total</dt><dd>{n(map.completeness.proven_total)}</dd>
          <dt>proven_complete</dt><dd>{n(map.completeness.proven_complete)}</dd>
        </dl>
        <p class="muted">{map.note}</p>
      {/if}
    {/snippet}
  </Side>
</div>
