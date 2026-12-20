<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  import type { Panel } from "./types";
  import { busy, stateWords } from "./words";

  // A panel without an answer: waiting, stopped or failed.
  let { panel, name, label, call, retry }: {
    panel: Panel;
    name: string;
    label: string;
    call: (command: string, args?: Record<string, unknown>) => void;
    /** What Retry does; without it everything is loaded again. */
    retry?: () => void;
  } = $props();

  const again = () => (retry ? retry() : call("reload"));
</script>

{#if panel.state === "failed"}
  <p id={`${name}-state`} class="err">{panel.error}: {panel.message}</p>
  <button onclick={again}>Retry</button>
{:else if panel.state !== "done" && panel.state !== "idle"}
  <p id={`${name}-state`}>{label}: {stateWords[panel.state]}</p>
  {#if busy(panel)}
    <button id={`cancel-${name}`} onclick={() => call("cancel", { target: name })}>Cancel</button>
  {:else}
    <button onclick={again}>Retry</button>
  {/if}
{/if}
