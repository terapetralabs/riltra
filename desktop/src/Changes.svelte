<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  import { untrack } from "svelte";
  import { formKey, opens } from "./nav";
  import Side from "./Side.svelte";
  import Waiting from "./Waiting.svelte";
  import type { Panel, View } from "./types";
  import { indexWords } from "./words";

  // Two backend reports, never merged row by row: what the change touches
  // (`riltra_code_changes`) and what could check it (`riltra_change_checks`).
  let { view, call, copy, open }: {
    view: View;
    call: (command: string, args?: Record<string, unknown>) => void;
    copy: (text: string) => void;
    open: (list: number, index: number) => void;
  } = $props();

  let scope = $state<"all" | "unstaged" | "staged" | "compare">("all");
  let base = $state("");

  const asked = $derived(formKey(view));
  $effect(() => {
    asked;
    // Untracked: an unrelated snapshot must not undo what is being picked.
    untrack(() => {
      scope = view.changeset?.scope ?? "all";
      base = view.changeset?.base ?? "";
    });
  });
  function load(event: Event) {
    event.preventDefault();
    if (scope === "compare" && !base.trim()) return;
    call("changes", { scope, base: scope === "compare" ? base : null });
  }

  const changes = $derived(view.changes.state === "done" ? view.changes.data : null);
  const checks = $derived(view.checks.state === "done" ? view.checks.data : null);
  // Definitions are numbered across files, as the adapter counts them.
  const files = $derived.by(() => {
    let n = 0;
    return ((changes?.files ?? []) as any[]).map((file) => ({
      ...file,
      rows: (file.definitions as any[]).map((definition) => ({ ...definition, n: n++ })),
    }));
  });
  const heads = $derived(!!changes && !!checks && changes.head !== checks.head);
  // Without these index facts an empty candidate list means nothing.
  const blind = $derived(
    view.checks.state === "done" && ["no-index", "schema-older", "schema-newer", "unavailable"].includes(view.checks.index.kind),
  );
  const openRow = (index: number) => opens(
    () => view.changes.state === "done" && open(view.changes.list, index),
    () => view.changes.state === "done" &&
      call("new_tab_at", { place: { kind: "open", from: "changes", list: view.changes.list, index } }));
  const loaded = (panel: Panel) => (panel.state === "done" ? new Date(panel.at).toLocaleTimeString() : "");
  const lines = (span: { start_line: number; end_line: number } | null) =>
    span ? (span.start_line === span.end_line ? `line ${span.start_line}` : `lines ${span.start_line}–${span.end_line}`) : "removed";
  const freshness = (report: any) =>
    `${report.index_freshness.status}${report.index_freshness.reasons.length ? ` (${report.index_freshness.reasons.join(", ")})` : ""}`;
</script>

{#snippet limitRows()}
  {#each checks.coverage_limits as l}
    <li class="edge">{l.limit} × {l.count}{#if l.paths.length}{" "}<span class="muted mono">{l.paths.join(", ")}</span>{/if}</li>
  {/each}
{/snippet}

<div class="changes cols">
  <div class="col middle">
    <section aria-labelledby="changes-title">
      <h2 id="changes-title" tabindex="-1">Changes</h2>
      <form id="scope-form" onsubmit={load}>
        <label>
          Scope
          <select id="scope" bind:value={scope}>
            <option value="all">all</option>
            <option value="unstaged">unstaged</option>
            <option value="staged">staged</option>
            <option value="compare">compare</option>
          </select>
        </label>
        {#if scope === "compare"}
          <input id="base" aria-label="Base ref" placeholder="Base ref" maxlength="200" bind:value={base} />
        {/if}
        <button id="load-changes">Load</button>
      </form>

      {#if heads}
        <p id="heads" class="warn">HEAD differs between the two reports. <button onclick={() => call("reload")}>Reload data</button></p>
      {/if}

      <h3>Touched definitions</h3>
      {#if view.changes.state !== "done"}
        <Waiting panel={view.changes} name="changes" label="Changes" {call} />
      {:else if changes}
        <p id="changes-state" class="muted">
          scope {changes.scope}{changes.base ? ` ${changes.base}` : ""} · {changes.total_files} files{changes.truncated ? ", list truncated" : ""}
          · index_freshness: {freshness(changes)} · loaded {loaded(view.changes)}
        </p>
        {#if view.changes.index.kind !== "fresh" && view.changes.index.kind !== "stale"}
          <p class="warn">{indexWords(view.changes.index)}. Files and definitions come from Git; caller counts are not available.</p>
        {/if}
        {#if files.length === 0}<p>No changed files in this scope.</p>{/if}
        <ul id="files">
          {#each files as file (file.path)}
            <li class="edge">
              <span class="mono">{file.old_path ? `${file.old_path} → ` : ""}{file.path}</span>
              <span class="muted">{file.status} · change {file.change} · symbols {file.symbols}{file.reason ? ` · ${file.reason}` : ""}</span>
              <ul>
                {#each file.rows as row (row.n)}
                  <li>
                    {#if row.new_span}
                      <button id={`touched-${row.n}`} class="row" {@attach openRow(row.n)}>
                        <span class="mono">{row.name}</span>
                        <span class="muted">{row.kind} · {row.change} · {lines(row.new_span)} · {row.callers ? `inbound_edges ${row.callers.inbound_edges}` : `callers: ${row.callers_reason}`}</span>
                      </button>
                    {:else}
                      <p><span class="mono">{row.name}</span> <span class="muted">{row.kind} · {row.change} · was {lines(row.old_span)} · {row.callers ? `inbound_edges ${row.callers.inbound_edges}` : `callers: ${row.callers_reason}`}</span></p>
                    {/if}
                  </li>
                {/each}
              </ul>
            </li>
          {/each}
        </ul>
        <p class="muted">{changes.disclaimer}</p>
      {/if}
    </section>

    <section aria-label="Test candidates">
      <h3>Test candidates</h3>
      {#if view.checks.state !== "done"}
        {#if view.checks.state === "queued" && view.changes.state === "loading"}<p class="muted">Waiting behind Changes.</p>{/if}
        <Waiting panel={view.checks} name="checks" label="Test candidates" {call} />
      {:else if checks}
        <p id="checks-state" class="muted">index_freshness: {freshness(checks)} · graph_proof: {checks.graph_proof} · loaded {loaded(view.checks)}</p>
        {#if checks.coverage_limits.length || checks.omissions.length}
          <ul class="when-closed warn">
            {@render limitRows()}
            {#each checks.omissions as o}
              <li class="edge">{o.section}: {o.reason}, {o.omitted_count ?? "Omitted count unavailable"}</li>
            {/each}
          </ul>
        {/if}
        {#if checks.test_candidates.length === 0}
          <p id="no-candidates" class="warn">
            {#if blind}Test candidates unavailable. {indexWords(view.checks.index)}.{:else}No test candidates returned.{/if}
          </p>
        {/if}
        <ul id="candidates-list">
          {#each checks.test_candidates as t}
            <li class="edge">
              <span class="mono">{t.path}</span>
              <span class="muted">{t.state} · basis {t.basis}</span>
              <ul>
                {#each t.reasons as r}
                  <li class="muted">{r.basis} from {r.source.type} <span class="mono">{r.source.path}{r.source.name ? ` ${r.source.name}` : ""}</span>: {r.detail}</li>
                {/each}
              </ul>
            </li>
          {/each}
        </ul>
        <p id="disclaimer">{checks.disclaimer}</p>
      {/if}
    </section>
  </div>

  <Side label="Coverage">
    <h4>Coverage</h4>
    {#if checks}
      <p id="traversed">traversed_definitions {checks.changed.traversed_definitions} of total_definitions {checks.changed.total_definitions}</p>
      <ul id="limits">{@render limitRows()}</ul>
      <h4>Omissions</h4>
      {#each checks.omissions as o}
        <p>{o.section}: {o.reason}, {o.omitted_count ?? "Omitted count unavailable"}</p>
      {:else}<p class="muted">None reported.</p>{/each}
      <h4>Project instructions</h4>
      {#each checks.instructions as i}
        <p><span class="mono">{i.path}:{i.line}</span><br />{i.text}<br /><span class="muted">{i.state} · {i.basis}</span></p>
      {:else}<p class="muted">None quoted.</p>{/each}
      <h4>Commands</h4>
      {#each checks.next_actions as action}
        {@const command = typeof action.command === "string" ? action.command : null}
        {#if command}
          <p class="command"><code>{command}</code> <button onclick={() => copy(command)}>Copy PowerShell command</button></p>
        {/if}
      {/each}
      <p class="muted">Riltra Desktop runs no command and no test.</p>
    {:else}
      <p class="muted">Shown with the test candidates.</p>
    {/if}
  </Side>
</div>
