// SPDX-License-Identifier: Apache-2.0
// The rules of the one unsaved note. No check of a name or of a note's text: that is the core's.
import type { Panel } from "./types";

export type Draft = {
  note: { kind: "update"; path: string; expected_hash: string } | { kind: "create"; zone: string; name: string };
  /** What the editor holds, with LF line ends. */
  text: string;
  /** The text as the core last had it, line ends included. */
  original: string;
  /** The id of the write that is not answered yet. */
  sent: number | null;
};

export const TEMPLATE = "---\nprojects: \n---\n\n# \n";

export const fromDisk = (content: string) => content.replace(/\r\n?/g, "\n");

// shortcut: a file that mixes line ends is saved all CRLF, until someone needs them kept apart.
export const toDisk = (text: string, original: string) => (original.includes("\r\n") ? text.replace(/\n/g, "\r\n") : text);

export const startEdit = (note: { path: string; hash: string; content: string }): Draft =>
  ({ note: { kind: "update", path: note.path, expected_hash: note.hash }, text: fromDisk(note.content), original: note.content, sent: null });

export const newDraft = (): Draft =>
  ({ note: { kind: "create", zone: "Scratch", name: "" }, text: TEMPLATE, original: TEMPLATE, sent: null });

export const dirty = (d: Draft) => d.text !== fromDisk(d.original) || (d.note.kind === "create" && d.note.name !== "");

// What leaves the editor where it is. Anything not named here, new commands included, leaves it.
const stays = ["set_dirty", "vault_show", "vault_tree", "show_map", "again", "cancel", "reload", "set_animation"];

export function keeps(command: string, args?: Record<string, unknown>): boolean {
  if (command === "vault_write") return ["create", "update"].includes((args?.note as { kind?: string } | undefined)?.kind ?? "");
  return stays.includes(command);
}

/** Whether to ask before this command: it would take unsaved text off the screen. */
export const held = (command: string, args: Record<string, unknown> | undefined, d: Draft | null) =>
  !!d && dirty(d) && !keeps(command, args);

/** The draft after a snapshot; the same object when the snapshot changes nothing. */
export function settle(d: Draft, writeId: number, write: Panel, note: Panel): Draft {
  if (d.sent !== null) {
    if (writeId !== d.sent || write.state === "queued" || write.state === "loading") return d;
    if (write.state !== "done") return { ...d, sent: null };
    return {
      note: { kind: "update", path: write.data.path, expected_hash: write.data.hash },
      text: d.text, original: toDisk(d.text, d.original), sent: null,
    };
  }
  // The core may have rewritten what was saved: its text is taken while nothing is typed.
  const read = note.state === "done" ? note.data : null;
  if (d.note.kind !== "update" || !read || read.truncated || read.path !== d.note.path ||
    read.hash !== d.note.expected_hash || read.content === d.original || dirty(d)) return d;
  return { ...d, text: fromDisk(read.content), original: read.content };
}
