// SPDX-License-Identifier: Apache-2.0
// The words for a panel state. Backend labels are shown as they come; these are only for
// the states the adapter itself adds.
import type { IndexState, Panel } from "./types";

export const stateWords: Record<string, string> = {
  idle: "",
  queued: "Queued",
  loading: "Loading",
  cancelled: "Cancelled",
  "timed-out": "Timed out",
};

export function indexWords(index: IndexState): string {
  switch (index.kind) {
    case "fresh": return "fresh";
    case "not-applicable": return "";
    case "stale": return `stale: ${index.reasons.join(", ")}`;
    // The core's own tokens (freshness status, error kind), not sentences of the viewer's.
    case "no-index": return "no-index";
    case "unavailable": return `unavailable: ${index.reasons.join(", ")}`;
    case "schema-older": return "schema_outdated";
    case "schema-newer": return "schema_ahead";
    case "unknown": return `${index.status}: ${index.reasons.join(", ")}`;
  }
}

/** The state of a project's index, for the line that names it. */
export const statusWords = (p: Panel) =>
  p.state === "done" ? indexWords(p.index) : p.state === "failed" ? p.error : stateWords[p.state];

/** The map when its index state lets areas be listed, else null. */
export const listedMap = (p: Panel) =>
  p.state === "done" && p.data && ["fresh", "stale", "unknown"].includes(p.index.kind) ? p.data : null;

/** Coverage counts from the core; a bounded traversal does not establish an exact total. */
export function coverageWords(completeness: { covered?: unknown; total?: unknown; total_exact?: unknown } | null | undefined): string | null {
  if (!completeness || (completeness.covered == null && completeness.total == null)) return null;
  const count = (value: unknown) => typeof value === "number" && Number.isSafeInteger(value) && value >= 0 ? String(value) : "unavailable";
  const total = count(completeness.total);
  const totalWords = total === "unavailable" ? total
    : completeness.total_exact === false ? `at least ${total}`
    : completeness.total_exact !== undefined && completeness.total_exact !== true ? `${total} (total exactness unavailable)`
    : total;
  return `${count(completeness.covered)} of ${totalWords}`;
}

/** One line for a report in the middle: its state until it answers, then the core's verdict
 *  and completeness, and what limits them. It asks for nothing. */
export function summaryWords(label: string, panel: Panel): string {
  if (panel.state === "idle") return `${label}: not requested`;
  if (panel.state === "failed") return `${label}: ${panel.error}`;
  if (panel.state !== "done") return `${label}: ${stateWords[panel.state]}`;
  const data = panel.data;
  if (!data) return `${label}: unavailable. ${indexWords(panel.index)}`;
  const freshness = data.freshness?.status ?? "unavailable";
  const parts = [
    data.verdict,
    data.completeness?.status ?? "unavailable",
    freshness === "fresh" ? "" : `freshness: ${freshness} ${data.freshness?.reasons?.join(", ") ?? ""}`.trim(),
    data.truncated ? "truncated" : "",
  ];
  return `${label}: ${parts.filter(Boolean).join(" · ")}`;
}

export const shown = (v: unknown) => (Array.isArray(v) ? (v.length ? v.join(", ") : "[]") : String(v));
export const fields = (data: object, skip: string[] = []) => Object.entries(data).filter(([key]) => !skip.includes(key));
/** A vault answer that leaves something out: it is shown, never folded away. */
export const incomplete = (d: any) => d.complete === false || !!d.omitted || !!d.outside_zones_total || !!d.conflicts?.length;

/** Up and Down step through the note rows inside `scope`. */
export function stepRows(event: KeyboardEvent, scope: string) {
  const step = event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : 0;
  if (!step) return;
  const all = [...document.querySelectorAll<HTMLElement>(`${scope} .v-row`)];
  const next = all[all.indexOf(event.target as HTMLElement) + step];
  if (next) {
    event.preventDefault();
    next.focus();
  }
}

export const busy = (p: Panel) => p.state === "loading" || p.state === "queued";

/** Where an edge's call is: the core sends the file and a byte range, no caller name. */
export const callSite = (edge: any) =>
  edge.caller_span ? `${edge.caller_path} bytes ${edge.caller_span[0]}–${edge.caller_span[1]}` : edge.caller_path;

/** Move focus once the page shows the element: an answer can arrive several frames later. */
export function focusLater(selector: string, frames = 120) {
  requestAnimationFrame(() => {
    const element = document.querySelector<HTMLElement>(selector);
    if (element?.getClientRects().length) element.focus();
    else if (frames > 0) focusLater(selector, frames - 1);
  });
}

/** The status in the core's one token, for a row too narrow for its reasons. */
export const indexToken = (p: Panel) => statusWords(p).split(":")[0];

// Without these steps nothing on the page works, so they are not folded away.
const blocking = ["no-index", "unavailable", "schema-older", "schema-newer"];

/** The one warning block above the page: an index that is not fresh, a failed graph proof, or
 *  both. `guide` is the core's repair for the index; the proof's own is in `proof`. */
export function warningBlock(status: Panel, map: Panel, drawn: Panel = map) {
  const answered = status.state === "done" ? status : null;
  const index = answered && !["fresh", "not-applicable"].includes(answered.index.kind) ? answered.index : null;
  // The proof and its command are of the drawn map, which can be the last one; the index
  // repair never comes from that one.
  const data = drawn.state === "done" ? (drawn.data as any) : null;
  const incompatible = data?.graph_proof === "incompatible";
  if (!index && !incompatible) return null;
  // Without a repair of its own the map's can be the proof's, which the proof part shows.
  const repair = index ? (answered!.repair ?? (map.state === "done" ? map.repair : null)) : null;
  return {
    index: index ? indexWords(index) : null,
    kind: index?.kind ?? null,
    open: !!index && blocking.includes(index.kind),
    guide: repair?.condition === "graph_proof_incompatible" ? null : repair,
    proof: incompatible
      ? { action: ((data.next_actions ?? []) as any[]).find((a) => a.condition === "graph_proof_incompatible") ?? null }
      : null,
  };
}
