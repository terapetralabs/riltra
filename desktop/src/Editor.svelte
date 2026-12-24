<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  import { dirty, type Draft } from "./edit";
  import type { View } from "./types";

  // The note's text as it is in the file. Nothing is checked here: a refusal is the core's.
  let { draft = $bindable(), view, refused, busy, saving, save, done, loadCurrent }: {
    draft: Draft;
    view: View;
    refused: string;
    /** A save or a reload is on its way: the text is not changed under it. */
    busy: boolean;
    saving: boolean;
    save: () => void;
    done: () => void;
    loadCurrent: () => void;
  } = $props();

  // The title last read stays while the note is read again after a save.
  let known = "";
  const title = $derived.by(() => {
    if (draft.note.kind === "create") return "New note";
    const read = view.vault_note.state === "done" ? view.vault_note.data : null;
    if (read?.path === draft.note.path) known = read.title;
    return known || draft.note.path;
  });
</script>

<div class="v-read editing">
  <h2 id="editor-title"><bdi>{title}</bdi></h2>
  {#if draft.note.kind === "create"}
    <div class="fields">
      <label>Name <input id="note-name" bind:value={draft.note.name} maxlength="200" placeholder="release-checklist" readonly={busy} /></label>
      <label>Zone <select id="note-zone" bind:value={draft.note.zone} disabled={busy}>
        {#each ["Scratch", "Workspace", "Wiki"] as zone}<option>{zone}</option>{/each}
      </select></label>
    </div>
  {/if}
  <div class="actions">
    <button id="note-save" class="primary" title="Ctrl+S" disabled={!dirty(draft) || busy} onclick={save}>Save</button>
    <button id="note-done" onclick={done}>Done</button>
    {#if dirty(draft)}<span id="note-unsaved" class="warn">● Unsaved changes</span>{/if}
    {#if saving}<span class="muted">Saving…</span>{/if}
  </div>
  {#if refused}
    <div id="note-refused" class="refusal err" role="alert">
      {refused}
      {#if draft.note.kind === "update"}
        <div class="actions"><button id="note-load" disabled={busy} onclick={loadCurrent}>Load current version</button></div>
      {/if}
    </div>
  {/if}
  <textarea id="note-text" aria-label="Note text" spellcheck="false" dir="auto" bind:value={draft.text} readonly={busy}></textarea>
</div>
