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
