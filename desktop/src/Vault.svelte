<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  import Waiting from "./Waiting.svelte";
  import type { Panel, View } from "./types";
  import { focusLater } from "./words";

  // Three columns: where to look, the notes, and what the core says about the open note.
  // Read only. Note text is shown as text, and every value is the core's own.
  let { view, call, clearSearch }: {
    view: View;
    call: (command: string, args?: Record<string, unknown>) => void;
    clearSearch: () => void;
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

  let tab = $state<"list" | "note">("list");
  let origin = $state<{ list: number; index: number } | null>(null);
  // Panels are open unless closed here; below 760 px the details start closed.
  let width = $state(1280);
  let leftOpen = $state(true);
  let rightChoice = $state<boolean | null>(null);
  const rightOpen = $derived(rightChoice ?? width >= 760);
  // Derived, so that a snapshot sent before a click is handled does not undo the click.
  const closed = $derived(view.vault_path === null);
  $effect(() => {
    if (closed) tab = "list";
  });
  // A new query is answered in the list: a search typed while a note is open must be seen.
  const asked = $derived(JSON.stringify(view.vault_query));
  $effect(() => {
    void asked;
    tab = "list";
  });

  function open(from: "row" | "link" | "backlink", list: number, index: number, path = 0) {
    if (from === "row") origin = { list, index };
    tab = "note";
    call("vault_open", { from, list, index, path });
    focusLater("#vault-note-title");
  }
  function pick(index: number) {
    if (view.vault_list.state === "done") open("row", view.vault_list.list, index);
  }
  function toList() {
    tab = "list";
    const row = view.vault_list.state === "done" && origin?.list === view.vault_list.list ? origin.index : null;
    focusLater(row === null ? "#vault-list-title" : `#vault-row-${row}`);
  }
  function filter(command: "vault_zone" | "vault_project", args: Record<string, unknown>) {
    tab = "list";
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
    if (event.key === "Escape" && tab === "note") {
      event.preventDefault();
      toList();
    }
  }
</script>

<svelte:window bind:innerWidth={width} onkeydown={escape} />

<div class="vault" class:no-left={!leftOpen} class:no-right={!rightOpen}>
  {#if leftOpen}
    <aside class="v-tree" aria-label="Vault">
      <div class="v-head">
        <h2>Vault</h2>
        <button id="hide-left" aria-label="Hide vault panel" onclick={() => toggle("left", false)}>Hide</button>
      </div>
      {#if status}
        <p id="vault-path" class="mono muted"><bdi>{plain(status.path)}</bdi></p>
        <ul>
          <li><button class="v-item" aria-pressed={!query.text && query.zone === null} onclick={() => filter("vault_zone", { zone: null })}>All zones</button></li>
          {#each zones as zone}
            <li>
              <button id={`zone-${zone}`} class="v-item" aria-pressed={query.zone === zone} onclick={() => filter("vault_zone", { zone })}>
                <span>{zone}</span><span class="muted">{status.notes[zone]}</span>
              </button>
            </li>
          {/each}
        </ul>
        <h3>Projects</h3>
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
        <dl class="v-facts">
          {#each fields(status, ["vault_id", "path", "notes", "projects"]) as [key, value]}
            <dt>{key}</dt><dd><bdi>{shown(value)}</bdi></dd>
          {/each}
        </dl>
      {:else if !missing}
        <Waiting panel={view.vault_status} name="vaultstatus" label="Vault" {call} retry={again("vaultstatus")} />
      {/if}
    </aside>
  {/if}

  <section class="v-main">
    <div class="tabs">
      {#if !leftOpen}<button id="show-left" onclick={() => toggle("left", true)}>Show vault panel</button>{/if}
      <button id="vault-tab-list" aria-pressed={tab === "list"} onclick={toList}>List</button>
      <button id="vault-tab-note" aria-pressed={tab === "note"} disabled={!view.vault_path} onclick={() => (tab = "note")}>
        {#if note}Note: <bdi>{note.title}</bdi>{:else}Note{/if}
      </button>
      {#if !rightOpen}<button id="show-right" class="v-end" onclick={() => toggle("right", true)}>Show details</button>{/if}
    </div>

    {#if missing}
      <Waiting panel={view.vault_status} name="vaultstatus" label="Vault" {call} />
    {:else if tab === "list"}
      <h2 id="vault-list-title" tabindex="-1">
        {#if query.text}Search: <bdi>{query.text}</bdi>{:else}{query.zone ?? "All zones"}{#if query.project}{" · "}<bdi>{query.project}</bdi>{/if}{/if}
      </h2>
      {#if !listing}
        <Waiting panel={view.vault_list} name="vaultlist" label="Notes" {call} retry={again("vaultlist")} />
      {:else}
        <p id="vault-list-state" class="muted">
          {#each fields(listing, ["notes", "query", "outside_zones"]) as [key, value], i}{i ? " · " : ""}{key}: {shown(value)}{/each}
        </p>
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <ul onkeydown={arrows}>
          {#each rows as row, i}
            <li>
              <button id={`vault-row-${i}`} class="row v-row" aria-pressed={view.vault_path === row.path} onclick={() => pick(i)}>
                <span><bdi>{row.title}</bdi></span>
                <span class="muted"><bdi>{row.path}</bdi> · {row.origin}{#if row.projects.length}{" · "}<bdi>{shown(row.projects)}</bdi>{/if}</span>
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
    {:else}
      <h2 id="vault-note-title" tabindex="-1">{#if note}<bdi>{note.title}</bdi>{:else}Note{/if}</h2>
      {#if note}
        <div id="vault-content" class="note-text" dir="auto">{note.content}</div>
      {:else}
        <Waiting panel={view.vault_note} name="vaultnote" label="Note" {call} retry={again("vaultnote")} />
      {/if}
    {/if}
  </section>

  {#if rightOpen}
    <aside class="v-detail" aria-label="Details">
      <div class="v-head">
        <h2>Details</h2>
        <button id="hide-right" aria-label="Hide details panel" onclick={() => toggle("right", false)}>Hide</button>
      </div>
      {#if !view.vault_path}
        <p class="muted">Open a note to see its details.</p>
      {:else}
        {#if note}
          <dl class="v-facts">
            {#each fields(note, ["content"]) as [key, value]}
              <dt>{key}</dt><dd><bdi>{shown(value)}</bdi></dd>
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
      {/if}
    </aside>
  {/if}
</div>
