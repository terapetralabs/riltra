// SPDX-License-Identifier: Apache-2.0
import assert from "node:assert/strict";
import test from "node:test";
import { EMPTY_TEXT, groupOf, labelOf, model } from "./src/graph.ts";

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

test("group is the parent folder and label the last two segments", () => {
  assert.equal(groupOf("crates/cli/src"), "crates/cli");
  assert.equal(labelOf("crates/cli/src"), "cli/src");
  for (const one of [".", "tools"]) {
    assert.equal(groupOf(one), one);
    assert.equal(labelOf(one), one);
  }
});

test("nodes follow the report, groups go by size then name", () => {
  const got = model(report(["z/one", "app/ui", "app/core", "lib/x"]), filters());
  assert.deepEqual(got.nodes.map((n) => n.id), ["z/one", "app/ui", "app/core", "lib/x"]);
  assert.deepEqual(got.nodes[1], { id: "app/ui", label: "app/ui", group: "app", definitions: 1, match: true });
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
