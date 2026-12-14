<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  import Waiting from "./Waiting.svelte";
  import type { View } from "./types";
  import { callSite, coverageWords, indexWords } from "./words";

  // One `riltra_code_impact` payload. The verdict is the backend's word, never "safe", and
  // paths that rest on a matching name only are hidden until asked for.
  let { view, call }: {
    view: View;
    call: (command: string, args?: Record<string, unknown>) => void;
  } = $props();

  let candidates = $state(false);
  const data = $derived(view.impact.state === "done" ? view.impact.data : null);
  const paths = $derived((data?.paths ?? []) as any[]);
  const named = $derived(paths.filter((p) => p.basis === "candidate-name"));
  const shown = $derived(candidates ? paths : paths.filter((p) => p.basis !== "candidate-name"));
</script>

<section id="impact" aria-labelledby="impact-title">
  <h3 id="impact-title">Impact</h3>
  {#if view.impact.state !== "done"}
    <Waiting panel={view.impact} name="impact" label="Impact" {call} />
  {:else if !data}
    <p>Impact unavailable. {indexWords(view.impact.index)}</p>
  {:else}
    <dl>
      <dt>verdict</dt><dd id="verdict">{data.verdict}</dd>
      <dt>completeness</dt><dd>{data.completeness?.status}</dd>
      {#if coverageWords(data.completeness) !== null}<dt>coverage</dt><dd>{coverageWords(data.completeness)}</dd>{/if}
      <dt>verification</dt><dd>{data.verification}</dd>
      <dt>freshness</dt><dd>{data.freshness?.status} {data.freshness?.reasons?.join(", ")}</dd>
      <dt>unresolved</dt><dd>{data.completeness?.unresolved?.join(", ") || "none reported"}</dd>
      <dt>disclaimer</dt><dd>{data.disclaimer}</dd>
      {#if data.truncated}<dt>truncated</dt><dd>more not loaded</dd>{/if}
    </dl>
    {#if named.length}
      <label><input id="show-candidates" type="checkbox" bind:checked={candidates} /> Show name-match candidates ({named.length})</label>
    {/if}
    <ul>
      {#each shown as path}
        <li class="edge">
          <span class="muted">distance {path.distance} · {path.scope} · {path.basis} · {path.verification}{#if path.truncated} · truncated{/if}</span>
          {#each path.edges as edge}
            <br /><span class="mono">{callSite(edge)} calls {edge.callee_name}</span> <span class="muted">{edge.kind}</span>
          {/each}
          {#if path.unresolved?.length}<br /><span class="muted">unresolved: {path.unresolved.join(", ")}</span>{/if}
        </li>
      {:else}
        <li class="muted">No paths shown. This does not establish that nothing is affected.</li>
      {/each}
    </ul>
  {/if}
</section>
