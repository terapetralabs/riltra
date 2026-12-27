// SPDX-License-Identifier: Apache-2.0
// The area map as graph nodes and lines. Which areas relate is the core's answer;
// this only folds the report's rows, applies the window's filters and works out where to draw.
import { forceLink, forceManyBody, forceSimulation, forceX, forceY } from "d3-force";

export interface Filters { hidden: Set<string>; calls: boolean; references: boolean; candidates: boolean; search: string }
/** What the window keeps of the Graph view while one project is open. */
export interface GraphUi extends Filters {
  view: "list" | "graph"; selected: string | null; refocus: boolean;
  /** This visit opened on a remembered map: nothing of the Overview animates in. */
  recalled: boolean;
  /** Where the reader left the view; `null` follows the layout. `frame` says which report it was set on. */
  camera: Camera | null; frame: string; places: Map<string, { x: number; y: number }>;
  /** The window size the places were made for. */
  sized: string;
  /** Where to return when the card closes; `camera: null` there means follow the layout. */
  before: { camera: Camera | null } | null;
  /** Whether the details panel, the filter popover and the folder list are open. */
  panel: boolean; filter: boolean; legend: boolean;
}
export const freshUi = (): GraphUi => ({
  view: "graph", selected: null, refocus: false, recalled: false, camera: null, frame: "", places: new Map(), sized: "", before: null,
  panel: false, filter: false, legend: false,
  hidden: new Set(), calls: true, references: true, candidates: false, search: "",
});
export interface GraphNode { id: string; label: string; group: string; definitions: number; match: boolean }
export interface Line { a: string; b: string; weight: number; toA: boolean; toB: boolean; candidate: boolean }
export type Empty = "incompatible" | "no-areas" | "all-hidden" | "no-proven" | "none-between" | "lines-hidden" | null;
export interface Model { nodes: GraphNode[]; lines: Line[]; groups: string[]; unlisted: number; empty: Empty }

export function groupOf(area: string): string {
  return area.split("/").slice(0, -1).join("/") || area;
}

/** The shortest ending of each path that no other area ends with. */
export function shortLabels(areas: string[]): string[] {
  return areas.map((area) => {
    const parts = area.split("/");
    for (let n = 1; n < parts.length; n++) {
      const end = parts.slice(-n).join("/");
      if (!areas.some((other) => other !== area && (other === end || other.endsWith(`/${end}`)))) return end;
    }
    return area;
  });
}

export function model(map: any, filters: Filters): Model {
  const areas: any[] = map.areas ?? [];
  const listed = new Set<string>(areas.map((x) => x.area));
  const size = new Map<string, number>();
  for (const id of listed) size.set(groupOf(id), (size.get(groupOf(id)) ?? 0) + 1);
  // Counted over every area, so hiding a group does not reorder the rest.
  const groups = [...size.keys()].sort((x, y) => size.get(y)! - size.get(x)! || (x < y ? -1 : 1));
  const search = filters.search.toLowerCase();
  // Named over every area, so hiding a group does not rename the rest.
  const names = shortLabels(areas.map((x) => x.area));
  const nodes: GraphNode[] = areas
    .map((x, i) => ({
      id: x.area,
      label: names[i],
      group: groupOf(x.area),
      definitions: x.definitions,
      match: x.area.toLowerCase().includes(search),
    }))
    .filter((n) => !filters.hidden.has(n.group));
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

/** A node with its label, as a rectangle around `x`,`y`. */
export interface Box { x: number; y: number; hw: number; hh: number }

/** What a stored camera was set on: the depth and the set of areas, hidden ones too. */
export function frameOf(map: any, depth: number): string {
  return [depth, ...(map.areas ?? []).map((x: any) => x.area).sort()].join("\n");
}

/** How far from a dot's centre a card has to stay, with its label. */
export interface Reach { left: number; right: number; up: number; down: number }
const hides = (rect: Rect, d: { x: number; y: number; r: number }) =>
  Math.hypot(d.x - Math.max(rect.left, Math.min(d.x, rect.right)), d.y - Math.max(rect.top, Math.min(d.y, rect.bottom))) < d.r;

/** Where a `w` by `h` card goes: right of its dot, left, above or below, the first that hides
 *  neither the dot nor a neighbour, else the one that hides the fewest; `cover` is how much of
 *  the canvas the panel hides on the right. */
export function cardSpot(dot: { x: number; y: number; r: number; reach?: Reach }, width: number, height: number, w: number, h: number,
  cover: number, others: Spot[] = []) {
  const reach = dot.reach ?? { left: dot.r, right: dot.r, up: dot.r + 22, down: dot.r + 22 };
  const spot = (left: number, top: number) => ({
    left: Math.max(8, Math.min(left, width - cover - 8 - w)),
    top: Math.max(8, Math.min(top, height - h - 8)),
  });
  const right = dot.x + reach.right + 14;
  const left = dot.x - reach.left - 14 - w;
  const above = dot.y - reach.up - h;
  const below = dot.y + reach.down;
  // The usual place on each side first, then the same sides with the card slid along.
  const tops = [dot.y - 30, dot.y - h + 30, dot.y - h / 2];
  const lefts = [dot.x - w / 2, dot.x - 20, dot.x - w + 20];
  const spots = [0, 1, 2].flatMap((i) => [spot(right, tops[i]), spot(left, tops[i]), spot(lefts[i], above), spot(lefts[i], below)]);
  const cost = ({ left, top }: { left: number; top: number }) => {
    const card = { left, top, right: left + w, bottom: top + h };
    return (hides(card, dot) ? 1000 : 0) + others.filter((other) => hides(card, other)).length;
  };
  const costs = spots.map(cost);
  return spots[costs.indexOf(Math.min(...costs))];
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

/** Where the graph is drawn: screen = world * k + x,y. */
export interface Camera { x: number; y: number; k: number }

const clampK = (k: number) => Math.min(5, Math.max(0.1, k));

/** The camera that shows every point in a canvas of this size. */
export function fitCamera(points: { x: number; y: number }[], width: number, height: number): Camera {
  if (!points.length) return { x: width / 2, y: height / 2, k: 1 };
  const xs = points.map((p) => p.x);
  const ys = points.map((p) => p.y);
  const [left, right, top, bottom] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
  // 80 px of padding left and right, 60 px above and below.
  const k = clampK(Math.min(2, (width - 160) / (right - left || 1), (height - 120) / (bottom - top || 1)));
  return { x: width / 2 - ((left + right) / 2) * k, y: height / 2 - ((top + bottom) / 2) * k, k };
}

/** `factor` over 1 zooms in; the screen point `sx`,`sy` keeps showing the same spot. */
export function zoomCamera(c: Camera, sx: number, sy: number, factor: number): Camera {
  const k = clampK(c.k * factor);
  const by = k / c.k;
  return { x: sx - (sx - c.x) * by, y: sy - (sy - c.y) * by, k };
}

/** One frame of `dt` seconds towards `to`, which is returned itself on arrival. */
export function easeCamera(from: Camera, to: Camera, dt: number): Camera {
  const part = 1 - Math.exp(-11 * dt);
  const mix = (a: number, b: number) => a + (b - a) * part;
  const next = { x: mix(from.x, to.x), y: mix(from.y, to.y), k: mix(from.k, to.k) };
  const there = Math.abs(to.x - next.x) < 0.5 && Math.abs(to.y - next.y) < 0.5 && Math.abs(to.k - next.k) < 0.001;
  return there ? to : next;
}

/** A label on screen: the dot at `x`,`y` with radius `r`, the text `w` wide, `up` above the dot. */
export interface Tag { id: string; x: number; y: number; r: number; w: number; up: boolean; force: boolean }

export type Side = "down" | "up" | "right" | "left";
export interface Obstacle { id: string; x: number; y: number; r: number }
interface Rect { left: number; top: number; right: number; bottom: number }

export const short = (label: string) => (label.length > 28 ? `${label.slice(0, 27)}…` : label);
/** The pixels a label takes: 12px system text, and its halo. */
export const wide = (label: string) => short(label).length * 6.6 + 6;

/** Half the width and height a dot with its label takes in the layout. */
export const footprint = (label: string, r: number) => ({ hw: Math.max(r, wide(label) / 2) + 5, hh: r + 13 });

function labelRect(tag: Tag, side: Side): Rect {
  const left = side === "right" ? tag.x + tag.r + 4 : side === "left" ? tag.x - tag.r - 4 - tag.w : tag.x - tag.w / 2;
  const top = side === "down" ? tag.y + tag.r + 3 : side === "up" ? tag.y - tag.r - 18 : tag.y - 7.5;
  return { left, top, right: left + tag.w, bottom: top + 15 };
}

/** How much the label of the pointed dot grows. */
export const GROW = 1.17;

/** How the pointed label is drawn: `k` times as large, moved by `x`,`y`, 5px of it away from its
 *  dot, and on the canvas. Below or above it grows from its middle; beside, from the end at the
 *  dot, and only as far as there is room, or it would slide over the dot. */
export function grown(tag: Tag, side: Side, canvas: { width: number; height: number }): { x: number; y: number; k: number } {
  const rect = labelRect(tag, side);
  const room = side === "right" ? canvas.width - rect.left : side === "left" ? rect.right : Infinity;
  const k = Math.max(1, Math.min(GROW, room / tag.w));
  const [hw, hh] = [(tag.w * k) / 2, ((rect.bottom - rect.top) * k) / 2];
  const away = side === "down" ? 5 : side === "up" ? -5 : 0;
  const x = side === "right" ? rect.left + hw : side === "left" ? rect.right - hw : tag.x;
  const into = (at: number, half: number, size: number) => Math.max(half - at, Math.min(0, size - half - at));
  return { x: into(x, hw, canvas.width), y: away + into((rect.top + rect.bottom) / 2 + away, hh, canvas.height), k };
}

/** The labels to show and on which side of their dot. Earlier ones win the space; one that
 *  finds no side free of labels, other dots and the canvas edge waits, unless it is forced.
 *  A forced one takes no room from the rest, so forcing never moves another label: those with
 *  no free side only keep off the other forced ones and their dots, if a side allows it. */
export function placeLabels(tags: Tag[], dots: Obstacle[] = [], canvas?: { width: number; height: number }): Map<string, Side> {
  const placed: Rect[] = [];
  const lit: Rect[] = [];
  const crowded: Tag[] = [];
  const shown = new Map<string, Side>();
  // Two floating dots can close this much of the space between them.
  const clear = 2 * DRIFT;
  const sidesOf = (tag: Tag): Side[] => [tag.up ? "up" : "down", tag.up ? "down" : "up", "right", "left"];
  const fits = (tag: Tag, side: Side, taken: Rect[], others: Obstacle[]) => {
    const at = labelRect(tag, side);
    if (canvas && (at.left < 0 || at.top < 0 || at.right > canvas.width || at.bottom > canvas.height)) return false;
    if (taken.some((p) => at.left < p.right + clear && p.left < at.right + clear && at.top < p.bottom + clear && p.top < at.bottom + clear)) return false;
    return !others.some((d) => d.id !== tag.id && hides(at, { x: d.x, y: d.y, r: d.r + clear }));
  };
  const show = (tag: Tag, side: Side) => {
    shown.set(tag.id, side);
    if (tag.force) lit.push(labelRect(tag, side));
  };
  for (const tag of tags) {
    const free = sidesOf(tag).find((side) => fits(tag, side, placed, dots));
    if (free) {
      placed.push(labelRect(tag, free));
      show(tag, free);
    } else if (tag.force) crowded.push(tag);
  }
  const forced = new Set(tags.filter((t) => t.force).map((t) => t.id));
  const litDots = dots.filter((d) => forced.has(d.id));
  for (const tag of crowded) show(tag, sidesOf(tag).find((side) => fits(tag, side, lit, litDots)) ?? sidesOf(tag)[0]);
  return shown;
}

/** True when more neighbours sit below `y` than above it, so the label goes on top. */
export function labelUp(y: number, others: number[]): boolean {
  return others.reduce((sum, other) => sum + Math.sign(other - y), 0) > 0;
}

/** How far a resting dot floats each way, in pixels. */
const DRIFT = 2.6;
/** How far a resting dot floats from its place at `t` milliseconds. */
export function drift(phase: number, t: number): { dx: number; dy: number } {
  return { dx: Math.sin(t / 1300 + phase) * DRIFT, dy: Math.cos(t / 1700 + phase * 1.3) * DRIFT };
}

/** The end a highlighted line is drawn from: where the relation starts. A guess is never drawn in. */
export function drawFrom(line: Line, hot: string | null): string | null {
  if (line.candidate || (hot !== line.a && hot !== line.b)) return null;
  if (line.toA && line.toB) return hot;
  return line.toB ? line.a : line.b;
}

/** A dot's radius on screen: by its definitions, smaller where many share a small canvas. */
export function dotRadius(definitions: number, count: number, width: number, height: number): number {
  const scale = Math.min(1, Math.max(0.6, Math.sqrt((width * height) / (count * 9000))));
  return Math.min(14, 5 + Math.sqrt(definitions) / 3) * scale;
}

export interface LayoutDot extends Box { id: string; group: string; r: number; fx?: number | null; fy?: number | null }

/** Stretches the dots over a canvas, in its pixels, so that labels keep the room measured for them. */
export function spread(dots: LayoutDot[], width: number, height: number): void {
  // What the fitted camera leaves around the dots.
  const across = Math.max(1, width - 160);
  const down = Math.max(1, height - 150);
  for (const [axis, size] of [["x", across], ["y", down]] as const) {
    const values = dots.map((d) => d[axis]);
    const low = Math.min(...values);
    const span = Math.max(...values) - low;
    for (const d of dots) d[axis] = span ? ((d[axis] - low) / span - 0.5) * size : 0;
  }
  const inside = (boxes: Box[]) => {
    for (const b of boxes) {
      b.x = Math.max(-across / 2, Math.min(across / 2, b.x));
      b.y = Math.max(-down / 2, Math.min(down / 2, b.y));
    }
  };
  for (let i = 0; i < 60; i++) {
    separate(dots);
    inside(dots);
  }
  // Where not every label can fit, the dots still keep clear of each other.
  const discs = dots.map((d) => ({ x: d.x, y: d.y, hw: d.r + 4, hh: d.r + 4 }));
  for (let i = 0; i < 20; i++) {
    separate(discs);
    inside(discs);
  }
  dots.forEach((d, i) => ([d.x, d.y] = [discs[i].x, discs[i].y]));
}

/** Places the dots: folder groups gather on a ring, proven lines pull, then the whole takes the
 *  canvas's shape. Those named in `keep` stay exactly where they are; the rest take the places
 *  they would have in the whole, clear of them. */
export function layout(dots: LayoutDot[], springs: [string, string][], groups: string[], width: number, height: number, heat: number,
  keep: Set<string> = new Set()): void {
  const held = dots.filter((d) => keep.has(d.id)).map((d) => ({ d, x: d.x, y: d.y }));
  if (held.length === dots.length) return;
  const shape = Math.max(0.6, Math.min(2, width / (height || 1)));
  const ring = groups.length > 1 ? 12 * Math.sqrt(dots.length) : 0;
  const anchor = new Map(groups.map((g, i) => {
    const angle = (2 * Math.PI * i) / groups.length;
    return [g, { x: ring * Math.cos(angle), y: ring * Math.sin(angle) }];
  }));
  const byId = new Map(dots.map((d) => [d.id, d]));
  const segments = springs.map(([a, b]): [LayoutDot, LayoutDot] => [byId.get(a)!, byId.get(b)!]);
  forceSimulation<LayoutDot>(dots)
    .stop()
    .force("charge", forceManyBody<LayoutDot>().strength(-40).distanceMax(260))
    .force("link", forceLink<LayoutDot, { source: string | LayoutDot; target: string | LayoutDot }>(
      springs.map(([source, target]) => ({ source, target }))).id((d) => d.id).distance(100).strength(0.25))
    // A label is far wider than it is high: pulling harder sideways gives a layout shaped like the canvas.
    .force("x", forceX<LayoutDot>((d) => anchor.get(d.group)!.x).strength(0.3 / shape))
    .force("y", forceY<LayoutDot>((d) => anchor.get(d.group)!.y).strength(0.022 * shape))
    .force("box", () => {
      clearLines(dots, segments);
      separate(dots);
      separate(dots);
    })
    .alpha(heat)
    .tick(300);
  spread(dots, width, height);
  if (!held.length) return;
  const restore = () => {
    for (const { d, x, y } of held) [d.x, d.y] = [x, y];
  };
  restore();
  for (let i = 0; i < 40; i++) {
    separate(dots);
    restore();
  }
}

/** The camera for a picked dot: closer, and left of centre so its card has room. `room` is what
 *  the panel covers on the right. It comes no closer, and slides, so that the neighbours that
 *  were in sight stay in sight. */
export function focusCamera(dot: { x: number; y: number }, width: number, height: number, room: number, k: number,
  near: { x: number; y: number }[] = []): Camera {
  const across = width - room;
  const xs = [dot.x, ...near.map((p) => p.x)];
  const ys = [dot.y, ...near.map((p) => p.y)];
  const [left, right, top, bottom] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
  // 40 px of margin all round.
  const fits = Math.min((across - 80) / (right - left || 1e-9), (height - 80) / (bottom - top || 1e-9));
  const to = clampK(Math.max(k, Math.min(1.35, fits)));
  // `want` if that keeps both ends inside, else the nearest that does; `want` too if nothing can.
  const slide = (want: number, low: number, high: number, size: number) => {
    const min = 40 - low * to;
    const max = size - 40 - high * to;
    return min <= max + 1e-9 ? Math.max(min, Math.min(max, want)) : want;
  };
  return { k: to, x: slide(across * 0.42 - dot.x * to, left, right, across), y: slide(height / 2 - dot.y * to, top, bottom, height) };
}

/** How far the `i`-th dot has come from the middle, 0 to 1, `elapsed` ms after the view opened. */
export function entry(i: number, elapsed: number): number {
  const part = Math.max(0, Math.min(1, (elapsed - Math.min(600, i * 16)) / 450));
  return 1 - (1 - part) ** 3;
}

/** The radius of a dot's unseen target: 9px wider than the dot, but short of any other dot's
 *  disc, floating included, so it never takes a neighbour's click. Never smaller than the dot. */
export function hitRadius(dot: Spot, dots: Spot[]): number {
  return dots.reduce((most, d) => (d === dot ? most
    : Math.max(dot.r, Math.min(most, Math.hypot(d.x - dot.x, d.y - dot.y) - d.r - 2 * DRIFT))), dot.r + 9);
}

/** Resting dots float only with animation on, for a reader who can see it and is there. */
export const floats = (still: boolean, hidden: boolean, focused: boolean, rested: boolean): boolean =>
  !still && !hidden && focused && !rested;
