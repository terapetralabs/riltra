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
    case "stale": return `stale: ${index.reasons.join(", ")}`;
    case "no-index": return "No index for this repository";
    case "schema-older": return "Index schema is older than this viewer";
    case "schema-newer": return "Index schema is newer than this viewer";
    case "unknown": return `${index.status} (unknown to this viewer): ${index.reasons.join(", ")}`;
  }
}

export const busy = (p: Panel) => p.state === "loading" || p.state === "queued";

/** Move focus once the page has rendered the element. */
export const focusLater = (selector: string) =>
  requestAnimationFrame(() => document.querySelector<HTMLElement>(selector)?.focus());
