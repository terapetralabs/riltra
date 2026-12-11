// SPDX-License-Identifier: Apache-2.0
// The words of the Knowledge view for answers that hold no notes.
import type { NoteQuery } from "./types";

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
