// SPDX-License-Identifier: Apache-2.0
// The area map as graph nodes and lines. Which areas relate is the core's answer;
// this only folds the report's rows and applies the window's filters.

export interface Filters { hidden: Set<string>; calls: boolean; references: boolean; candidates: boolean; search: string }
/** What the window keeps of the Graph view while one project is open. */
export interface GraphUi extends Filters { view: "list" | "graph"; selected: string | null; open: boolean; refocus: boolean }
export const freshUi = (): GraphUi => ({
  view: "list", selected: null, open: true, refocus: false,
  hidden: new Set(), calls: true, references: true, candidates: false, search: "",
});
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

export interface ViewBox { x: number; y: number; w: number; h: number }
/** A node with its label, as a rectangle around `x`,`y`. */
export interface Box { x: number; y: number; hw: number; hh: number }

const PAD = 24;
/** Fit never enlarges beyond this, so a lone node does not fill the canvas. */
const MAX_FIT = 1.25;

/** The view box, shaped like the canvas, that holds every point. */
export function fit(points: { x: number; y: number }[], width: number, height: number): ViewBox {
  const cw = width || 800;
  const ch = height || 600;
  if (!points.length) return { x: -cw / 2, y: -ch / 2, w: cw, h: ch };
  const xs = points.map((p) => p.x);
  const ys = points.map((p) => p.y);
  const [left, right, top, bottom] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
  // Graph units per canvas pixel.
  const unit = Math.max((right - left + 2 * PAD) / cw, (bottom - top + 2 * PAD) / ch, 1 / MAX_FIT);
  const w = cw * unit;
  const h = ch * unit;
  return { x: (left + right - w) / 2, y: (top + bottom - h) / 2, w, h };
}

/** `factor` over 1 zooms in; the graph point `x`,`y` stays where it was on screen. */
export function zoomAt(box: ViewBox, x: number, y: number, factor: number): ViewBox {
  const w = Math.min(16000, Math.max(160, box.w / factor));
  const by = w / box.w;
  return { x: x - (x - box.x) * by, y: y - (y - box.y) * by, w, h: box.h * by };
}

/** Drops a pick and hidden groups the report on screen no longer has. */
export function prune(selected: string | null, hidden: Set<string>, map: any): { selected: string | null; hidden: Set<string> } {
  const areas: string[] = (map.areas ?? []).map((x: any) => x.area);
  const groups = new Set(areas.map(groupOf));
  const kept = [...hidden].filter((g) => groups.has(g));
  return {
    selected: selected !== null && areas.includes(selected) ? selected : null,
    hidden: kept.length === hidden.size ? hidden : new Set(kept),
  };
}

/** One pass that pushes overlapping rectangles apart, along the axis that needs less. */
export function separate(boxes: Box[]): void {
  for (let i = 0; i < boxes.length; i++) {
    for (let j = i + 1; j < boxes.length; j++) {
      const a = boxes[i];
      const b = boxes[j];
      const dx = b.x - a.x;
      const dy = b.y - a.y;
      const ox = a.hw + b.hw - Math.abs(dx);
      const oy = a.hh + b.hh - Math.abs(dy);
      if (ox <= 0 || oy <= 0) continue;
      // Boxes on the same spot still part: the later one goes right or down.
      if (ox / (a.hw + b.hw) < oy / (a.hh + b.hh)) {
        const push = ((dx < 0 ? -ox : ox) / 2) * 0.7;
        a.x -= push;
        b.x += push;
      } else {
        const push = ((dy < 0 ? -oy : oy) / 2) * 0.7;
        a.y -= push;
        b.y += push;
      }
    }
  }
}

/** What the report leaves out of the graph, in the core's own keys where it has them. */
export function notices(map: any, unlisted: number): string[] {
  const rows = (map.omissions ?? []).filter((o: any) => ["areas", "links", "candidate_links"].includes(o.section));
  const lines: string[] = rows.map(
    (o: any) => `${o.section}: ${o.reason}, ${o.omitted_count ?? "Omitted count unavailable"}`,
  );
  if (map.grouping?.depth > 1 && rows.some((o: any) => o.section === "areas")) {
    lines.push("A lower depth folds folders into their parents.");
  }
  if (map.completeness?.proven_complete === false) lines.push("proven_complete: false");
  if (unlisted) lines.push(`${unlisted} relations to folders not in this report are not drawn.`);
  return lines;
}

export interface Spot { x: number; y: number; r: number }
/** A dot on someone else's line reads as connected to it: push it off, sideways. */
export function clearLines(dots: Spot[], lines: [Spot, Spot][]): void {
  for (const [a, b] of lines) {
    const dx = b.x - a.x;
    const dy = b.y - a.y;
    const length = Math.hypot(dx, dy);
    if (!length) continue;
    for (const d of dots) {
      if (d === a || d === b) continue;
      const along = ((d.x - a.x) * dx + (d.y - a.y) * dy) / (length * length);
      if (along <= 0 || along >= 1) continue;
      // The signed distance from the line.
      const off = ((d.x - a.x) * -dy + (d.y - a.y) * dx) / length;
      const short = d.r + 10 - Math.abs(off);
      if (short <= 0) continue;
      const push = (off < 0 ? -short : short) * 0.5;
      d.x += (-dy / length) * push;
      d.y += (dx / length) * push;
    }
  }
}
