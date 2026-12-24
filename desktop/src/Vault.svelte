<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  import { opens } from "./nav";
  import Side from "./Side.svelte";
  import Waiting from "./Waiting.svelte";
  import type { Panel, View } from "./types";
  import { busy, fields, focusLater, incomplete, shown, stateWords, stepRows } from "./words";

  // The notes as the core lists them, or the one being read and what the core says about it.
  // Note text is shown as text, and every value is the core's own; writing is the editor's.
  let { view, call, edit, create, move }: {
    view: View;
    call: (command: string, args?: Record<string, unknown>) => void;
    edit: (note: { path: string; hash: string; content: string }) => void;
    create: () => void;
    move: (note: { path: string; title: string; zone: string; hash: string }, to: string) => void;
  } = $props();

  const of = (p: Panel) => (p.state === "done" ? (p.data as any) : null);
  const note = $derived(of(view.vault_note));
  const links = $derived(of(view.vault_links));
  const history = $derived(of(view.vault_history));
  const zones = ["Scratch", "Workspace", "Wiki"];
  const missing = $derived(view.vault_status.state === "failed" && view.vault_status.error === "vault_missing");

  const listing = $derived(of(view.vault_list));
  const rows = $derived((listing?.notes ?? []) as any[]);
  const query = $derived(view.vault_query);
  const again = (target: string) => () => call("again", { target });
  // The note keys shown first; the rest is folded away. A warning is never folded.
  const main = ["zone", "projects", "origin"];
  const warnings = ["changed_outside", "moved_outside", "origin_mismatch", "truncated", "props_readable", "duplicate_keys"];
  const raised = (key: string, value: unknown) =>
    key === "props_readable" ? value === false : Array.isArray(value) ? value.length > 0 : value === true;
  const alerts = $derived(note ? warnings.filter((key) => raised(key, note[key])) : []);

  function open(from: "row" | "link" | "backlink", list: number, index: number, path = 0) {
    call("vault_open", { from, list, index, path });
    focusLater("#vault-note-title");
  }
  const openRow = (from: "row" | "link" | "backlink", panel: Panel, index: number, path = 0) => opens(
    () => panel.state === "done" && open(from, panel.list, index, path),
    () => panel.state === "done" && call("new_tab_at", { place: { kind: "vault", from, list: panel.list, index, path } }));
  function page(forward: boolean) {
    if (view.vault_list.state !== "done") return;
    call("vault_page", { list: view.vault_list.list, forward });
    focusLater("#vault-list-title");
  }
</script>

<!-- Shown in the panel, and in the middle when the panel is closed. -->
{#snippet raisedList(id?: string, middle = false)}
  {#if alerts.length}
    <ul {id} class="v-warnings warn" class:when-closed={middle}>
      {#each alerts as key}<li>{key}: <bdi>{shown(note[key])}</bdi></li>{/each}
    </ul>
  {/if}
{/snippet}

<!-- A write's refusal or wait, in the core's words. -->
{#snippet written()}
  {#if view.vault_write.state === "failed"}
    <p class="refusal err" role="alert">{view.vault_write.error}: {view.vault_write.message}</p>
  {:else if view.vault_write.state !== "idle" && view.vault_write.state !== "done"}
    <p class="muted">{stateWords[view.vault_write.state]}</p>
  {/if}
{/snippet}

<div class="vault">
  <section class="v-main" aria-label={view.vault_path ? "Note" : "Notes"}>
    <div class="v-read">
      {#if missing && view.vault_status.state === "failed"}
        <h2 id="vault-list-title" tabindex="-1">Notes</h2>
        <p id="vaultstatus-state" class="err">{view.vault_status.error}: {view.vault_status.message}</p>
        <!-- A closed folder picker sends nothing back: only a write on its way disables this. -->
        <div class="actions">
          <button id="vault-create" class="primary" disabled={busy(view.vault_write)}
            onclick={() => call("vault_init", { id: view.vault_write_id + 1 })}>Create vault…</button>
        </div>
        {@render written()}
      {:else if !view.vault_path}
        <h2 id="vault-list-title" tabindex="-1">
          {#if query.text}Search: <bdi>{query.text}</bdi>{:else}{query.zone ?? "All zones"}{#if query.project}{" · "}<bdi>{query.project}</bdi>{/if}{/if}
        </h2>
        <div class="actions"><button id="note-new" class="primary" onclick={create}>New note</button></div>
        {#if !listing}
          <Waiting panel={view.vault_list} name="vaultlist" label="Notes" {call} retry={again("vaultlist")} />
        {:else}
          {#if incomplete(listing) || listing.truncated || listing.offset > 0}
            <p id="vault-list-state" class="warn v-small">
              {#each fields(listing, ["notes", "query", "outside_zones"]) as [key, value], i}{i ? " · " : ""}{key}: {shown(value)}{/each}
            </p>
          {/if}
          <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
          <ul id="vault-rows" class="v-list" onkeydown={(e) => stepRows(e, "#vault-rows")}>
            {#each rows as row, i}
              <li>
                <button id={`vault-row-${i}`} class="v-item v-row" title={row.path} {@attach openRow("row", view.vault_list, i)}>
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
      {:else}
        <h2 id="vault-note-title" tabindex="-1">{#if note}<bdi>{note.title}</bdi>{:else}Note{/if}</h2>
        {#if note}
          <div class="actions">
            {#if !note.truncated}<button id="note-edit" class="primary" onclick={() => edit(note)}>Edit</button>{/if}
            <span class="grow"></span>
            {#each zones.filter((zone) => zone !== note.zone) as to}
              <button id={`note-move-${to}`} disabled={busy(view.vault_write)} onclick={() => move(note, to)}>Move to {to}</button>
            {/each}
          </div>
          {@render written()}
          {@render raisedList(undefined, true)}
          <div id="vault-content" class="note-text" dir="auto">{note.content}</div>
        {:else}
          <Waiting panel={view.vault_note} name="vaultnote" label="Note" {call} retry={again("vaultnote")} />
        {/if}
      {/if}
    </div>
  </section>

  {#if view.vault_path}
    <Side extra="v-detail" label="Details" tabs history>
      {#snippet head()}{@render raisedList("vault-warnings")}{/snippet}
      {#snippet children(tab)}
        {#if tab === "connections"}
          {#if links}
            <h3>Links</h3>
            <ul>
              {#each links.links as link, i}
                <li class="edge">
                  <bdi>{link.target}</bdi> <span class="muted">{link.status}</span>
                  {#each link.paths as path, p}
                    <button class="v-item" {@attach openRow("link", view.vault_links, i, p)}><bdi>{path}</bdi></button>
                  {/each}
                </li>
              {:else}
                <li class="muted">No links returned.</li>
              {/each}
            </ul>
            <h3>Backlinks</h3>
            <ul>
              {#each links.backlinks as path, i}
                <li><button class="v-item" {@attach openRow("backlink", view.vault_links, i)}><bdi>{path}</bdi></button></li>
              {:else}
                <li class="muted">No backlinks returned.</li>
              {/each}
            </ul>
            <p class="muted">complete: {links.complete} · omitted: {links.omitted}</p>
          {:else}
            <Waiting panel={view.vault_links} name="vaultlinks" label="Links" {call} retry={again("vaultlinks")} />
          {/if}
        {:else if tab === "history"}
          {#if history}
            {#if !history.latest_matches}<p class="warn">latest_matches: false</p>{/if}
            <ul class="v-history">
              {#each history.entries as entry}
                <li>
                  <strong>{entry.action}</strong> <span class="muted v-small">{new Date(entry.at_unix * 1000).toLocaleString()}</span>
                  <div class="mono v-small">{#if entry.from_path}<bdi>{entry.from_path}</bdi>{" → "}{/if}<bdi>{entry.path}</bdi></div>
                  <div class="muted v-small">writer: {entry.writer}{entry.origin ? ` · origin: ${entry.origin}` : ""}</div>
                </li>
              {:else}
                <li class="muted">No history returned.</li>
              {/each}
            </ul>
            {#if history.truncated}<p class="warn">truncated: true</p>{/if}
          {:else}
            <Waiting panel={view.vault_history} name="vaulthistory" label="History" {call} retry={again("vaulthistory")} />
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
  {/if}
</div>
