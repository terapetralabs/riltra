<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  import Side from "./Side.svelte";
  import Waiting from "./Waiting.svelte";
  import type { Panel, View } from "./types";
  import { focusLater } from "./words";

  // The note being read and what the core says about it; the explorer lists the notes.
  // Read only. Note text is shown as text, and every value is the core's own.
  let { view, call, toList }: {
    view: View;
    call: (command: string, args?: Record<string, unknown>) => void;
    /** Back to the row the note was opened from. */
    toList: () => void;
  } = $props();

  const of = (p: Panel) => (p.state === "done" ? (p.data as any) : null);
  const note = $derived(of(view.vault_note));
  const links = $derived(of(view.vault_links));
  const missing = $derived(view.vault_status.state === "failed" && view.vault_status.error === "vault_missing");

  const shown = (v: unknown) => (Array.isArray(v) ? (v.length ? v.join(", ") : "[]") : String(v));
  const fields = (data: any, skip: string[] = []) => Object.entries(data).filter(([key]) => !skip.includes(key));
  const again = (target: string) => () => call("again", { target });
  // The note keys shown first; the rest is folded away. A warning is never folded.
  const main = ["zone", "projects", "origin"];
  const warnings = ["changed_outside", "moved_outside", "origin_mismatch", "truncated", "props_readable", "duplicate_keys"];
  const raised = (key: string, value: unknown) =>
    key === "props_readable" ? value === false : Array.isArray(value) ? value.length > 0 : value === true;
  const alerts = $derived(note ? warnings.filter((key) => raised(key, note[key])) : []);

  function open(from: "link" | "backlink", list: number, index: number, path = 0) {
    call("vault_open", { from, list, index, path });
    focusLater("#vault-note-title");
  }
  function escape(event: KeyboardEvent) {
    // A dialog closes itself on Escape: that key is not the note's.
    if (event.key === "Escape" && view.vault_path && !(event.target as Element).closest("dialog")) {
      event.preventDefault();
      toList();
    }
  }
</script>

<svelte:window onkeydown={escape} />

<!-- Shown in the panel, and in the middle when the panel is closed. -->
{#snippet raisedList(id?: string, middle = false)}
  {#if alerts.length}
    <ul {id} class={["v-warnings warn", middle && "when-closed"]}>
      {#each alerts as key}<li>{key}: <bdi>{shown(note[key])}</bdi></li>{/each}
    </ul>
  {/if}
{/snippet}

<div class="vault">
  <section class="v-main" aria-label="Note">
    <div class="v-read">
      {#if missing}
        <Waiting panel={view.vault_status} name="vaultstatus" label="Notes" {call} />
      {:else if !view.vault_path}
        <p class="muted">Choose a note on the left.</p>
      {:else}
        <h2 id="vault-note-title" tabindex="-1">{#if note}<bdi>{note.title}</bdi>{:else}Note{/if}</h2>
        {#if note}
          {@render raisedList(undefined, true)}
          <div id="vault-content" class="note-text" dir="auto">{note.content}</div>
        {:else}
          <Waiting panel={view.vault_note} name="vaultnote" label="Note" {call} retry={again("vaultnote")} />
        {/if}
      {/if}
    </div>
  </section>

  <Side extra="v-detail" label="Details" tabs={!!view.vault_path}>
    {#snippet head()}{@render raisedList("vault-warnings")}{/snippet}
    {#snippet children(tab)}
      {#if !view.vault_path}
        <p class="muted">Open a note to see its details.</p>
      {:else if tab === "connections"}
        {#if links}
          <h3>Links</h3>
          <ul>
            {#each links.links as link, i}
              <li class="edge">
                <bdi>{link.target}</bdi> <span class="muted">{link.status}</span>
                {#each link.paths as path, p}
                  <button class="v-item" onclick={() => view.vault_links.state === "done" && open("link", view.vault_links.list, i, p)}><bdi>{path}</bdi></button>
                {/each}
              </li>
            {:else}
              <li class="muted">No links returned.</li>
            {/each}
          </ul>
          <h3>Backlinks</h3>
          <ul>
            {#each links.backlinks as path, i}
              <li><button class="v-item" onclick={() => view.vault_links.state === "done" && open("backlink", view.vault_links.list, i)}><bdi>{path}</bdi></button></li>
            {:else}
              <li class="muted">No backlinks returned.</li>
            {/each}
          </ul>
          <p class="muted">complete: {links.complete} · omitted: {links.omitted}</p>
        {:else}
          <Waiting panel={view.vault_links} name="vaultlinks" label="Links" {call} retry={again("vaultlinks")} />
        {/if}
      {:else if note}
        <dl class="v-facts">
          {#each main as key}
            <dt>{key}</dt><dd><bdi>{shown(note[key])}</bdi></dd>
          {/each}
        </dl>
        <details>
          <summary>Technical details</summary>
          <dl class="v-facts">
            {#each fields(note, ["content", ...main, ...alerts]) as [key, value]}
              <dt>{key}</dt><dd><bdi>{shown(value)}</bdi></dd>
            {/each}
          </dl>
        </details>
      {/if}
    {/snippet}
  </Side>
</div>
