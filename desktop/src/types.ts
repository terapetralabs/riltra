// SPDX-License-Identifier: Apache-2.0
// Mirrors `View` in src-tauri/src/session.rs and the parts of `riltra_project_map` shown.

export type IndexState =
  | { kind: "fresh" | "no-index" | "schema-older" | "schema-newer" | "not-applicable" }
  | { kind: "stale"; reasons: string[] }
  | { kind: "unavailable"; reasons: string[] }
  | { kind: "unknown"; status: string; reasons: string[] };

/** The core's own repair guidance for an index, copied as it came; the viewer words none. */
export interface Repair {
  condition: string;
  message: string | null;
  command: string | null;
}

export type Panel =
  | { state: "idle" | "queued" | "loading" | "cancelled" | "timed-out" }
  | { state: "done"; list: number; at: number; index: IndexState; data: any; repair: Repair | null }
  | { state: "failed"; error: string; message: string; command: string | null };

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

export type Mode = "name" | "words";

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
  /** The map last shown for this project, while the one asked for is not there. */
  last_map: Panel | null;
  /** The folder depth the map is rolled up to, 1 to 4. */
  depth: number;
  query: { text: string; mode: "name" | "words" } | null;
  search: Panel;
  detail: Panel;
  can_go_back: boolean;
  can_go_forward: boolean;
  history_move: number;
  navigation_generation: number;
  location_generation: number;
  code_tab: "relations" | "impact" | "source";
  screen: "overview" | "changes" | "code" | "knowledge" | "vault";
  history_inspector: boolean;
  selected_area: string | null;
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
  vault_status: Panel;
  vault_query: { text: string | null; zone: string | null; project: string | null; offset: number };
  vault_list: Panel;
  vault_path: string | null;
  vault_note: Panel;
  vault_links: Panel;
  /** What the core recorded about the open note. */
  vault_history: Panel;
  /** The one write to the vault: its outcome, and the id the window sent with it. */
  vault_write: Panel;
  vault_write_id: number;
  /** The window's tabs; `label` is what its place was asked about. */
  tabs: { screen: View["screen"]; label: string | null }[];
  active: number;
  /** Every note of a zone (Scratch, Workspace, Wiki), for the folders. */
  vault_tree: Panel[];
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
