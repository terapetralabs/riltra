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

const answer = (data) => ({ state: "done", index: { kind: "fresh" }, data });
const line = (panel) => words.summaryWords("Impact", panel);

test("a summary line is never blank: it says the state until there is an answer", () => {
  assert.equal(line({ state: "idle" }), "Impact: not requested");
  assert.equal(line({ state: "queued" }), "Impact: Queued");
  assert.equal(line({ state: "loading" }), "Impact: Loading");
  assert.equal(line({ state: "cancelled" }), "Impact: Cancelled");
  assert.equal(line({ state: "timed-out" }), "Impact: Timed out");
  assert.equal(line({ state: "failed", error: "repo_missing", message: "y" }), "Impact: repo_missing");
  assert.equal(line({ state: "done", index: { kind: "no-index" }, data: null }), "Impact: unavailable. no-index");
});

test("a summary line keeps the core's verdict and what limits it", () => {
  const fresh = { status: "fresh", reasons: [] };
  assert.equal(line(answer({ verdict: "UNKNOWN", completeness: { status: "partial" }, freshness: fresh })), "Impact: UNKNOWN · partial");
  assert.equal(line(answer({ verdict: "AFFECTED", freshness: fresh })), "Impact: AFFECTED · unavailable");
  assert.equal(
    line(answer({ verdict: "AFFECTED", completeness: { status: "complete" }, freshness: { status: "stale", reasons: ["content-changed"] }, truncated: true })),
    "Impact: AFFECTED · complete · freshness: stale content-changed · truncated",
  );
  // Callers and callees have no verdict.
  assert.equal(words.summaryWords("Callers", answer({ completeness: { status: "partial" }, freshness: fresh })), "Callers: partial");
});

const done = (index, repair = null, data = null) => ({ state: "done", index, repair, data });
const stale = { kind: "stale", reasons: ["content-changed", "file-added"] };
const own = { condition: "index_stale", message: "m", command: "c" };
const proofRepair = { condition: "graph_proof_incompatible", message: "why", command: "full" };
const proofAction = { condition: "graph_proof_incompatible", reason: "why", command: "full" };
const broken = { graph_proof: "incompatible", next_actions: [proofAction] };

test("one warning block: the index, the proof, or both", () => {
  const fresh = done({ kind: "fresh" });
  assert.equal(words.warningBlock(fresh, done({ kind: "fresh" }, null, { graph_proof: "current" })), null);
  assert.equal(words.warningBlock(done({ kind: "not-applicable" }), { state: "idle" }), null);
  // A status that is not answered is the header's to say, not the block's.
  for (const state of ["idle", "queued", "loading", "cancelled", "timed-out", "failed"]) {
    assert.equal(words.warningBlock({ state }, { state: "idle" }), null, state);
  }
  assert.deepEqual(words.warningBlock(done(stale, own), { state: "idle" }),
    { index: "stale: content-changed, file-added", kind: "stale", open: false, guide: own, proof: null });
  // Fresh and incompatible: the proof alone, and no index guidance borrowed from the map.
  assert.deepEqual(words.warningBlock(fresh, done({ kind: "fresh" }, proofRepair, broken)),
    { index: null, kind: null, open: false, guide: null, proof: { action: proofAction } });
  // A status without its own repair must not show the proof's a second time.
  assert.deepEqual(words.warningBlock(done(stale), done(stale, proofRepair, broken)),
    { index: "stale: content-changed, file-added", kind: "stale", open: false, guide: null, proof: { action: proofAction } });
  assert.deepEqual(words.warningBlock(done(stale), done(stale, own, null))?.guide, own);
  // A failed proof check of an older core names no action: the token still shows.
  assert.deepEqual(words.warningBlock(fresh, done({ kind: "fresh" }, null, { graph_proof: "incompatible" })).proof, { action: null });
});

test("the block starts open only where nothing on the page works without the step", () => {
  const open = (index) => words.warningBlock(done(index), { state: "idle" })?.open;
  for (const kind of ["no-index", "schema-older", "schema-newer"]) assert.equal(open({ kind }), true, kind);
  assert.equal(open({ kind: "unavailable", reasons: ["db-busy"] }), true);
  assert.equal(open(stale), false);
  assert.equal(open({ kind: "unknown", status: "unknown", reasons: ["git-unavailable"] }), false);
});

test("a project row says the status in one token", () => {
  assert.equal(words.indexToken(done({ kind: "fresh" })), "fresh");
  assert.equal(words.indexToken(done(stale)), "stale");
  assert.equal(words.indexToken(done({ kind: "unknown", status: "unknown", reasons: ["git-unavailable"] })), "unknown");
  assert.equal(words.indexToken(done({ kind: "no-index" })), "no-index");
  assert.equal(words.indexToken(done({ kind: "schema-older" })), "schema_outdated");
  assert.equal(words.indexToken(done({ kind: "unavailable", reasons: ["db-busy"] })), "unavailable");
  assert.equal(words.indexToken({ state: "failed", error: "repo_missing", message: "y" }), "repo_missing");
  assert.equal(words.indexToken({ state: "loading" }), "Loading");
});

test("while a map is asked again, the proof part is of the map that is drawn", () => {
  const old = done({ kind: "fresh" }, proofRepair, broken);
  const asked = { state: "loading" };
  // The status is not back yet: the strip is there already, so the page does not move later.
  assert.deepEqual(words.warningBlock(asked, asked, old),
    { index: null, kind: null, open: false, guide: null, proof: { action: proofAction } });
  // The index repair is never borrowed from the drawn map.
  assert.equal(words.warningBlock(done(stale), asked, old).guide, null);
  // The new map decides once it is there.
  const ok = done({ kind: "fresh" }, null, { graph_proof: "current" });
  assert.equal(words.warningBlock(done({ kind: "fresh" }), ok, undefined), null);
});
