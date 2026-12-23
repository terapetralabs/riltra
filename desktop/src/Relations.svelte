<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  import { opens } from "./nav";
  import Waiting from "./Waiting.svelte";
  import type { View } from "./types";
  import { callSite, coverageWords, focusLater, indexWords } from "./words";

  // `riltra_code_callers` and `riltra_code_callees`: two payloads, two sections, each with
  // its own freshness and limits. Labels are the backend's.
  let { view, call }: {
    view: View;
    call: (command: string, args?: Record<string, unknown>) => void;
  } = $props();

  const sections = $derived([
    { name: "callers", title: "Callers", panel: view.callers },
    { name: "callees", title: "Callees", panel: view.callees },
  ]);

  function lookUp(index: number) {
    if (view.callees.state !== "done") return;
    call("open", { from: "callees", list: view.callees.list, index });
    focusLater("#detail-title");
  }
  const openRow = (index: number) => opens(() => lookUp(index), () => view.callees.state === "done" &&
    call("new_tab_at", { place: { kind: "open", from: "callees", list: view.callees.list, index } }));
</script>

{#each sections as s (s.name)}
  <section id={s.name} aria-labelledby={`${s.name}-title`}>
    <h3 id={`${s.name}-title`}>{s.title}</h3>
    {#if s.panel.state !== "done"}
      <Waiting panel={s.panel} name={s.name} label={s.title} {call} />
    {:else if !s.panel.data}
      <p>{s.title} unavailable. {indexWords(s.panel.index)}</p>
    {:else}
      {@const data = s.panel.data}
      <p class="muted">
        freshness: {data.freshness?.status} {data.freshness?.reasons?.join(", ")} · verification: {data.verification}
        · completeness: {data.completeness?.status}
        {#if coverageWords(data.completeness) !== null}· coverage: {coverageWords(data.completeness)}{/if}
        {#if data.completeness?.unresolved?.length}({data.completeness.unresolved.join(", ")}){/if}
        {#if data.truncated}· truncated, more not loaded{/if}
      </p>
      <ul>
        {#each data.edges as edge, i}
          <li class="edge">
            <span class="mono">{s.name === "callers" ? `${callSite(edge)} calls ${edge.callee_name}` : edge.callee_name}</span><br />
            <span class="muted">
              {edge.kind} · {edge.precision} · {edge.verification} · provider {edge.provider}
              {#if edge.unresolved}· unresolved: {edge.unresolved}{/if}
              {#if edge.candidates != null}· name matches: {edge.candidates} ({edge.candidate_scope}){/if}
            </span>
            {#if s.name === "callees"}
              <br /><button {@attach openRow(i)}>Look up name {edge.callee_name}</button>
            {/if}
          </li>
        {:else}
          <li class="muted">No {s.name} returned. This does not establish that there are none.</li>
        {/each}
      </ul>
    {/if}
  </section>
{/each}
