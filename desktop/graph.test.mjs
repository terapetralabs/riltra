// SPDX-License-Identifier: Apache-2.0
import assert from "node:assert/strict";
import test from "node:test";
import {
  cardSpot, clearLines, dotRadius, drawFrom, drift, easeCamera, EMPTY_TEXT, entry, fitCamera, floats, focusCamera, frameOf, freshUi,
  footprint, groupOf, grown, hitRadius, labelUp, layout, model, notices, placeLabels, prune, separate, shortLabels, spread, wide, zoomCamera,
} from "./src/graph.ts";

const filters = (change = {}) => ({
  hidden: new Set(),
  calls: true,
  references: true,
  candidates: false,
  search: "",
  ...change,
});
const link = (from, to, kind = "CALLS", count = 1) => ({ from, to, kind, count });
const guess = (from, to) => ({ from, to, name_matches: 1, basis: "candidate-name" });
const report = (areas, links = [], candidates = [], change = {}) => ({
  graph_proof: "current",
  areas: areas.map((area) => ({ area, definitions: 1 })),
  links,
  candidate_links: candidates,
  completeness: { proven_total: links.length },
  ...change,
});
const line = (a, b, weight, toA, toB) => ({ a, b, weight, toA, toB, candidate: false });
const dashed = (a, b) => ({ a, b, weight: 0, toA: false, toB: false, candidate: true });

test("group is the parent folder", () => {
  assert.equal(groupOf("crates/cli/src"), "crates/cli");
  for (const one of [".", "tools"]) assert.equal(groupOf(one), one);
});

test("nodes follow the report, groups go by size then name", () => {
  const got = model(report(["z/one", "app/ui", "app/core", "lib/x"]), filters());
  assert.deepEqual(got.nodes.map((n) => n.id), ["z/one", "app/ui", "app/core", "lib/x"]);
  assert.deepEqual(got.nodes[1], { id: "app/ui", label: "ui", group: "app", definitions: 1, match: true });
  assert.deepEqual(got.groups, ["app", "lib", "z"]);
});

test("calls, references and the reverse direction become one line", () => {
  const map = report(
    ["a", "b"],
    [link("a", "b", "CALLS", 2), link("a", "b", "REFERENCES", 3), link("b", "a", "CALLS", 1)],
  );
  assert.deepEqual(model(map, filters()).lines, [line("a", "b", 6, true, true)]);
  assert.deepEqual(model(map, filters({ references: false })).lines, [line("a", "b", 3, true, true)]);
  assert.deepEqual(model(map, filters({ calls: false })).lines, [line("a", "b", 3, false, true)]);
});

test("a one-way line points at the area it reaches", () => {
  const got = model(report(["a", "b"], [link("b", "a")]), filters());
  assert.deepEqual(got.lines, [line("a", "b", 1, true, false)]);
});

test("a candidate never sits on a proven line", () => {
  const map = report(["a", "b"], [link("a", "b")], [guess("b", "a")]);
  assert.deepEqual(model(map, filters({ candidates: true })).lines, [line("a", "b", 1, false, true)]);
  // Only a proven line that is shown keeps the guess out.
  assert.deepEqual(model(map, filters({ candidates: true, calls: false })).lines, [dashed("a", "b")]);
});

test("candidates are absent until asked for", () => {
  const map = report(["a", "b"], [], [guess("b", "a"), guess("a", "b")]);
  assert.deepEqual(model(map, filters()).lines, []);
  assert.deepEqual(model(map, filters({ candidates: true })).lines, [dashed("a", "b")]);
});

test("relations to folders outside the report are counted, not drawn", () => {
  const map = report(["a", "b"], [link("a", "cut", "CALLS", 9), link("cut", "b")], [guess("a", "gone")]);
  const on = model(map, filters({ candidates: true }));
  assert.equal(on.unlisted, 3);
  assert.equal(model(map, filters()).unlisted, 2);
  assert.deepEqual(on.lines, []);
  assert.equal(on.nodes.length, 2);
  // No drawable proven line exists, so no filter is to blame.
  assert.equal(on.empty, null);
});

test("hiding a group removes its nodes and lines but keeps its name in groups", () => {
  const map = report(["x/a", "x/b", "y/c"], [link("x/a", "y/c")], [guess("x/b", "y/c")]);
  const got = model(map, filters({ hidden: new Set(["x"]), candidates: true }));
  assert.deepEqual(got.nodes.map((n) => n.id), ["y/c"]);
  assert.deepEqual(got.lines, []);
  assert.deepEqual(got.groups, ["x", "y"]);
  assert.equal(got.unlisted, 0);
});

test("each empty state", () => {
  const empty = (map, change) => model(map, filters(change)).empty;
  const linked = report(["a", "b"], [link("a", "b")], [guess("a", "b")]);
  assert.equal(empty(linked), null);

  const withheld = { ...linked, graph_proof: "incompatible", completeness: { proven_total: null } };
  const got = model(withheld, filters({ candidates: true }));
  assert.equal(got.empty, "incompatible");
  assert.equal(got.nodes.length, 2);
  assert.deepEqual(got.lines, []);

  assert.equal(empty(report([])), "no-areas");
  assert.equal(empty(linked, { hidden: new Set(["a", "b"]) }), "all-hidden");

  const unproven = model(report(["a", "b"], [], [guess("a", "b")]), filters({ candidates: true }));
  assert.equal(unproven.empty, "no-proven");
  assert.deepEqual(unproven.lines, [dashed("a", "b")]);

  const inside = report(["a", "b"], [], [], { completeness: { proven_total: 4 } });
  assert.equal(empty(inside), "none-between");

  assert.equal(empty(linked, { calls: false, references: false, candidates: true }), "lines-hidden");

  assert.deepEqual(EMPTY_TEXT, {
    incompatible: "Withheld: graph_proof incompatible.",
    "no-areas": "No areas in this report.",
    "all-hidden": "All nodes are hidden by the filters.",
    "no-proven": "This report has no proven links.",
    "none-between": "No proven links between folders at this depth.",
    "lines-hidden": "Proven relations are hidden by the filters.",
  });
});

test("search marks without removing", () => {
  const map = report(["Crates/cli/src", "docs"]);
  const got = model(map, filters({ search: "crates/CLI" }));
  assert.deepEqual(got.nodes.map((n) => n.match), [true, false]);
});

test("a pick and hidden groups that the new report lacks are dropped", () => {
  const map = report(["app/ui", "lib/x"]);
  const hidden = new Set(["app", "gone"]);
  const got = prune("old/area", hidden, map);
  assert.equal(got.selected, null);
  assert.deepEqual([...got.hidden], ["app"]);
  const kept = new Set(["app"]);
  const same = prune("lib/x", kept, map);
  assert.equal(same.selected, "lib/x");
  assert.equal(same.hidden, kept, "unchanged, so nothing is drawn again");
});

const overlaps = (boxes) => boxes.flatMap((a, i) => boxes.slice(i + 1).filter((b) =>
  Math.abs(a.x - b.x) < a.hw + b.hw - 0.5 && Math.abs(a.y - b.y) < a.hh + b.hh - 0.5)).length;

test("boxes of a node and its label are pushed apart", () => {
  const boxes = Array.from({ length: 50 }, (_, i) => ({ x: i % 3, y: i % 2, hw: 30 + (i % 4) * 10, hh: 14 }));
  assert.ok(overlaps(boxes) > 0);
  for (let i = 0; i < 400; i++) separate(boxes);
  assert.equal(overlaps(boxes), 0);
});

test("what the report leaves out is said above the graph", () => {
  const map = report(["a/b"], [], [], {
    grouping: { depth: 4 },
    omissions: [
      { section: "areas", reason: "item_limit", omitted_count: 48 },
      { section: "hubs", reason: "item_limit", omitted_count: 9 },
      { section: "candidate_links", reason: "item_limit", omitted_count: null },
    ],
    completeness: { proven_total: 3, proven_complete: false },
  });
  assert.deepEqual(notices(map, 33), [
    "areas: item_limit, 48",
    "candidate_links: item_limit, Omitted count unavailable",
    "A lower depth folds folders into their parents.",
    "proven_complete: false",
    "33 relations to folders not in this report are not drawn.",
  ]);
  // At depth 1 there is no lower depth to suggest.
  assert.deepEqual(notices({ ...map, grouping: { depth: 1 } }, 0).includes("A lower depth folds folders into their parents."), false);
  assert.deepEqual(notices(report(["a/b"], [], [], { grouping: { depth: 4 }, omissions: [] }), 0), []);
});

test("a dot does not sit on a line it is no end of", () => {
  const [a, b, on, past] = [[0, 0], [200, 0], [100, 0], [300, 0]].map(([x, y]) => ({ x, y, r: 8 }));
  for (let i = 0; i < 40; i++) clearLines([a, b, on, past], [[a, b]]);
  assert.ok(Math.abs(on.y) >= 17, JSON.stringify(on));
  // The ends stay, and beyond an end there is no line to keep clear of.
  assert.deepEqual([a, b, past].map((d) => [d.x, d.y]), [[0, 0], [200, 0], [300, 0]]);
});

test("fitCamera centres the points and caps the scale", () => {
  assert.deepEqual(fitCamera([{ x: 0, y: 0 }, { x: 200, y: 100 }], 560, 420), { x: 80, y: 110, k: 2 });
  assert.deepEqual(fitCamera([], 560, 420), { x: 280, y: 210, k: 1 });
});

test("fitCamera of a canvas that has no size yet is still finite", () => {
  const camera = fitCamera([{ x: 1, y: 1 }], 0, 0);
  assert.ok(camera.k >= 0.1 && Number.isFinite(camera.x) && Number.isFinite(camera.y), JSON.stringify(camera));
});

test("zoomCamera keeps the point under the pointer", () => {
  assert.deepEqual(zoomCamera({ x: 0, y: 0, k: 1 }, 100, 50, 2), { x: -100, y: -50, k: 2 });
});

test("zoomCamera stops at its limits without moving that point", () => {
  assert.deepEqual(zoomCamera({ x: 0, y: 0, k: 1 }, 100, 50, 1000), { x: -400, y: -200, k: 5 });
  assert.deepEqual(zoomCamera({ x: 0, y: 0, k: 1 }, 100, 50, 0.0001), { x: 90, y: 45, k: 0.1 });
});

test("easeCamera approaches and then lands", () => {
  const to = { x: 100, y: 0, k: 1 };
  const step = easeCamera({ x: 0, y: 0, k: 1 }, to, 1 / 60);
  assert.ok(step.x > 10 && step.x < 25);
  assert.equal(easeCamera({ x: 99.8, y: 0, k: 1 }, to, 1 / 60), to);
});

test("shortLabels takes the shortest ending that is one folder only", () => {
  assert.deepEqual(shortLabels(["crates/cli/src", "desktop/src", "desktop/e2e"]), ["cli/src", "desktop/src", "e2e"]);
  assert.deepEqual(shortLabels([".a/x/scripts", ".b/x/scripts"]), [".a/x/scripts", ".b/x/scripts"]);
  assert.deepEqual(shortLabels(["src", "cli/src"]), ["src", "cli/src"]);
});

test("hiding a group does not rename what is left", () => {
  const got = model(report(["a/src", "b/src"]), filters({ hidden: new Set(["a"]) }));
  assert.deepEqual(got.nodes.map((n) => n.label), ["b/src"]);
});

test("placeLabels hides an overlapping label unless it is forced", () => {
  const a = { id: "a", x: 0, y: 0, r: 5, w: 40, up: false, force: false };
  // Two dots on one spot: the first takes the side below, the second finds no side once all are walled off.
  const wall = [[0, 16], [0, -16], [30, 0], [-30, 0]].map(([x, y]) => ({ id: `w${x}${y}`, x, y, r: 6 }));
  assert.deepEqual([...placeLabels([a, { ...a, id: "b", x: 0 }], wall).keys()], []);
  assert.deepEqual([...placeLabels([a, { ...a, id: "b", x: 10 }]).keys()], ["a", "b"], "the second goes above");
  assert.equal(placeLabels([{ ...a, force: true }], wall).get("a"), "down", "a forced one shows on its own side");
});

test("a label takes another side of its dot before it gives up", () => {
  const a = { id: "a", x: 100, y: 100, r: 5, w: 40, up: false, force: false };
  const below = { id: "b", x: 100, y: 116, r: 5 };
  const above = { id: "c", x: 100, y: 84, r: 5 };
  const right = { id: "d", x: 130, y: 100, r: 5 };
  const left = { id: "e", x: 70, y: 100, r: 5 };
  const side = (dots, tag = a) => placeLabels([tag], dots).get("a");
  // Its own dot never blocks it.
  assert.equal(side([a]), "down");
  assert.equal(side([], { ...a, up: true }), "up");
  assert.equal(side([below]), "up");
  assert.equal(side([below, above]), "right");
  assert.equal(side([below, above, right]), "left");
  assert.equal(side([below, above, right, left]), undefined);
});

test("labelUp when most lines arrive from below", () => {
  assert.equal(labelUp(0, [10, 20]), true);
  assert.equal(labelUp(0, [-10]), false);
  assert.equal(labelUp(0, []), false);
});

test("drift stays within its reach", () => {
  assert.deepEqual(drift(0, 0), { dx: 0, dy: 2.6 });
  for (const t of [500, 4000, 90000]) assert.ok(Math.abs(drift(1.7, t).dx) <= 2.6);
});

test("drawFrom starts at the caller and never draws a guess", () => {
  const line = { a: "a", b: "b", weight: 1, toA: false, toB: true, candidate: false };
  assert.equal(drawFrom(line, "b"), "a");
  assert.equal(drawFrom({ ...line, toA: true, toB: false }, "a"), "b");
  assert.equal(drawFrom({ ...line, toA: true }, "b"), "b");
  assert.equal(drawFrom({ ...line, candidate: true }, "a"), null);
  assert.equal(drawFrom(line, "z"), null);
});

test("a new window state starts on the graph, unframed and with nothing open", () => {
  const ui = freshUi();
  assert.equal(ui.view, "graph");
  assert.equal(ui.camera, null);
  assert.equal(ui.places.size, 0);
  assert.deepEqual([ui.panel, ui.filter, ui.legend], [false, false, false]);
});

test("the camera belongs to one depth and one set of areas", () => {
  const map = report(["a", "b"]);
  assert.equal(frameOf(map, 4), frameOf(report(["a", "b"], [link("a", "b")]), 4));
  assert.notEqual(frameOf(map, 4), frameOf(map, 3));
  assert.notEqual(frameOf(map, 4), frameOf(report(["a", "c"]), 4));
  // The same areas in another order are the same set.
  assert.equal(frameOf(map, 4), frameOf(report(["b", "a"]), 4));
});

test("the card stands beside its dot and never over it", () => {
  const dot = { x: 100, y: 100, r: 5 };
  assert.deepEqual(cardSpot(dot, 800, 600, 236, 180, 0), { left: 119, top: 70 });
  // No room on the right: it flips to the left of the dot.
  assert.deepEqual(cardSpot({ ...dot, x: 700 }, 800, 600, 236, 180, 0), { left: 445, top: 70 });
  // A panel over the canvas takes that much of the right side.
  assert.deepEqual(cardSpot({ ...dot, x: 300 }, 800, 600, 236, 180, 280), { left: 45, top: 70 });
  // A dot under the panel still gets its card beside the panel, not under it.
  assert.equal(cardSpot({ ...dot, x: 700 }, 800, 600, 236, 180, 280).left, 276);
  // A dot panned off to the left keeps its card on the canvas.
  assert.equal(cardSpot({ ...dot, x: -300 }, 800, 600, 236, 180, 0).left, 8);
  // It stays inside the canvas above and below.
  assert.equal(cardSpot({ ...dot, y: 5 }, 800, 600, 236, 180, 0).top, 8);
  assert.equal(cardSpot({ ...dot, y: 590 }, 800, 600, 236, 180, 0).top, 412);
});

test("a label near the edge of the canvas turns inwards", () => {
  const a = { id: "a", x: 100, y: 190, r: 5, w: 40, up: false, force: false };
  assert.equal(placeLabels([a], [], { width: 300, height: 200 }).get("a"), "up");
  // Too near the right edge for a centred label: it goes to the left of its dot.
  assert.equal(placeLabels([a], [], { width: 110, height: 200 }).get("a"), "left");
});

test("dots are smaller where many share a small canvas", () => {
  assert.equal(dotRadius(0, 22, 1640, 913), 5);
  assert.equal(dotRadius(100000, 22, 1640, 913), 14);
  assert.ok(dotRadius(400, 50, 520, 441) < dotRadius(400, 50, 1640, 913));
  assert.ok(dotRadius(0, 500, 520, 441) >= 3);
});

const dot = (id, x, y, hw = 30) => ({ id, group: "g", x, y, r: 6, hw, hh: 17 });

test("spread fills the canvas less the padding the fit needs", () => {
  const dots = [dot("a", 0, 0), dot("b", 10, 0), dot("c", 0, 40), dot("d", 10, 40)];
  spread(dots, 960, 650);
  assert.deepEqual(dots.map((d) => [Math.round(d.x), Math.round(d.y)]), [[-400, -250], [400, -250], [-400, 250], [400, 250]]);
  const camera = fitCamera(dots, 960, 620);
  assert.ok(Math.abs(camera.k - 1) < 0.01, JSON.stringify(camera));
});

test("spread leaves a lone dot in the middle and dots in a row on their line", () => {
  const one = [dot("a", 40, 70)];
  spread(one, 960, 650);
  assert.deepEqual([one[0].x, one[0].y], [0, 0]);
  const row = [dot("a", 0, 5), dot("b", 10, 5)];
  spread(row, 960, 650);
  assert.deepEqual(row.map((d) => d.y), [0, 0]);
});

const tops = ["apps", "libs", "services", "tools", "packages"];
const words = ["billing", "catalog", "gateway", "ledger", "search", "storage", "session", "metrics", "export", "import"];
/** Lays out invented areas on a canvas and places their labels, as the view does. */
function drawnOn(count, width, height) {
  const nodes = Array.from({ length: count }, (_, i) => ({
    id: `${tops[i % tops.length]}/${words[i % words.length]}-${i}/src`, label: `${words[i % words.length]}-${i}`,
    group: tops[i % tops.length], definitions: 4 + ((i * 53) % 400), match: true,
  }));
  const dots = nodes.map((n) => {
    const r = dotRadius(n.definitions, count, width, height);
    return { id: n.id, group: n.group, r, ...footprint(n.label, r) };
  });
  layout(dots, [], tops, width, height, 1);
  const camera = fitCamera(dots, width, height - 30);
  const onScreen = dots.map((d) => ({ id: d.id, x: d.x * camera.k + camera.x, y: d.y * camera.k + camera.y, r: d.r }));
  const tags = onScreen.map((p, i) => ({ ...p, w: wide(nodes[i].label), up: false, force: false }));
  return { dots, onScreen, tags, shown: placeLabels(tags, onScreen, { width, height }) };
}
const labelRect = (tag, side) => {
  const left = side === "right" ? tag.x + tag.r + 4 : side === "left" ? tag.x - tag.r - 4 - tag.w : tag.x - tag.w / 2;
  const top = side === "down" ? tag.y + tag.r + 3 : side === "up" ? tag.y - tag.r - 18 : tag.y - 7.5;
  return { left, top, right: left + tag.w, bottom: top + 15 };
};
// Two dots floating apart or together close this much of the gap between them.
const FLOAT = 2 * 2.6;
/** Labels that would touch a label or another dot at some moment of the floating. */
function collisions({ onScreen, tags, shown }) {
  const rects = [...shown].map(([id, side]) => ({ id, ...labelRect(tags.find((t) => t.id === id), side) }));
  let count = 0;
  rects.forEach((a, i) => {
    count += rects.slice(i + 1).filter((b) => a.left < b.right + FLOAT && b.left < a.right + FLOAT && a.top < b.bottom + FLOAT && b.top < a.bottom + FLOAT).length;
    count += onScreen.filter((d) => d.id !== a.id && Math.hypot(d.x - Math.max(a.left, Math.min(d.x, a.right)), d.y - Math.max(a.top, Math.min(d.y, a.bottom))) < d.r + FLOAT).length;
  });
  return count;
}

test("fifty areas on a small canvas keep their labels off each other and off the dots", () => {
  // The canvas of a 1008 x 711 window.
  const got = drawnOn(50, 728, 592);
  assert.ok(got.shown.size >= 40, `${got.shown.size} labels`);
  assert.equal(collisions(got), 0);
  // The smallest window the app allows: fewer fit, none may collide.
  const small = drawnOn(50, 520, 441);
  assert.ok(small.shown.size >= 25, `${small.shown.size} labels`);
  assert.equal(collisions(small), 0);
});

test("the layout takes the shape of the canvas, the same way every time", () => {
  const got = drawnOn(22, 1640, 913);
  const xs = got.onScreen.map((p) => p.x);
  const ys = got.onScreen.map((p) => p.y);
  assert.ok(Math.max(...xs) - Math.min(...xs) > 1640 * 0.75, "wide");
  assert.ok(Math.max(...ys) - Math.min(...ys) > 913 * 0.7, "high");
  assert.deepEqual(drawnOn(22, 1640, 913).dots.map((d) => [d.x, d.y]), got.dots.map((d) => [d.x, d.y]));
});

test("dots that are kept do not move when others are laid out", () => {
  const dots = [dot("a", 100, 100), dot("b", -100, -100), { id: "c", group: "g", r: 6, hw: 30, hh: 17 }];
  layout(dots, [], ["g"], 960, 650, 1, new Set(["a", "b"]));
  assert.deepEqual([dots[0].x, dots[0].y, dots[1].x, dots[1].y], [100, 100, -100, -100]);
  assert.ok(Number.isFinite(dots[2].x) && Number.isFinite(dots[2].y));
  assert.equal(dots[0].fx ?? null, null, "and are free again");
});

test("dots new to a kept picture still spread over the canvas", () => {
  // Another depth: one area is the same, the other twenty-one are new.
  const fresh = Array.from({ length: 21 }, (_, i) => ({ id: `n${i}`, group: `g${i % 3}`, r: 6, hw: 30, hh: 17 }));
  const dots = [dot("old", 100, 100), ...fresh];
  layout(dots, [], ["g", "g0", "g1", "g2"], 1640, 913, 1, new Set(["old"]));
  assert.deepEqual([dots[0].x, dots[0].y], [100, 100]);
  const xs = dots.map((d) => d.x);
  const ys = dots.map((d) => d.y);
  assert.ok(Math.max(...xs) - Math.min(...xs) > 1640 * 0.75, `wide ${Math.max(...xs) - Math.min(...xs)}`);
  assert.ok(Math.max(...ys) - Math.min(...ys) > 913 * 0.7, `high ${Math.max(...ys) - Math.min(...ys)}`);
});

test("the camera brings a picked dot left of centre and closer", () => {
  assert.deepEqual(focusCamera({ x: 100, y: 50 }, 1000, 600, 0, 1), { k: 1.35, x: 285, y: 232.5 });
  // Already closer: the zoom stays. A panel on the right takes its width out first.
  assert.deepEqual(focusCamera({ x: 0, y: 0 }, 1000, 600, 280, 2), { k: 2, x: 302.4, y: 300 });
});

test("the camera does not push the neighbours of a picked dot off the canvas", () => {
  const dot = { x: 0, y: 0 };
  // It comes only as close as both fit, and slides so that both are inside.
  const got = focusCamera(dot, 1000, 600, 0, 1, [{ x: 900, y: 0 }]);
  assert.ok(Math.abs(got.k - 920 / 900) < 1e-9 && Math.abs(got.x - 40) < 1e-9, JSON.stringify(got));
  assert.equal(got.y, 300);
  // A neighbour too far to fit even now: the zoom stays, and the dot goes where it always does.
  assert.deepEqual(focusCamera(dot, 1000, 600, 0, 1, [{ x: 4000, y: 0 }]), { k: 1, x: 420, y: 300 });
});

test("dots enter one after another and every one arrives", () => {
  assert.equal(entry(0, 0), 0);
  assert.equal(entry(0, 450), 1);
  assert.equal(entry(10, 160), 0, "not yet its turn");
  assert.ok(entry(10, 300) > 0 && entry(10, 300) < 1);
  // The wait is capped, so a large map is complete in about a second.
  assert.equal(entry(500, 1050), 1);
  assert.equal(entry(500, 600), 0);
});

test("the card keeps clear of the neighbours too", () => {
  const dot = { x: 400, y: 300, r: 5 };
  const spot = (others, d = dot) => cardSpot(d, 800, 600, 236, 180, 0, others);
  const east = { x: 500, y: 300, r: 5 };
  const west = { x: 300, y: 300, r: 5 };
  const north = { x: 400, y: 200, r: 5 };
  const south = { x: 400, y: 380, r: 5 };
  assert.deepEqual(spot([]), { left: 419, top: 270 });
  assert.deepEqual(spot([east]), { left: 145, top: 270 });
  assert.deepEqual(spot([east, west]), { left: 282, top: 93 }, "above");
  assert.deepEqual(spot([east, west, north]), { left: 282, top: 327 }, "below");
  // Nowhere is free: the side that hides the fewest.
  assert.deepEqual(spot([east, { ...east, x: 520 }, west, { ...west, x: 280 }, north, { ...north, y: 180 }, south]), { left: 282, top: 327 });
  // Each side is tried at more than one height before any neighbour is hidden.
  assert.deepEqual(spot([{ x: 450, y: 420, r: 5 }, west, north, south]), { left: 419, top: 150 });
  // A label beside the dot reaches further that way.
  assert.deepEqual(spot([], { ...dot, reach: { left: 5, right: 80, up: 27, down: 27 } }), { left: 494, top: 270 });
});

test("forcing a label never moves another: hovering leaves the rest where they are", () => {
  // Too wide for the canvas on any side: it shows only when forced, on its own side.
  const wide_ = { id: "a", x: 150, y: 100, r: 5, w: 400, up: false, force: false };
  const b = { id: "b", x: 250, y: 100, r: 5, w: 60, up: false, force: false };
  const canvas = { width: 300, height: 200 };
  assert.equal(placeLabels([wide_, b], [], canvas).get("b"), "down");
  const forced = placeLabels([{ ...wide_, force: true }, b], [], canvas);
  assert.deepEqual([...forced].sort(), [["a", "down"], ["b", "down"]]);
});

test("the pointed label grows 1.17x and moves 5px away from its dot", () => {
  const tag = { id: "a", x: 150, y: 100, r: 5, w: 60, up: false, force: false };
  const canvas = { width: 300, height: 200 };
  const at = (side, change = {}) => grown({ ...tag, ...change }, side, canvas);
  assert.deepEqual(at("down"), { x: 0, y: 5, k: 1.17 });
  assert.deepEqual(at("up"), { x: 0, y: -5, k: 1.17 });
  // Beside the dot, growing from the near end is enough.
  assert.deepEqual(at("right"), { x: 0, y: 0, k: 1.17 });
  assert.deepEqual(at("left"), { x: 0, y: 0, k: 1.17 });
});

test("the pointed label stays on the canvas", () => {
  const canvas = { width: 300, height: 200 };
  const tag = (x, y) => ({ id: "a", x, y, r: 5, w: 60, up: false, force: false });
  // Where the grown rectangle ends up: the one `grown` asks the style sheet to draw.
  const rect = (t, side) => {
    const { x, y, k } = grown(t, side, canvas);
    const left = side === "right" ? t.x + t.r + 4 : side === "left" ? t.x - t.r - 4 - t.w * k : t.x - (t.w * k) / 2;
    const middle = side === "down" ? t.y + t.r + 10.5 : side === "up" ? t.y - t.r - 10.5 : t.y;
    return { left: left + x, right: left + x + t.w * k, top: middle + y - 7.5 * k, bottom: middle + y + 7.5 * k };
  };
  // Each label fits as it is, or was forced out of a corner with no room.
  for (const [t, side] of [
    [tag(32, 100), "down"], [tag(268, 100), "up"], [tag(150, 178), "down"], [tag(150, 24), "up"], [tag(3, 3), "up"],
    [tag(225, 100), "right"], [tag(75, 100), "left"],
  ]) {
    const got = rect(t, side);
    assert.ok(got.left >= -0.01 && got.right <= 300.01 && got.top >= -0.01 && got.bottom <= 200.01, `${side} at ${t.x},${t.y}: ${JSON.stringify(got)}`);
  }
  // A side label near the edge grows less rather than slide over its dot.
  assert.ok(grown(tag(225, 100), "right", canvas).k < 1.17);
  assert.equal(grown(tag(225, 100), "right", canvas).x, 0);
});

test("forced labels with no free side keep off each other", () => {
  // Two linked dots side by side, each walled in: only faint things are in their way.
  const wall = (x) => [[0, 16], [0, -16], [30, 0], [-30, 0]].map(([dx, dy]) => ({ id: `w${x}${dx}${dy}`, x: x + dx, y: 100 + dy, r: 6 }));
  const a = { id: "a", x: 100, y: 100, r: 5, w: 60, up: false, force: true };
  const b = { ...a, id: "b", x: 140 };
  const dots = [a, b, ...wall(100), ...wall(140)];
  assert.deepEqual([...placeLabels([a, b], dots)].sort(), [["a", "down"], ["b", "up"]]);
});

test("the wider target never takes a neighbouring dot", () => {
  const dot = { x: 100, y: 100, r: 8 };
  assert.equal(hitRadius(dot, [dot, { x: 200, y: 100, r: 8 }]), 17);
  // A neighbour close by: the target stops short of its disc, drift included.
  assert.equal(hitRadius(dot, [{ x: 130, y: 100, r: 14 }]), 30 - 14 - 5.2);
  // Never smaller than the dot itself, as before.
  assert.equal(hitRadius(dot, [{ x: 104, y: 100, r: 8 }]), 8);
});

test("resting dots float only with animation on, in a window that is shown, in use and not rested", () => {
  assert.equal(floats(false, false, true, false), true);
  // Animation off: no frame is asked for again, whatever the window does.
  assert.equal(floats(true, false, true, false), false);
  assert.equal(floats(false, true, true, false), false);
  assert.equal(floats(false, false, false, false), false);
  assert.equal(floats(false, false, true, true), false);
});
