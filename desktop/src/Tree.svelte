<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  import { untrack } from "svelte";
  import Icon from "./Icon.svelte";
  import Waiting from "./Waiting.svelte";
  import { opens } from "./nav";
  import { folders, noteOnScreen, notesRow, type TreeRow } from "./tree";
  import type { Area, Panel, View } from "./types";
  import { fields, focusLater, incomplete, indexToken, indexWords, listedMap, shown, stateWords, statusWords, stepRows } from "./words";

  // The window's left panel: notes by zone and folder, then each project and its screens.
  // Every name and number is the core's own; the folders are read from the note paths.
  let { view, call, hide, writing = false }: {
    view: View;
    call: (command: string, args?: Record<string, unknown>) => void;
    hide: () => void;
    /** A new note is being written: no row stands for it. */
    writing?: boolean;
  } = $props();

  const zones = ["Scratch", "Workspace", "Wiki"];
  const of = (p: Panel) => (p.state === "done" ? (p.data as any) : null);
  const status = $derived(of(view.vault_status));
  const query = $derived(view.vault_query);
  const missing = $derived(view.vault_status.state === "failed" && view.vault_status.error === "vault_missing");
  // Where Overview lists no areas the tree says why, rather than showing none.
  // The project's last map stands in while the one asked for is not there.
  const shownMap = $derived(view.last_map ?? view.map);
  const map = $derived(listedMap(shownMap) as any);
  const areas = $derived((map?.areas ?? []) as Area[]);
  const screens = [["overview", "Overview"], ["changes", "Changes"], ["knowledge", "Project records"]] as const;
  const plain = (path: string) => path.replace(/^\\\\\?\\/, "");
  const again = (target: string) => () => call("again", { target });

  // Zones opened and folders closed, by name: what the reader folded stays folded.
  let openZones = $state<Record<string, boolean>>({});
  let closed = $state<Record<string, boolean>>({});
  // Project folds by name; untouched, only the active project is open. Folding never switches.
  let projectFolds = $state<Record<string, boolean>>({});
  let areaFolds = $state<Record<string, boolean>>({});
  const unfolded = (name: string) => projectFolds[name] ?? view.repo === name;
  // One row is framed: what the middle shows.
  const listed = $derived(view.vault_tree.flatMap((p) => ((of(p)?.notes ?? []) as { path: string }[]).map((n) => n.path)));
  const current = $derived(writing ? null : notesRow(view, !!status, !!view.vault_path && noteOnScreen(view.vault_path, openZones, closed, listed)));

  $effect(() => {
    if (view.vault_status.state === "idle") call("vault_show");
    zones.forEach((zone, i) => {
      if (openZones[zone] && view.vault_tree[i].state === "idle") call("vault_tree", { zone });
    });
  });
  // A project that was active stays open: a switch must not move the rows under the pointer.
  $effect(() => {
    const name = view.repo;
    if (name) untrack(() => (projectFolds[name] ??= true));
  });
  // Back and a tab switch leave the map idle while the fold stays open.
  $effect(() => {
    const name = view.repo;
    if (name && unfolded(name) && areaFolds[name] && view.map.state === "idle") call("show_map");
  });

  function toggleZone(zone: string) {
    openZones[zone] = !openZones[zone];
  }
  function allZones() {
    call("vault_zone", { zone: null });
  }
  function open(from: string, list: number, index: number) {
    call("vault_open", { from, list, index, path: 0 });
    focusLater("#vault-note-title");
  }
  const newTab = (place: Record<string, unknown>) => call("new_tab_at", { place });
  // The Notes rows have no place of their own: a new tab of notes is their list.
  const notes = (here: () => void) => opens(here, () => call("tab_new", { screen: "vault" }));
  const zoneNote = (zone: string, panel: Panel, index: number) => opens(
    () => panel.state === "done" && open(zone.toLowerCase(), panel.list, index),
    () => panel.state === "done" && newTab({ kind: "vault", from: zone.toLowerCase(), list: panel.list, index, path: 0 }));
  const projectRow = (repo: string, screen: string, then?: () => void) => opens(
    () => {
      call("open_project", { repo, screen });
      then?.();
    },
    () => newTab({ kind: "project", repo, screen }));
  const area = (index: number) => opens(
    () => {
      if (shownMap.state !== "done") return;
      call("select_area", { list: shownMap.list, index });
      focusLater("#area-title");
    },
    () => shownMap.state === "done" && newTab({ kind: "area", list: shownMap.list, index }));
</script>

{#snippet folder(zone: string, panel: Panel, items: TreeRow[])}
  <ul class="v-notes">
    {#each items as item}
      {#if item.path === null}
        <li>
          <button class="v-item" aria-expanded={!closed[item.key]} onclick={() => (closed[item.key] = !closed[item.key])}>
            <span><span class="v-twist" aria-hidden="true">{closed[item.key] ? "▸" : "▾"}</span><bdi>{item.name}</bdi></span>
          </button>
          {#if !closed[item.key]}{@render folder(zone, panel, item.items)}{/if}
        </li>
      {:else}
        <li>
          <button id={`tree-${zone}-${item.index}`} class="v-item v-row" title={item.path} aria-pressed={current === "note" && view.vault_path === item.path}
            {@attach zoneNote(zone, panel, item.index)}>
            <bdi>{item.name}</bdi>
          </button>
        </li>
      {/if}
    {/each}
  </ul>
{/snippet}

<aside id="tree" class="tree" aria-label="Explorer">
  <div class="v-bar">
    <button id="hide-left" class="icon" title="Hide explorer" aria-label="Hide explorer" onclick={hide}><Icon name="panel-left" /></button>
    {#if status}<span id="vault-path" class="mono muted v-small" title={plain(status.path)}><bdi>{plain(status.path)}</bdi></span>{/if}
  </div>

  <!-- Outside the status check: a missing vault is explained on the Notes screen. -->
  <h3><button id="nav-vault" class="v-item" aria-current={current === "heading" ? "page" : undefined}
    {@attach notes(() => call("navigate", { screen: "vault" }))}>Notes</button></h3>
  {#if status}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <ul onkeydown={(e) => stepRows(e, "#tree")}>
      <li>
        <button id="zone-all" class="v-item v-folder" aria-pressed={current === "all"} {@attach notes(allZones)}>
          <span><span class="v-twist" aria-hidden="true"></span>All zones</span>
        </button>
      </li>
      {#each zones as zone, i}
        {@const panel = view.vault_tree[i]}
        {@const data = of(panel)}
        <li>
          <button id={`zone-${zone}`} class="v-item v-folder" aria-current={current === zone ? "page" : undefined} aria-expanded={!!openZones[zone]} onclick={() => toggleZone(zone)}>
            <span><span class="v-twist" aria-hidden="true">{openZones[zone] ? "▾" : "▸"}</span>{zone}</span>
            <span class="muted">{status.notes[zone]}</span>
          </button>
          {#if openZones[zone]}
            {#if !data}
              <Waiting {panel} name={`tree${zone.toLowerCase()}`} label="Notes" {call} retry={() => call("vault_tree", { zone })} />
            {:else}
              {#if data.truncated}<p class="warn v-small">showing {data.notes.length} of {data.total}</p>{/if}
              {#if data.complete === false}<p class="warn v-small">complete: false · omitted: {data.omitted}</p>{/if}
              {@render folder(zone, panel, folders(zone, data.notes))}
            {/if}
          {/if}
        </li>
      {/each}
    </ul>

    <details class="v-projects">
      <summary>Project filter{#if query.project}: <bdi>{query.project}</bdi>{/if}</summary>
      <ul>
        <li><button class="v-item" aria-pressed={!query.text && query.project === null} onclick={() => call("vault_project", { pick: null })}>All projects</button></li>
        {#each status.projects as project, i}
          <li>
            <button class="v-item" aria-pressed={query.project === project.name}
              onclick={() => view.vault_status.state === "done" && call("vault_project", { pick: [view.vault_status.list, i] })}>
              <bdi>{project.name}</bdi><span class="muted">{project.notes}</span>
            </button>
          </li>
        {/each}
      </ul>
    </details>
    {#if incomplete(status)}
      <p class="warn v-small">
        {#each ["complete", "omitted", "projects_total", "outside_zones_total", "conflicts"] as key, i}{i ? " · " : ""}{key}: <bdi>{shown(status[key])}</bdi>{/each}
      </p>
    {/if}
    <details class="v-small">
      <summary>Vault details</summary>
      <dl class="v-facts">
        {#each fields(status, ["path", "notes", "projects"]) as [key, value]}
          <dt>{key}</dt><dd><bdi>{shown(value)}</bdi></dd>
        {/each}
      </dl>
    </details>
  {:else if !missing}
    <Waiting panel={view.vault_status} name="vaultstatus" label="Notes" {call} retry={again("vaultstatus")} />
  {/if}

  <h3>Projects</h3>
  <ul>
    {#each view.repos as r, at (r.name)}
      {@const active = view.repo === r.name}
      <li>
        <button class="v-item v-folder v-project" aria-current={active ? "true" : undefined} aria-expanded={unfolded(r.name)} title={plain(r.root)}
          onclick={() => (projectFolds[r.name] = !unfolded(r.name))}>
          <span><span class="v-twist" aria-hidden="true">{unfolded(r.name) ? "▾" : "▸"}</span><bdi>{r.name}</bdi></span>
          {#if active}<span class="muted" title={statusWords(view.status)}>{indexToken(view.status)}</span>{/if}
        </button>
        {#if unfolded(r.name)}
          <ul class="v-notes">
            {#each screens as [screen, label]}
              <li>
                <button id={active ? `nav-${screen}` : undefined} class="v-item"
                  aria-current={active && view.screen === screen && !(screen === "overview" && view.selected_area && areaFolds[r.name]) ? "page" : undefined}
                  {@attach projectRow(r.name, screen)}>{label}</button>
              </li>
            {/each}
            <li>
              <button id={`areas-fold-${at}`} class="v-item" aria-expanded={!!areaFolds[r.name]} onclick={() => (areaFolds[r.name] = !areaFolds[r.name])}>
                <span><span class="v-twist" aria-hidden="true">{areaFolds[r.name] ? "▾" : "▸"}</span>Code areas</span>
              </button>
              {#if areaFolds[r.name]}
                <ul class="v-notes">
                  {#if !active}
                    <!-- This row goes when the areas arrive; focus stays on their fold. -->
                    <li><button class="v-item" {@attach projectRow(r.name, "overview", () => focusLater(`#areas-fold-${at}`))}>Open this project to list areas</button></li>
                  {:else if map}
                    {#if view.last_map}<li class="muted v-small">{statusWords(view.map)}</li>{/if}
                    {#each areas as a, i (a.area)}
                      <li><button class="v-item" aria-pressed={view.screen === "overview" && view.selected_area === a.area} {@attach area(i)}><bdi>{a.area}</bdi></button></li>
                    {/each}
                  {:else if view.map.state === "failed"}
                    <li class="err v-small">{view.map.error}: {view.map.message}</li>
                  {:else if view.map.state === "done"}
                    <li class="muted v-small">Map unavailable. {indexWords(view.map.index)}</li>
                  {:else}
                    <li class="muted v-small">{stateWords[view.map.state]}</li>
                  {/if}
                </ul>
              {/if}
            </li>
          </ul>
        {/if}
      </li>
    {:else}
      <li class="muted v-small">No registered repositories</li>
    {/each}
  </ul>
</aside>
