<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  import { tick } from "svelte";
  import type { Mode } from "./types";

  // Ctrl+K or Ctrl+L: one box for the searches. Enter answers here, Ctrl+Enter in a new tab.
  let { canNotes, canCode, search }: {
    canNotes: boolean;
    canCode: boolean;
    search: (text: string, mode: Mode | null, newTab: boolean) => void;
  } = $props();

  let dialog = $state<HTMLDialogElement>();
  let text = $state("");
  let kind = $state<"notes" | Mode>("notes");
  const usable = $derived(kind === "notes" ? canNotes : canCode);

  export async function open() {
    if (!dialog || dialog.open) return;
    if (kind === "notes" && !canNotes) kind = "name";
    else if (kind !== "notes" && !canCode) kind = "notes";
    text = "";
    dialog.showModal();
    await tick();
    dialog.querySelector("input")?.focus();
  }
  function go(newTab: boolean) {
    if (!usable || !text.trim()) return;
    dialog?.close();
    search(text, kind === "notes" ? null : kind, newTab);
  }
  function submit(event: Event) {
    event.preventDefault();
    go(false);
  }
  // Stopped here, so a browser that submits on Ctrl+Enter does not search twice.
  function keys(event: KeyboardEvent) {
    if (event.key !== "Enter" || !(event.ctrlKey || event.metaKey)) return;
    event.preventDefault();
    go(true);
  }
</script>

<dialog bind:this={dialog} id="palette" aria-label="Search">
  <form onsubmit={submit}>
    <select id="palette-kind" aria-label="Search in" bind:value={kind}>
      <option value="notes" disabled={!canNotes}>Notes</option>
      <option value="name" disabled={!canCode}>Code by name</option>
      <option value="words" disabled={!canCode}>Code by words</option>
    </select>
    <input id="palette-text" aria-label="Search text" placeholder="Search, Enter opens here, Ctrl+Enter in a new tab" maxlength="200" bind:value={text} onkeydown={keys} />
  </form>
</dialog>
