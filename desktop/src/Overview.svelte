<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  import { canOpen, opens } from "./nav";
  import Side from "./Side.svelte";
  import type { Area } from "./types";
  import { focusLater } from "./words";

  // One `riltra_project_map` payload: shown as it came, in backend order.
  let { map, list, chosen, call }: {
    map: any;
    list: number;
    chosen: string | null;
    call: (command: string, args?: Record<string, unknown>) => void;
  } = $props();
  let candidates = $state(false);
  const areas = $derived(map.areas as Area[]);
  const area = $derived(areas.find((a) => a.area === chosen) ?? null);
  const links = $derived(
    (map.links as any[]).filter((l) => area && (l.from === area.area || l.to === area.area)),
  );
  const nameMatches = $derived(
    (map.candidate_links as any[]).filter((l) => area && (l.from === area.area || l.to === area.area)),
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

{#snippet entry(e: Area["entry_points"][number])}
  <span>{e.name ?? ""} {e.path}{e.line === null ? "" : `:${e.line}`}</span><span class="muted">{e.basis}</span>
{/snippet}
{#snippet hub(h: Area["hubs"][number])}
  <span>{h.name ?? ""} {h.path}:{h.line}</span><span class="muted">{h.kind}, inbound_proven {h.inbound_proven}</span>
{/snippet}

<div class="overview cols">
  {#if area}
    <section id="area-view" class="col middle" aria-label="Area">
      {@render partial(true)}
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
  {:else}
    <section aria-labelledby="areas-title" class="areas results col middle">
      <h2 id="areas-title" tabindex="-1">Overview</h2>
      {@render partial(true)}
      <p class="muted">{map.grouping.note}</p>
      {#if incompatible}
        <p class="warn">graph_proof: incompatible. Relations are withheld.</p>
      {/if}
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

  <Side label="Report" tabs={!!area}>
    {#snippet head()}{@render partial()}{/snippet}
    {#snippet children(tab)}
      {#if area && tab === "connections"}
        <h4>Proven relations</h4>
        {#if incompatible}
          <p class="muted">Withheld: graph_proof incompatible.</p>
        {:else}
          {#each links as l}
            <p class="mono">{l.from} → {l.to}<br /><span class="muted">{l.kind} × {l.count}</span></p>
          {:else}<p class="muted">No proven links for this area in this report.</p>{/each}

          <label><input type="checkbox" bind:checked={candidates} /> Show name-match candidates</label>
          {#if candidates}
            {#each nameMatches as l}
              <p class="mono">{l.from} → {l.to}<br /><span class="muted">{l.basis}, name_matches {l.name_matches}</span></p>
            {:else}<p class="muted">No candidates for this area.</p>{/each}
          {/if}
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
