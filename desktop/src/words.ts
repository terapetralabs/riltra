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
