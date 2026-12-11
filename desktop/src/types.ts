// SPDX-License-Identifier: Apache-2.0
// Mirrors `View` in src-tauri/src/session.rs and the parts of `riltra_project_map` shown.

export type IndexState =
  | { kind: "fresh" | "no-index" | "schema-older" | "schema-newer" | "not-applicable" }
  | { kind: "stale"; reasons: string[] }
  | { kind: "unavailable"; reasons: string[] }
  | { kind: "unknown"; status: string; reasons: string[] };

export type Panel =
  | { state: "idle" | "queued" | "loading" | "cancelled" | "timed-out" }
  | { state: "done"; list: number; at: number; index: IndexState; data: any }
  | { state: "failed"; error: string; message: string };

export type FolderState =
  | { state: "queued" | "checking" | "ready" | "empty" | "cancelled" | "timed-out" }
  | { state: "unavailable"; cause: string }
  | { state: "failed"; error: string; message: string };

export interface NoteQuery {
  text: string;
  by: "text" | "path";
  kind: "decision" | "constraint" | "benchmark" | null;
  archived: boolean;
  superseded: boolean;
  retracted: boolean;
}

export type NoteFilters = Pick<NoteQuery, "kind" | "archived" | "superseded" | "retracted">;

export interface View {
  seq: number;
  folder_path: string;
  folder_origin: string;
  folder: FolderState;
  core_version: string;
  repos: { name: string; root: string }[];
  repo: string | null;
  status: Panel;
  map: Panel;
  query: { text: string; mode: "name" | "words" } | null;
  search: Panel;
  detail: Panel;
  callers: Panel;
  callees: Panel;
  impact: Panel;
  changeset: { scope: "all" | "unstaged" | "staged" | "compare"; base: string | null } | null;
  changes: Panel;
  checks: Panel;
  note_query: NoteQuery | null;
  notes: Panel;
  note: Panel;
  outbound: Panel;
  inbound: Panel;
  note_binding: number | null;
}

export interface Area {
  area: string;
  files: number;
  languages: string[];
  definitions: number;
  entry_points: { path: string; line: number | null; col: number | null; name: string | null; basis: string }[];
  hubs: { path: string; line: number; col: number; name: string | null; kind: string; inbound_proven: number }[];
  proven_in: number | null;
  proven_out: number | null;
  proven_internal: number | null;
  candidate_internal: number | null;
  unresolved_calls: number | null;
}
