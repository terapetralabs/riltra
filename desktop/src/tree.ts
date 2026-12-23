// SPDX-License-Identifier: Apache-2.0
// The folders of a zone, read from the note paths the core listed. `index` is the row in that
// list, which is what a click names. A folder without notes has no path and does not appear.
export type TreeRow =
  | { path: string; name: string; index: number }
  | { path: null; name: string; key: string; items: TreeRow[] };

export function folders(zone: string, notes: { path: string; title: string }[]): TreeRow[] {
  const root: TreeRow[] = [];
  const made = new Map<string, TreeRow[]>([[zone, root]]);
  notes.forEach((note, index) => {
    const parts = note.path.split("/");
    let key = parts[0];
    let items = root;
    for (const name of parts.slice(1, -1)) {
      key += `/${name}`;
      let next = made.get(key);
      if (!next) {
        next = [];
        made.set(key, next);
        items.push({ path: null, name, key, items: next });
      }
      items = next;
    }
    items.push({ path: note.path, name: note.title, index });
  });
  return root;
}

/** Whether the open note has a row in the tree: listed, with its zone and folders unfolded. */
export function noteOnScreen(path: string, zones: Record<string, boolean>, closed: Record<string, boolean>, listed: string[]): boolean {
  const parts = path.split("/");
  return !!zones[parts[0]] && listed.includes(path) &&
    !parts.slice(0, -1).some((_, i) => i > 0 && closed[parts.slice(0, i + 1).join("/")]);
}

/** The one row of the notes that stands for what the middle shows: the heading where no row
 *  below it does, the open note, all zones or a zone. `null` away from the notes. */
export function notesRow(
  view: { screen: string; vault_path: string | null; vault_query: { text: string | null; zone: string | null } },
  status: boolean,
  noteShown: boolean,
): string | null {
  if (view.screen !== "vault") return null;
  if (!status || (view.vault_path ? !noteShown : !!view.vault_query.text)) return "heading";
  return view.vault_path ? "note" : (view.vault_query.zone ?? "all");
}
