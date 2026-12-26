// SPDX-License-Identifier: Apache-2.0
import assert from "node:assert/strict";
import test from "node:test";
import {
  cardSpot, clearLines, drawFrom, drift, easeCamera, EMPTY_TEXT, fitCamera, frameOf, freshUi, groupOf, labelUp, model,
  notices, placeLabels, prune, separate, shortLabels, zoomCamera,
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
  assert.deepEqual([...placeLabels([a, { ...a, id: "b", x: 10 }])], ["a"]);
  assert.deepEqual([...placeLabels([a, { ...a, id: "b", x: 10, force: true }])], ["a", "b"]);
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

test("a new window state starts with the graph unframed and nothing open", () => {
  const ui = freshUi();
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
