<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  import Icon from "./Icon.svelte";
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

  // Below 760 px the details start closed.
  let width = $state(1280);
  let rightChoice = $state<boolean | null>(null);
  const rightOpen = $derived(rightChoice ?? width >= 760);

  function open(from: "link" | "backlink", list: number, index: number, path = 0) {
    call("vault_open", { from, list, index, path });
    focusLater("#vault-note-title");
  }
  function toggle(on: boolean) {
    rightChoice = on;
    // The button pressed goes away with its panel; focus lands on its counterpart.
    focusLater(on ? "#hide-right" : "#show-right");
  }
  function escape(event: KeyboardEvent) {
    // A dialog closes itself on Escape: that key is not the note's.
    if (event.key === "Escape" && view.vault_path && !(event.target as Element).closest("dialog")) {
      event.preventDefault();
      toList();
    }
  }
</script>

<svelte:window bind:innerWidth={width} onkeydown={escape} />

<div class="vault no-left" class:no-right={!rightOpen}>
  <section class="v-main" aria-label="Note">
    {#if !rightOpen}
      <div class="v-bar">
        <button id="show-right" class="icon v-end" title="Show details" aria-label="Show details" onclick={() => toggle(true)}><Icon name="panel-right" /></button>
      </div>
    {/if}
    <div class="v-read">
      {#if missing}
        <Waiting panel={view.vault_status} name="vaultstatus" label="Notes" {call} />
      {:else if !view.vault_path}
        <p class="muted">Choose a note on the left.</p>
      {:else}
        <h2 id="vault-note-title" tabindex="-1">{#if note}<bdi>{note.title}</bdi>{:else}Note{/if}</h2>
        {#if note}
          <div id="vault-content" class="note-text" dir="auto">{note.content}</div>
        {:else}
          <Waiting panel={view.vault_note} name="vaultnote" label="Note" {call} retry={again("vaultnote")} />
        {/if}
      {/if}
    </div>
  </section>

  {#if rightOpen}
    <aside class="v-detail" aria-label="Details">
      <div class="v-bar">
        <h2>Details</h2>
        <button id="hide-right" class="icon v-end" title="Hide details panel" aria-label="Hide details panel" onclick={() => toggle(false)}><Icon name="panel-right" /></button>
      </div>
      {#if !view.vault_path}
        <p class="muted">Open a note to see its details.</p>
      {:else}
        {#if note}
          {#if alerts.length}
            <ul id="vault-warnings" class="v-warnings warn">
              {#each alerts as key}<li>{key}: <bdi>{shown(note[key])}</bdi></li>{/each}
            </ul>
          {/if}
          <dl class="v-facts">
            {#each main as key}
              <dt>{key}</dt><dd><bdi>{shown(note[key])}</bdi></dd>
            {/each}
          </dl>
        {/if}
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
        {#if note}
          <details>
            <summary>Technical details</summary>
            <dl class="v-facts">
              {#each fields(note, ["content", ...main, ...alerts]) as [key, value]}
                <dt>{key}</dt><dd><bdi>{shown(value)}</bdi></dd>
              {/each}
            </dl>
          </details>
        {/if}
      {/if}
    </aside>
  {/if}
</div>
