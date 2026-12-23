// SPDX-License-Identifier: Apache-2.0
import { test } from "node:test";
import assert from "node:assert/strict";
import * as words from "./src/words.ts";

test("coverage keeps exact values, zeroes, and bounded totals truthful", () => {
  assert.equal(words.coverageWords({ covered: 1, total: 1 }), "1 of 1");
  assert.equal(words.coverageWords({ covered: 0, total: 0, total_exact: true }), "0 of 0");
  assert.equal(words.coverageWords({ covered: 2, total: 5, total_exact: false }), "2 of at least 5");
});

test("coverage never invents absent or invalid counts", () => {
  assert.equal(words.coverageWords(undefined), null);
  assert.equal(words.coverageWords({ status: "partial" }), null);
  assert.equal(words.coverageWords({ covered: null, total: 5 }), "unavailable of 5");
  assert.equal(words.coverageWords({ covered: 2, total: null }), "2 of unavailable");
  assert.equal(words.coverageWords({ covered: 2, total: 5, total_exact: null }), "2 of 5 (total exactness unavailable)");
});

const panel = (kind, data = { areas: [] }) => ({ state: "done", index: { kind, reasons: ["content-changed"] }, data });

test("areas are listed only for an index that can answer for them", () => {
  for (const kind of ["fresh", "stale", "unknown"]) assert.deepEqual(words.listedMap(panel(kind)), { areas: [] }, kind);
  for (const kind of ["no-index", "schema-older", "unavailable"]) assert.equal(words.listedMap(panel(kind)), null, kind);
  assert.equal(words.listedMap(panel("fresh", null)), null);
  assert.equal(words.listedMap({ state: "failed", error: "x", message: "y" }), null);
  assert.equal(words.listedMap({ state: "idle" }), null);
});

test("a project's status line is the core's token or the waiting state", () => {
  assert.equal(words.statusWords(panel("stale")), "stale: content-changed");
  assert.equal(words.statusWords({ state: "failed", error: "repo_missing", message: "y" }), "repo_missing");
  assert.equal(words.statusWords({ state: "loading" }), "Loading");
});
