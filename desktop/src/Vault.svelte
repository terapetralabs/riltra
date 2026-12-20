<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  import Icon from "./Icon.svelte";
  import Waiting from "./Waiting.svelte";
  import type { Panel, View } from "./types";
  import { focusLater } from "./words";

  // The tree with its notes, the note being read, and what the core says about it.
  // Read only. Note text is shown as text, and every value is the core's own.
  let { view, call, clearSearch, searches }: {
    view: View;
    call: (command: string, args?: Record<string, unknown>) => void;
    clearSearch: () => void;
    /** Grows with every search, a repeated one too. */
    searches: number;
  } = $props();

  const zones = ["Scratch", "Workspace", "Wiki"];
  const of = (p: Panel) => (p.state === "done" ? (p.data as any) : null);
  const status = $derived(of(view.vault_status));
  const listing = $derived(of(view.vault_list));
  const note = $derived(of(view.vault_note));
  const links = $derived(of(view.vault_links));
  const rows = $derived((listing?.notes ?? []) as any[]);
  const query = $derived(view.vault_query);
  const missing = $derived(view.vault_status.state === "failed" && view.vault_status.error === "vault_missing");

  const shown = (v: unknown) => (Array.isArray(v) ? (v.length ? v.join(", ") : "[]") : String(v));
  const fields = (data: any, skip: string[] = []) => Object.entries(data).filter(([key]) => !skip.includes(key));
  const plain = (path: string) => path.replace(/^\\\\\?\\/, "");
  const again = (target: string) => () => call("again", { target });
  // The note keys shown first; the rest is folded away. A warning is never folded.
  const main = ["zone", "projects", "origin"];
  const warnings = ["changed_outside", "moved_outside", "origin_mismatch", "truncated", "props_readable", "duplicate_keys"];
  const raised = (key: string, value: unknown) =>
    key === "props_readable" ? value === false : Array.isArray(value) ? value.length > 0 : value === true;
  const alerts = $derived(note ? warnings.filter((key) => raised(key, note[key])) : []);

  let origin = $state<{ list: number; index: number } | null>(null);
  // Panels are open unless closed here; below 760 px the details start closed.
  let width = $state(1280);
  let leftOpen = $state(true);
  let rightChoice = $state<boolean | null>(null);
  const rightOpen = $derived(rightChoice ?? width >= 760);
  // Search results are listed in the left panel, so a search has to show it.
  $effect(() => {
    void searches;
    leftOpen = true;
  });
  // The open folder: its notes are the core's list for it. No folder means all of them.
  const openZone = $derived(query.text ? undefined : query.zone);

  function open(from: "row" | "link" | "backlink", list: number, index: number, path = 0) {
    if (from === "row") origin = { list, index };
    call("vault_open", { from, list, index, path });
    focusLater("#vault-note-title");
  }
  function pick(index: number) {
    if (view.vault_list.state === "done") open("row", view.vault_list.list, index);
  }
  function toList() {
    const row = view.vault_list.state === "done" && origin?.list === view.vault_list.list ? origin.index : null;
    leftOpen = true;
    focusLater(row === null ? "#vault-list-title" : `#vault-row-${row}`);
  }
  function filter(command: "vault_zone" | "vault_project", args: Record<string, unknown>) {
    clearSearch();
    call(command, args);
  }
  function page(forward: boolean) {
    if (view.vault_list.state !== "done") return;
    call("vault_page", { list: view.vault_list.list, forward });
    focusLater("#vault-list-title");
  }
  function arrows(event: KeyboardEvent) {
    const step = event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : 0;
    if (!step) return;
    const all = [...document.querySelectorAll<HTMLElement>(".v-row")];
    const next = all[all.indexOf(event.target as HTMLElement) + step];
    if (next) {
      event.preventDefault();
      next.focus();
    }
  }
  function toggle(side: "left" | "right", on: boolean) {
    if (side === "left") leftOpen = on;
    else rightChoice = on;
    // The button pressed goes away with its panel; focus lands on its counterpart.
    focusLater(on ? `#hide-${side}` : `#show-${side}`);
  }
  function escape(event: KeyboardEvent) {
    if (event.key === "Escape" && view.vault_path) {
      event.preventDefault();
      toList();
    }
  }
</script>

<svelte:window bind:innerWidth={width} onkeydown={escape} />

{#snippet notes()}
  <div class="v-notes">
    <h3 id="vault-list-title" tabindex="-1" class:visually-hidden={!query.text && !query.project}>
      {#if query.text}Search: <bdi>{query.text}</bdi>{:else}{query.zone ?? "All zones"}{#if query.project}{" · "}<bdi>{query.project}</bdi>{/if}{/if}
    </h3>
    {#if !listing}
      <Waiting panel={view.vault_list} name="vaultlist" label="Notes" {call} retry={again("vaultlist")} />
    {:else}
      <p id="vault-list-state" class="muted v-small">
        {#each fields(listing, ["notes", "query", "outside_zones"]) as [key, value], i}{i ? " · " : ""}{key}: {shown(value)}{/each}
      </p>
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <ul onkeydown={arrows}>
        {#each rows as row, i}
          <li>
            <button id={`vault-row-${i}`} class="v-item v-row" title={row.path} aria-pressed={view.vault_path === row.path} onclick={() => pick(i)}>
              <bdi>{row.title}</bdi>
              <span class="muted v-small">{row.origin}{#if row.projects.length}{" · "}<bdi>{shown(row.projects)}</bdi>{/if}</span>
            </button>
          </li>
        {:else}
          <li class="muted">No notes returned.</li>
        {/each}
      </ul>
      <div class="v-pages">
        {#if listing.offset > 0}<button id="vault-previous" onclick={() => page(false)}>Previous page</button>{/if}
        {#if listing.truncated}<button id="vault-next" onclick={() => page(true)}>Next page</button>{/if}
      </div>
    {/if}
  </div>
{/snippet}

<div class="vault" class:no-left={!leftOpen} class:no-right={!rightOpen}>
  {#if leftOpen}
    <aside class="v-tree" aria-label="Vault">
      <div class="v-bar">
        <button id="hide-left" class="icon" title="Hide vault panel" aria-label="Hide vault panel" onclick={() => toggle("left", false)}><Icon name="panel-left" /></button>
        {#if status}<span id="vault-path" class="mono muted v-small" title={plain(status.path)}><bdi>{plain(status.path)}</bdi></span>{/if}
      </div>
      {#if query.text}{@render notes()}{/if}
      {#if status}
        <details class="v-projects">
          <summary>Projects{#if query.project}: <bdi>{query.project}</bdi>{/if}</summary>
        <ul>
          <li><button class="v-item" aria-pressed={!query.text && query.project === null} onclick={() => filter("vault_project", { pick: null })}>All projects</button></li>
          {#each status.projects as project, i}
            <li>
              <button class="v-item" aria-pressed={query.project === project.name}
                onclick={() => view.vault_status.state === "done" && filter("vault_project", { pick: [view.vault_status.list, i] })}>
                <bdi>{project.name}</bdi><span class="muted">{project.notes}</span>
              </button>
            </li>
          {/each}
        </ul>
        </details>
        <p class="muted v-small">
          {#each ["complete", "omitted", "projects_total", "outside_zones_total", "conflicts"] as key, i}{i ? " · " : ""}{key}: <bdi>{shown(status[key])}</bdi>{/each}
        </p>
        <details class="v-small">
          <summary>Vault details</summary>
          <dl class="v-facts">
            {#each fields(status, ["path", "notes", "projects", "complete", "omitted", "projects_total", "outside_zones_total", "conflicts"]) as [key, value]}
              <dt>{key}</dt><dd><bdi>{shown(value)}</bdi></dd>
            {/each}
          </dl>
        </details>
        <ul>
          {#each [null, ...zones] as zone}
            <li>
              <button id={zone ? `zone-${zone}` : "zone-all"} class="v-item v-folder" aria-expanded={openZone === zone}
                onclick={() => filter("vault_zone", { zone })}>
                <span><span class="v-twist" aria-hidden="true">{openZone === zone ? "▾" : "▸"}</span>{zone ?? "All zones"}</span>
                {#if zone}<span class="muted">{status.notes[zone]}</span>{/if}
              </button>
              {#if openZone === zone}{@render notes()}{/if}
            </li>
          {/each}
        </ul>
      {:else if !missing}
        <Waiting panel={view.vault_status} name="vaultstatus" label="Vault" {call} retry={again("vaultstatus")} />
        {#if !query.text}{@render notes()}{/if}
      {/if}
    </aside>
  {/if}

  <section class="v-main" aria-label="Note">
    <div class="v-bar">
      {#if !leftOpen}<button id="show-left" class="icon" title="Show vault panel" aria-label="Show vault panel" onclick={() => toggle("left", true)}><Icon name="panel-left" /></button>{/if}
      {#if !rightOpen}<button id="show-right" class="icon v-end" title="Show details" aria-label="Show details" onclick={() => toggle("right", true)}><Icon name="panel-right" /></button>{/if}
    </div>
    <div class="v-read">
      {#if missing}
        <Waiting panel={view.vault_status} name="vaultstatus" label="Vault" {call} />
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
        <button id="hide-right" class="icon v-end" title="Hide details panel" aria-label="Hide details panel" onclick={() => toggle("right", false)}><Icon name="panel-right" /></button>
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
