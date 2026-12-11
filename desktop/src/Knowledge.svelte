<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  import Waiting from "./Waiting.svelte";
  import { noteError, notesEmpty } from "./notes";
  import type { NoteFilters, View } from "./types";

  // One page of the backend's note search, in backend order. Note text is shown as text.
  let { view, call, filters, filter }: {
    view: View;
    call: (command: string, args?: Record<string, unknown>) => void;
    filters: NoteFilters;
    filter: (change: Partial<NoteFilters>) => void;
  } = $props();

  const data = $derived(view.notes.state === "done" ? view.notes.data : null);
  const hits = $derived((data?.result.hits ?? []) as any[]);
  const empty = $derived(data && view.note_query ? notesEmpty(data, view.note_query) : null);
  const own = $derived(view.notes.state === "failed" ? noteError(view.notes.error) : null);
  const again = () => call("again", { target: "notes" });
</script>

<div class="code">
  <section class="results" aria-labelledby="notes-title">
    <h2 id="notes-title">Notes</h2>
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
        {data.pagination.total} for “<bdi>{view.note_query.text}</bdi>” ({view.note_query.by})
        {#if empty}· {empty}{/if}
      </p>
      {#if !empty}
        <p class="muted">showing {data.pagination.offset + 1}–{data.pagination.offset + hits.length} of {data.pagination.total}</p>
      {/if}
      <ul>
        {#each hits as hit, i}
          <li id={`note-hit-${i}`} class="edge">
            <bdi>{hit.title}</bdi>
            <div class="muted">{hit.kind} · {hit.status} · revision {hit.revision}</div>
          </li>
        {/each}
      </ul>
      {#if data.pagination.next_offset != null}
        <button id="next-page" onclick={() => view.notes.state === "done" && call("more_notes", { list: view.notes.list })}>Next page</button>
      {/if}
    {/if}
  </section>
</div>
