// SPDX-License-Identifier: Apache-2.0
// The area map as graph nodes and lines. Which areas relate is the core's answer;
// this only folds the report's rows and applies the window's filters.

export interface Filters { hidden: Set<string>; calls: boolean; references: boolean; candidates: boolean; search: string }
export interface GraphNode { id: string; label: string; group: string; definitions: number; match: boolean }
export interface Line { a: string; b: string; weight: number; toA: boolean; toB: boolean; candidate: boolean }
export type Empty = "incompatible" | "no-areas" | "all-hidden" | "no-proven" | "none-between" | "lines-hidden" | null;
export interface Model { nodes: GraphNode[]; lines: Line[]; groups: string[]; unlisted: number; empty: Empty }

export function groupOf(area: string): string {
  return area.split("/").slice(0, -1).join("/") || area;
}

export function labelOf(area: string): string {
  return area.split("/").slice(-2).join("/");
}

export function model(map: any, filters: Filters): Model {
  const areas: any[] = map.areas ?? [];
  const listed = new Set<string>(areas.map((x) => x.area));
  const size = new Map<string, number>();
  for (const id of listed) size.set(groupOf(id), (size.get(groupOf(id)) ?? 0) + 1);
  // Counted over every area, so hiding a group does not reorder the rest.
  const groups = [...size.keys()].sort((x, y) => size.get(y)! - size.get(x)! || (x < y ? -1 : 1));
  const search = filters.search.toLowerCase();
  const nodes: GraphNode[] = areas
    .filter((x) => !filters.hidden.has(groupOf(x.area)))
    .map((x) => ({
      id: x.area,
      label: labelOf(x.area),
      group: groupOf(x.area),
      definitions: x.definitions,
      match: x.area.toLowerCase().includes(search),
    }));
  const shown = new Set(nodes.map((n) => n.id));

  const incompatible = map.graph_proof === "incompatible";
  const links: any[] = incompatible ? [] : (map.links ?? []);
  const candidates: any[] = incompatible || !filters.candidates ? [] : (map.candidate_links ?? []);
  let unlisted = 0;
  let listedLinks = 0;
  const lines = new Map<string, Line>();
  // One line per unordered pair; none when an end is cut from the report or hidden.
  const lineOf = (from: string, to: string, candidate: boolean): Line | undefined => {
    if (!shown.has(from) || !shown.has(to)) return;
    const [a, b] = from < to ? [from, to] : [to, from];
    const key = `${a}\0${b}`;
    let line = lines.get(key);
    if (!line) lines.set(key, (line = { a, b, weight: 0, toA: false, toB: false, candidate }));
    return line;
  };
  for (const link of links) {
    if (!listed.has(link.from) || !listed.has(link.to)) {
      unlisted++;
      continue;
    }
    listedLinks++;
    if (!(link.kind === "CALLS" ? filters.calls : filters.references)) continue;
    const line = lineOf(link.from, link.to, false);
    if (!line) continue;
    line.weight += link.count;
    if (link.to === line.b) line.toB = true;
    else line.toA = true;
  }
  const proven = lines.size;
  // After the proven rows, so a candidate only fills a pair that has none shown.
  for (const guess of candidates) {
    if (!listed.has(guess.from) || !listed.has(guess.to)) unlisted++;
    else lineOf(guess.from, guess.to, true);
  }

  const empty: Empty = incompatible
    ? "incompatible"
    : !areas.length
      ? "no-areas"
      : !nodes.length
        ? "all-hidden"
        : map.completeness?.proven_total === 0
          ? "no-proven"
          : !links.length
            ? "none-between"
            : // With every relation leading outside the report, no filter is to blame.
              !proven && listedLinks
              ? "lines-hidden"
              : null;
  return { nodes, lines: [...lines.values()], groups, unlisted, empty };
}

export const EMPTY_TEXT: Record<Exclude<Empty, null>, string> = {
  incompatible: "Withheld: graph_proof incompatible.",
  "no-areas": "No areas in this report.",
  "all-hidden": "All nodes are hidden by the filters.",
  "no-proven": "This report has no proven links.",
  "none-between": "No proven links between folders at this depth.",
  "lines-hidden": "Proven relations are hidden by the filters.",
};
