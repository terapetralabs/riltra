// SPDX-License-Identifier: Apache-2.0
// What the Knowledge view reads out of the answers it is given.
import type { NoteQuery, Panel } from "./types";

/** The binding `id` among the notes of the definition on screen, which may be another one by now. */
export function bindingOf(detail: Panel, id: number | null): any | null {
  if (id == null || detail.state !== "done") return null;
  const bindings: any[] = detail.data?.anchors?.[0]?.context?.data?.knowledge?.bindings?.bindings ?? [];
  return bindings.find((binding) => binding.binding_id === id) ?? null;
}

/** True while the definition is on its way; only then a missing binding says nothing yet. */
export const definitionPending = (detail: Panel): boolean =>
  detail.state === "queued" || detail.state === "loading";

/** What an empty answer means, or `null` if it lists notes. Generation 0 is a store never written. */
export function notesEmpty(data: any, query: NoteQuery): string | null {
  if (data.result.hits.length) return null;
  if (data.generation === 0) return "No notes recorded for this repository yet";
  const included = (["archived", "superseded", "retracted"] as const).filter((status) => query[status]);
  const filters = [
    query.kind ? `kind ${query.kind}` : "",
    included.length ? `including ${included.join(", ")}` : "",
  ].filter(Boolean);
  return filters.length ? `No notes match (${filters.join("; ")})` : "No notes match";
}

/** Words for the errors that have their own; `null` keeps the usual panel pattern. */
export const noteError = (error: string): string | null =>
  error === "store_missing"
    ? "No knowledge recorded for this repository yet"
    : error === "conflict"
      ? "Notes changed since this list was loaded"
      : null;

/** Why a record search is not sent: `""` for nothing typed, a message for one too long,
 *  `null` when it may go. A path is compared byte for byte: it is not trimmed. */
export function searchRefusal(text: string, by: "text" | "path"): string | null {
  if (by === "path" ? text === "" : !text.trim()) return "";
  if (by === "path") return new TextEncoder().encode(text).length > 4096 ? "Path is longer than 4096 bytes." : null;
  return [...text.trim()].length > 200 ? "Search text is longer than 200 characters." : null;
}
