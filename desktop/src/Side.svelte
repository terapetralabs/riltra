<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts" module>
  import { createContext } from "svelte";

  export type SideTab = "connections" | "details" | "history";
  /** The window's one right panel: the chosen tab is kept while browsing. */
  export interface SideState {
    tab: SideTab;
    close: () => void;
    /** Whether the reader has it open at this width. */
    readonly shown: boolean;
    /** How many are on screen: the toggle is off without one. */
    panels: number;
  }
  export const [getSide, setSide] = createContext<SideState>();
</script>

<script lang="ts">
  import { onMount, type Snippet } from "svelte";
  import Icon from "./Icon.svelte";

  // The right panel of a screen. `head` holds warnings: they stay above the tabs.
  let { label, id, extra = "", tabs = false, history = false, head, children }: {
    label: string;
    id?: string;
    extra?: string;
    tabs?: boolean;
    /** Whether this screen has a history tab. */
    history?: boolean;
    head?: Snippet;
    children: Snippet<[SideTab]>;
  } = $props();

  const side = getSide();
  onMount(() => {
    side.panels++;
    return () => side.panels--;
  });
  const names = $derived<[SideTab, string][]>([["connections", "Connections"], ["details", "Details"],
    ...(history ? [["history", "History"] as [SideTab, string]] : [])]);
  // The choice is the window's: a screen without that tab shows its first one.
  const shown = $derived(names.some(([tab]) => tab === side.tab) ? side.tab : "connections");
</script>

<aside {id} class="col side {extra}" aria-label={label}>
  <button id="side-close" class="icon" title="Close panel" aria-label="Close panel" onclick={side.close}><Icon name="close" /></button>
  {@render head?.()}
  {#if tabs}
    <div class="tabs" role="group" aria-label="Panel">
      {#each names as [tab, name]}
        <button id={`side-${tab}`} aria-pressed={shown === tab} onclick={() => (side.tab = tab)}>{name}</button>
      {/each}
    </div>
  {/if}
  {@render children(shown)}
</aside>
