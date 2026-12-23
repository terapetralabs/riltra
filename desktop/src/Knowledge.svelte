<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  import { untrack } from "svelte";
  import Side from "./Side.svelte";
  import Waiting from "./Waiting.svelte";
  import { opens } from "./nav";
  import { bindingOf, definitionPending, noteError, notesEmpty, searchRefusal } from "./notes";
  import type { NoteFilters, NoteQuery, Panel, View } from "./types";
  import { focusLater } from "./words";

  // One page of the backend's note search, in backend order, or the note opened from a row.
  // Note text is shown as text.
  let { view, call, copy, filters, filter, toDefinition, say }: {
    view: View;
    call: (command: string, args?: Record<string, unknown>) => void;
    copy: (text: string) => void;
    filters: NoteFilters;
    filter: (change: Partial<NoteFilters>) => void;
    toDefinition: () => void;
    say: (message: string) => void;
  } = $props();

  let text = $state("");
  let by = $state<NoteQuery["by"]>("text");
  // Read again on a move or a new request, not on every snapshot: what is typed stays.
  const asked = $derived(JSON.stringify([view.history_move, view.note_query?.text, view.note_query?.by]));
  $effect(() => {
    asked;
    untrack(() => {
      text = view.note_query?.text ?? "";
      by = view.note_query?.by ?? "text";
    });
  });
  const asPath = $derived(by === "path");

  function search(event: Event) {
    event.preventDefault();
    // The adapter drops a longer query without a word, and the box keeps its text when
    // the kind of search, with its other limit, is changed. So say it here and stay.
    const refusal = searchRefusal(text, by);
    if (refusal === null) call("search_notes", { query: { text, by, ...filters } });
    else if (refusal) say(refusal);
  }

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

  function open(from: "hits" | "outbound" | "inbound" | "superseded" | "current", list: number, index: number) {
    call("open_note", { from, list, index });
    focusLater("#note-title");
  }
  const record = (from: Parameters<typeof open>[0], panel: Panel, index: number) => opens(
    () => panel.state === "done" && open(from, panel.list, index),
    () => panel.state === "done" && call("new_tab_at", { place: { kind: "note", from, list: panel.list, index } }));
  function more() {
    if (view.notes.state !== "done") return;
    call("more_notes", { list: view.notes.list });
    // The button goes while the page loads; the heading stays.
    focusLater("#notes-title");
  }
</script>

<!-- Shown in the panel, and in the middle when the panel is closed. -->
{#snippet freshness(id?: string, middle = false)}
  <ul {id} class="muted" class:when-closed={middle}>
    {#each note.evidence as e}
      <li><bdi class="mono path">{e.path}</bdi> · {e.freshness.status} {e.freshness.reason ?? ""}</li>
    {/each}
    {#if binding}<li>binding {binding.freshness} {binding.freshness_reason ?? ""}</li>{/if}
  </ul>
{/snippet}

<div class="code cols">
{#if view.note.state === "idle"}
  <section class="results col middle" aria-labelledby="notes-title">
    <h2 id="notes-title" tabindex="-1">Project records</h2>
    <form role="search" class="records-search" onsubmit={search}>
      <input id="query" aria-label="Search notes" placeholder="Search notes"
        aria-describedby={asPath ? "query-hint" : undefined} maxlength={asPath ? 4096 : 200} bind:value={text} />
      <select id="query-mode" aria-label="Search by" bind:value={by}>
        <option value="text">Text</option>
        <option value="path">Path</option>
      </select>
      {#if asPath}<span id="query-hint" class="muted">Matched byte for byte</span>{/if}
    </form>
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
            <button id={`note-hit-${i}`} class="row" {@attach record("hits", view.notes, i)}>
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
{:else}
    <section id="note-view" class="col middle" aria-labelledby="note-title">
      <!-- Kept in every state, so focus has a place while the note is on its way. -->
      <h2 id="note-title" tabindex="-1">{#if note}<bdi>{note.title}</bdi>{:else}Note{/if}</h2>

      {#if noteOwn}
        <p id="note-state" class="warn">{noteOwn}</p>
        <button onclick={() => call("again", { target: "note" })}>Retry</button>
      {:else if view.note.state !== "done"}
        <Waiting panel={view.note} name="note" label="Note" {call} retry={() => call("again", { target: "note" })} />
      {:else if note}
        {#if note.retracted_reason != null || note.retracted_author != null}
          <dl class="warn">
            {#if note.retracted_reason != null}<dt>retracted_reason</dt><dd><bdi>{note.retracted_reason}</bdi></dd>{/if}
            {#if note.retracted_author != null}<dt>retracted_author</dt><dd><bdi>{note.retracted_author}</bdi></dd>{/if}
          </dl>
        {/if}
        <p>
          <button id="open-current" {@attach record("current", view.note, 0)}>Open current revision</button>
          {#if note.superseded_by}
            superseded by <span class="mono">{note.superseded_by.id}</span> revision {note.superseded_by.revision}
            <button id="open-superseded" {@attach record("superseded", view.note, 0)}>Open</button>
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
      {/if}
    </section>
    {#if note}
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
                <button id="back-definition" onclick={toDefinition}>Open definition</button>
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
                          {@attach record(target, panel, i)}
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
    {/if}
{/if}
</div>
