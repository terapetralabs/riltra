<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  import { tick, untrack } from "svelte";
  import Side from "./Side.svelte";
  import Waiting from "./Waiting.svelte";
  import { bindingOf, definitionPending, noteError, notesEmpty } from "./notes";
  import type { NoteFilters, View } from "./types";
  import { focusLater } from "./words";

  // One page of the backend's note search, in backend order, and the note opened from a row.
  // Note text is shown as text.
  let { view, call, copy, filters, filter, toDefinition, follow = false }: {
    view: View;
    call: (command: string, args?: Record<string, unknown>) => void;
    copy: (text: string) => void;
    filters: NoteFilters;
    filter: (change: Partial<NoteFilters>) => void;
    toDefinition: () => void;
    follow?: boolean;
  } = $props();

  const data = $derived(view.notes.state === "done" ? view.notes.data : null);
  const hits = $derived((data?.result.hits ?? []) as any[]);
  const empty = $derived(data && view.note_query ? notesEmpty(data, view.note_query) : null);
  const own = $derived(view.notes.state === "failed" ? noteError(view.notes.error) : null);
  const again = () => call("again", { target: "notes" });

  const note = $derived(view.note.state === "done" ? view.note.data.result : null);
  const noteOwn = $derived(view.note.state === "failed" ? noteError(view.note.error) : null);
  const binding = $derived(bindingOf(view.detail, view.note_binding));
  // A relation names the note on its other end.
  const sides = [
    { target: "outbound", label: "Outbound", end: "dst" },
    { target: "inbound", label: "Inbound", end: "src" },
  ] as const;
  const day = (seconds: number) => {
    const date = new Date(seconds * 1000);
    return Number.isNaN(date.getTime()) ? String(seconds) : date.toISOString().slice(0, 10);
  };
  const place = (e: any) => (e.byte_start == null ? e.path : `${e.path} bytes ${e.byte_start}–${e.byte_end}`);
  const at = (a: { path: string; line: number; col: number }) => `${a.path}:${a.line}:${a.col}`;

  // Below 760 px the note replaces the results; "Back to results" brings them back.
  let away = $state(untrack(() => follow));
  let chosen = $state<{ list: number; index: number } | null>(null);
  let lastMove = untrack(() => view.history_move);
  let lastLocation = untrack(() => view.location_generation);
  let pendingBack = $state<{ generation: number; selector: string; list: number | null } | null>(null);
  $effect(() => {
    const pending = pendingBack;
    if (!pending) return;
    if (view.location_generation !== pending.generation || view.screen !== "knowledge") {
      pendingBack = null;
    } else if (!view.history_inspector) {
      pendingBack = null;
      tick().then(() => {
        if (view.location_generation === pending.generation && view.screen === "knowledge" && !view.history_inspector) {
          const current = pending.list === null || (view.notes.state === "done" && view.notes.list === pending.list);
          const target = current ? document.querySelector<HTMLElement>(pending.selector) : null;
          (target ?? document.querySelector<HTMLElement>("#notes-title"))?.focus();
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
  const picked = (i: number) => view.notes.state === "done" && chosen?.list === view.notes.list && chosen.index === i;

  function open(from: "hits" | "outbound" | "inbound" | "superseded" | "current", list: number, index: number) {
    away = true;
    call("open_note", { from, list, index });
    focusLater("#note-title");
  }
  function pick(index: number) {
    if (view.notes.state !== "done") return;
    chosen = { list: view.notes.list, index };
    open("hits", view.notes.list, index);
  }
  function more() {
    if (view.notes.state !== "done") return;
    call("more_notes", { list: view.notes.list });
    // The button goes while the page loads; the heading stays.
    focusLater("#notes-title");
  }
  function back() {
    away = false;
    // The note may not come from the list shown.
    const row = view.notes.state === "done" && chosen?.list === view.notes.list ? chosen.index : null;
    pendingBack = { generation: view.location_generation, selector: row == null ? "#notes-title" : `#note-hit-${row}`, list: row == null ? null : chosen?.list ?? null };
    call("show_results", { screen: "knowledge", generation: view.location_generation });
  }
</script>

<!-- Shown in the panel, and in the middle when the panel is closed. -->
{#snippet freshness(id?: string, middle = false)}
  <ul {id} class={["muted", middle && "when-closed"]}>
    {#each note.evidence as e}
      <li><bdi class="mono path">{e.path}</bdi> · {e.freshness.status} {e.freshness.reason ?? ""}</li>
    {/each}
    {#if binding}<li>binding {binding.freshness} {binding.freshness_reason ?? ""}</li>{/if}
  </ul>
{/snippet}

<!-- Without a note there is nothing to give way to. -->
<div class="code cols" class:away={away && view.note.state !== "idle"}>
  <section class="results col" aria-labelledby="notes-title">
    <h2 id="notes-title" tabindex="-1">Project records</h2>
    <fieldset class="filters">
      <legend class="visually-hidden">Filters</legend>
      <label>
        Kind
        <select
          id="filter-kind"
          value={filters.kind ?? ""}
          onchange={(e) => filter({ kind: (e.currentTarget.value || null) as NoteFilters["kind"] })}
        >
          <option value="">all</option>
          <option value="decision">decision</option>
          <option value="constraint">constraint</option>
          <option value="benchmark">benchmark</option>
        </select>
      </label>
      {#each ["archived", "superseded", "retracted"] as const as status}
        <label>
          <input
            id={`filter-${status}`}
            type="checkbox"
            checked={filters[status]}
            onchange={(e) => filter({ [status]: e.currentTarget.checked })}
          />
          {status}
        </label>
      {/each}
    </fieldset>

    {#if !view.note_query}
      <p id="notes-state" class="muted">Search notes by text or evidence path.</p>
    {:else if own}
      <p id="notes-state" class="warn">{own}</p>
      <button onclick={again}>{view.notes.state === "failed" && view.notes.error === "conflict" ? "Reload" : "Retry"}</button>
    {:else if view.notes.state !== "done"}
      <Waiting panel={view.notes} name="notes" label="Notes" {call} retry={again} />
    {:else if data}
      <p id="notes-state" class="muted">
        {data.pagination.total} for “<bdi class="path">{view.note_query.text}</bdi>” ({view.note_query.by})
        {#if empty}· {empty}{/if}
      </p>
      {#if !empty}
        <p class="muted">showing {data.pagination.offset + 1}–{data.pagination.offset + hits.length} of {data.pagination.total}</p>
      {/if}
      <ul>
        {#each hits as hit, i}
          <li class="hit">
            <button id={`note-hit-${i}`} class="row"aria-pressed={view.note.state !== "idle" && picked(i)} onclick={() => pick(i)}>
              <span><bdi>{hit.title}</bdi></span>
              <span class="muted">{hit.kind} · {hit.status} · revision {hit.revision}</span>
            </button>
          </li>
        {/each}
      </ul>
      {#if data.pagination.next_offset != null}
        <button id="next-page" onclick={more}>Next page</button>
      {/if}
    {/if}
  </section>

  {#if view.note.state !== "idle"}
    <section id="note-view" class="detail" aria-labelledby="note-title">
      <button id="back-notes" class="back" onclick={back}>Back to results</button>
      <!-- Kept in every state, so focus has a place while the note is on its way. -->
      <h2 id="note-title" tabindex="-1">{#if note}<bdi>{note.title}</bdi>{:else}Note{/if}</h2>

      {#if noteOwn}
        <p id="note-state" class="warn">{noteOwn}</p>
        <button onclick={() => call("again", { target: "note" })}>Retry</button>
      {:else if view.note.state !== "done"}
        <Waiting panel={view.note} name="note" label="Note" {call} retry={() => call("again", { target: "note" })} />
      {:else if note}
        <div class="body">
        <div class="d-main col middle">
        {#if note.retracted_reason != null || note.retracted_author != null}
          <dl class="warn">
            {#if note.retracted_reason != null}<dt>retracted_reason</dt><dd><bdi>{note.retracted_reason}</bdi></dd>{/if}
            {#if note.retracted_author != null}<dt>retracted_author</dt><dd><bdi>{note.retracted_author}</bdi></dd>{/if}
          </dl>
        {/if}
        <p>
          <button id="open-current" onclick={() => view.note.state === "done" && open("current", view.note.list, 0)}>Open current revision</button>
          {#if note.superseded_by}
            superseded by <span class="mono">{note.superseded_by.id}</span> revision {note.superseded_by.revision}
            <button id="open-superseded" onclick={() => view.note.state === "done" && open("superseded", view.note.list, 0)}>Open</button>
          {/if}
        </p>

        {@render freshness("note-freshness", true)}

        <div id="note-body" class="note-text" dir="auto">{note.body}</div>

        {#if note.measurement}
          <h3>Measurement</h3>
          <dl>
            <dt>method</dt><dd class="note-text">{note.measurement.method}</dd>
            <dt>environment</dt><dd class="note-text">{note.measurement.environment}</dd>
            <dt>sample_count</dt><dd>{note.measurement.sample_count}</dd>
          </dl>
          <!-- Metric names are authored: a list wraps them where a term column would not. -->
          <ul>
            {#each note.measurement.metrics as metric}
              <li class="edge"><bdi>{metric.name}</bdi>: {metric.value} <bdi>{metric.unit}</bdi></li>
            {/each}
          </ul>
        {/if}

        </div>

        <Side label="Details" tabs>
          {#snippet head()}{@render freshness()}{/snippet}
          {#snippet children(tab)}
            {#if tab === "connections"}
              <div id="note-binding">
                <h3>Code binding</h3>
                {#if binding}
                  <p>
                    <bdi class="mono path">{at(binding.anchor)}</bdi>
                    <button onclick={() => copy(at(binding.anchor))}>Copy anchor</button>
                  </p>
                  <p class="muted">
                    {binding.relation} · binding {binding.freshness} {binding.freshness_reason ?? ""}
                    · {binding.verification}{#if binding.retracted} · retracted{/if}
                  </p>
                  <button id="back-definition" onclick={toDefinition}>Back to definition</button>
                {:else if view.note_binding != null}
                  <!-- A definition still on its way says nothing about the binding yet. -->
                  {#if !definitionPending(view.detail)}
                    <p class="muted">Binding not in the definition shown. Open the note from the definition again.</p>
                  {/if}
                {:else}
                  <p class="muted">Code bindings of a note are not available from this core.</p>
                {/if}
              </div>

              <div id="note-relations">
                <h3>Relations</h3>
                {#each sides as { target, label, end }}
                  {@const panel = view[target]}
                  <h4>{label}</h4>
                  {#if panel.state !== "done"}
                    <Waiting {panel} name={target} {label} {call} retry={() => call("again", { target })} />
                  {:else}
                    {@const rows = panel.data.result.relations}
                    {#if panel.data.pagination.truncated}
                      <p class="muted">showing {rows.length} of {panel.data.pagination.total}</p>
                    {/if}
                    <ul>
                      {#each rows as relation, i}
                        <li class="edge">
                          {relation.kind} · <span class="mono">{relation[`${end}_id`]}</span> revision {relation[`${end}_revision`]}
                          {#if relation.confirm_state}· {relation.confirm_state}{/if}
                          {#if relation.retracted}· retracted{/if}
                          <div class="note-text muted" dir="auto">{relation.rationale}</div>
                          <button
                            aria-label={`Open ${relation[`${end}_id`]} revision ${relation[`${end}_revision`]}`}
                            onclick={() => open(target, panel.list, i)}
                          >Open</button>
                        </li>
                      {:else}
                        <li class="muted">No relations returned.</li>
                      {/each}
                    </ul>
                  {/if}
                {/each}
              </div>
            {:else}
              <dl id="note-meta">
                <dt>id</dt><dd class="mono">{note.id}</dd>
                <dt>revision</dt><dd>{note.revision}</dd>
                <dt>kind</dt><dd>{note.kind}</dd>
                <dt>status</dt><dd>{note.status}</dd>
                <dt>confirm_state</dt><dd>{note.confirm_state ?? "not reported"}</dd>
                <dt>verification</dt><dd>{note.verification}</dd>
                <dt>support</dt><dd>{note.support}</dd>
                <dt>author</dt><dd><bdi>{note.author}</bdi></dd>
                <dt>date</dt><dd>{day(note.created_unix)}</dd>
              </dl>

              <div id="note-evidence">
                <h3>Evidence</h3>
                <ul>
                  {#each note.evidence as e}
                    <li class="edge">
                      <bdi class="mono path">{e.path}</bdi>
                      <div class="muted">
                        {e.byte_start == null ? "whole file" : `bytes ${e.byte_start}–${e.byte_end}`}
                        · {e.freshness.status} {e.freshness.reason ?? ""}
                      </div>
                      <button aria-label={`Copy path ${place(e)}`} onclick={() => copy(place(e))}>Copy path</button>
                    </li>
                  {:else}
                    <li class="muted">No evidence on this revision.</li>
                  {/each}
                </ul>
              </div>
            {/if}
          {/snippet}
        </Side>
        </div>
      {/if}
    </section>
  {:else if hits.length}
    <section class="detail col middle"><p class="muted">Choose a note on the left.</p></section>
  {/if}
</div>
