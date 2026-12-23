<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  import Impact from "./Impact.svelte";
  import { opens } from "./nav";
  import Relations from "./Relations.svelte";
  import Side, { getSide } from "./Side.svelte";
  import Waiting from "./Waiting.svelte";
  import type { View } from "./types";
  import { focusLater, indexWords, summaryWords } from "./words";

  // One `riltra_code_packet` answer: candidates to choose from, or a definition with the
  // source the backend checked against its index. All text is rendered as text.
  let { view, call, copy, openNote }: {
    /** A row of "Linked notes" is read in the Knowledge view. */
    openNote: (index: number) => void;
    view: View;
    call: (command: string, args?: Record<string, unknown>) => void;
    copy: (text: string) => void;
  } = $props();

  const side = getSide();
  const tab = $derived(view.code_tab);
  const packet = $derived(view.detail.state === "done" ? view.detail.data : null);
  const anchor = $derived(packet?.anchors?.[0] ?? null);
  const context = $derived(anchor?.context?.data ?? null);
  // The packet carries the notes bound to this code; a count it does not know is said so.
  const linked = $derived(context?.knowledge?.bindings ?? null);
  const omitted = (n: number | null | undefined) => (n == null ? "Omitted count unavailable" : String(n));
  const snippet = $derived(packet?.snippets?.find((s: any) => s.id === anchor?.snippet_id) ?? null);
  const at = (a: { path: string; line: number; col: number }) => `${a.path}:${a.line}:${a.col}`;
  // Only a definition that was found has source in the middle and a panel.
  const resolved = $derived(view.detail.state === "done" && view.detail.index.kind !== "no-index" && anchor?.status === "resolved");

  // A tab that has nothing yet asks for it; the adapter ignores a repeated request.
  $effect(() => {
    if (!anchor?.resolved || view.detail.state !== "done") return;
    if (tab === "relations" && (view.callers.state === "idle" || view.callees.state === "idle")) {
      call("ensure_code_tab", { tab, list: view.detail.list });
    }
    // The chosen tab is kept from one definition to the next: a closed panel asks for nothing.
    if (tab === "impact" && view.impact.state === "idle" && side.shown) {
      call("ensure_code_tab", { tab, list: view.detail.list });
    }
  });
  // The names the reader sees; the adapter keeps its own for them.
  const tabs = [["relations", "Connections"], ["impact", "Impact"], ["source", "Details"]] as const;

  function choose(index: number) {
    if (view.detail.state !== "done") return;
    call("open", { from: "candidates", list: view.detail.list, index });
    focusLater("#detail-title");
  }
  const inTab = (kind: "open" | "note", from: "candidates" | "linked", index: number) => () => view.detail.state === "done" &&
    call("new_tab_at", { place: { kind, from, list: view.detail.list, index } });
</script>

<section class="definition col middle" aria-labelledby="detail-title">
  <h2 id="detail-title" tabindex="-1">
    {#if anchor?.status === "ambiguous"}Choose a definition{:else if anchor?.resolved}<span class="mono">{at(anchor.resolved)}</span>{:else}Definition{/if}
  </h2>

  {#if view.detail.state !== "done"}
    <Waiting panel={view.detail} name="detail" label="Definition" {call} />
  {:else if !anchor || view.detail.index.kind === "no-index"}
    <p id="detail-state">Definition unavailable. {indexWords(view.detail.index)}</p>
  {:else if anchor.status === "ambiguous"}
    <p id="detail-state">status: ambiguous · {anchor.total} candidates{#if anchor.candidates_truncated}, list truncated{/if}. Nothing is chosen for you.</p>
    <ul id="candidates">
      {#each anchor.candidates as c, i}
        <li>
          <button class="row" {@attach opens(() => choose(i), inTab("open", "candidates", i))}>
            <span class="mono">{at(c)}</span>
            <span class="muted">{c.kind} · {c.reason}</span>
          </button>
        </li>
      {/each}
    </ul>
  {:else if anchor.status !== "resolved"}
    <p id="detail-state">status: {anchor.status}</p>
  {:else}
    <p id="detail-freshness" class="muted">freshness {anchor.context_evidence?.freshness ?? "unavailable"} {anchor.context_evidence?.freshness_reasons?.join(", ")}{#if packet.truncation?.truncated}{" "}· truncated {packet.truncation.reasons.join(", ")}{/if}</p>
    <!-- Reading this line asks for nothing: impact is loaded when its tab is opened. -->
    <p id="impact-line" class="muted">{summaryWords("Impact", view.impact)}</p>
    <!-- The panel lists these: closing it must not hide how complete they are. -->
    <p class="when-closed muted">{summaryWords("Callers", view.callers)}</p>
    <p class="when-closed muted">{summaryWords("Callees", view.callees)}</p>
    {#if snippet?.status === "available"}
      <!-- svelte-ignore a11y_no_noninteractive_tabindex (a scrollable box must be reachable) -->
      <pre id="source" tabindex="0" aria-label="Source of the definition">{snippet.text}</pre>
    {:else}
      <p id="source-state" class="warn">Source not included: {anchor.source_reason ?? snippet?.reason ?? "not reported"}</p>
    {/if}
  {/if}
</section>

{#if resolved}
  <Side id="inspector" label="Definition panel">
    <div class="tabs" role="group" aria-label="Definition views">
      {#each tabs as [id, label]}
        <button id={`tab-${id}`} aria-pressed={tab === id} onclick={() => view.detail.state === "done" && call("set_code_tab", { tab: id, list: view.detail.list })}>{label}</button>
      {/each}
    </div>
    {#if tab === "relations"}
      <Relations {view} {call} />
      <div id="notes">
        <h4>Linked notes</h4>
        {#if !linked}
          <p class="muted">{context?.knowledge?.status ?? "unavailable"} {context?.knowledge?.reason ?? ""}</p>
        {:else}
          <p class="muted">
            {linked.status} {linked.unresolved_reason ?? ""}
            {#if linked.truncated || linked.omitted_by_limit || linked.omitted_by_budget}
              · omitted by limit: {omitted(linked.omitted_by_limit)}, by budget: {omitted(linked.omitted_by_budget)}
            {/if}
          </p>
          <ul>
            {#each linked.bindings as note, i}
              <li class="edge">
                <button id={`linked-${i}`} class="row" {@attach opens(() => openNote(i), inTab("note", "linked", i))}><bdi>{note.record.title}</bdi></button>
                <span class="muted">
                  {note.record.kind} · {note.record.status} · revision {note.record_revision} · {note.relation}
                  · binding {note.freshness} {note.freshness_reason ?? ""} · {note.verification}{#if note.retracted} · retracted{/if}
                </span>
              </li>
            {:else}
              <li class="muted">No linked notes returned. This does not establish that there are none.</li>
            {/each}
          </ul>
        {/if}
      </div>
    {:else if tab === "impact"}
      <Impact {view} {call} />
    {:else}
      <h3>Evidence</h3>
      <p class="mono">{at(anchor.resolved)} <button id="copy-anchor" onclick={() => copy(at(anchor.resolved))}>Copy anchor</button></p>
      <dl>
        <dt>precision</dt><dd>{anchor.context_evidence?.precision ?? "unavailable"}</dd>
        <dt>verification</dt><dd>{context?.verification ?? "unavailable"}</dd>
        <dt>freshness</dt><dd>{anchor.context_evidence?.freshness ?? "unavailable"} {anchor.context_evidence?.freshness_reasons?.join(", ")}</dd>
        <dt>anchor</dt><dd>{context?.anchor?.kind ?? "unavailable"}</dd>
        {#if context?.anchor?.anchor_uncertainty}<dt>uncertainty</dt><dd>{context.anchor.anchor_uncertainty}</dd>{/if}
        <dt>snapshot</dt><dd>{packet.snapshot?.id ?? "unavailable"}</dd>
        <dt>context</dt><dd>{anchor.context?.status} {anchor.context?.reason ?? ""}</dd>
        {#if snippet}
          <dt>source check</dt><dd>{snippet.check ?? "none"} ({snippet.status})</dd>
          <dt>digest</dt><dd class="mono">{snippet.digest ?? "none"} {snippet.digest_algorithm ?? ""}</dd>
          <dt>digest use</dt><dd>{snippet.digest_purpose ?? ""}</dd>
          <dt>bytes</dt><dd>{snippet.returned_range ? `${snippet.returned_range.start}–${snippet.returned_range.end} of ${snippet.requested_range.start}–${snippet.requested_range.end}` : "none"}</dd>
        {/if}
        {#if packet.truncation?.truncated}<dt>truncated</dt><dd>{packet.truncation.reasons.join(", ")}</dd>{/if}
      </dl>
    {/if}
  </Side>
{/if}
