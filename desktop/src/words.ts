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
    case "no-index": return "No index for this repository";
    case "unavailable": return `Index facts unavailable: ${index.reasons.join(", ")}`;
    case "schema-older": return "Index schema is older than this viewer";
    case "schema-newer": return "Index schema is newer than this viewer";
    case "unknown": return `${index.status} (unknown to this viewer): ${index.reasons.join(", ")}`;
  }
}

export const busy = (p: Panel) => p.state === "loading" || p.state === "queued";

/** Where an edge's call is: core 0.4.3 sends the file and a byte range, no caller name. */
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
