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
