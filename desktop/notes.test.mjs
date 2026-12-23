// SPDX-License-Identifier: Apache-2.0
// node --test notes.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { bindingOf, definitionPending, noteError, notesEmpty, searchRefusal } from "./src/notes.ts";

const query = (over) => ({
  text: "cache",
  by: "text",
  kind: null,
  archived: false,
  superseded: false,
  retracted: false,
  ...over,
});
const answer = (generation, hits = []) => ({ generation, result: { hits } });

test("a list with hits has no empty text", () => {
  assert.equal(notesEmpty(answer(3, [{ id: "d1" }]), query({ kind: "decision" })), null);
});

test("generation 0 means nothing was ever recorded, whatever the filters", () => {
  const words = "No notes recorded for this repository yet";
  assert.equal(notesEmpty(answer(0), query()), words);
  assert.equal(notesEmpty(answer(0), query({ kind: "benchmark", archived: true })), words);
});

test("no match in a store names the active filters", () => {
  assert.equal(notesEmpty(answer(1), query()), "No notes match");
  assert.equal(notesEmpty(answer(1), query({ kind: "constraint" })), "No notes match (kind constraint)");
  assert.equal(notesEmpty(answer(1), query({ archived: true })), "No notes match (including archived)");
  assert.equal(notesEmpty(answer(1), query({ superseded: true })), "No notes match (including superseded)");
  assert.equal(notesEmpty(answer(1), query({ retracted: true })), "No notes match (including retracted)");
  assert.equal(
    notesEmpty(answer(7), query({ kind: "decision", archived: true, superseded: true, retracted: true })),
    "No notes match (kind decision; including archived, superseded, retracted)",
  );
});

test("the two knowledge errors have their own words, any other keeps the panel pattern", () => {
  assert.equal(noteError("store_missing"), "No knowledge recorded for this repository yet");
  assert.equal(noteError("conflict"), "Notes changed since this list was loaded");
  assert.equal(noteError("store_error"), null);
  assert.equal(noteError("payload_too_large"), null);
});

const packet = (bindings) => ({
  state: "done",
  data: { anchors: [{ context: { data: { knowledge: { bindings: { bindings } } } } }] },
});
const held = packet([{ binding_id: 4, record_id: "d1" }, { binding_id: 7, record_id: "d2" }]);

test("the binding a note was reached through is found in the definition shown", () => {
  assert.deepEqual(bindingOf(held, 7), { binding_id: 7, record_id: "d2" });
});

test("another binding id, or a definition without notes, finds nothing", () => {
  assert.equal(bindingOf(held, 9), null);
  assert.equal(bindingOf({ state: "done", data: { anchors: [{ status: "ambiguous" }] } }, 7), null);
  assert.equal(bindingOf({ state: "done", data: null }, 7), null);
});

test("a definition that has no answer finds nothing", () => {
  assert.equal(bindingOf({ state: "idle" }, 7), null);
  assert.equal(bindingOf({ state: "loading" }, 7), null);
  assert.equal(bindingOf({ state: "failed", error: "timeout", message: "" }, 7), null);
});

test("a note not reached from code has no binding", () => {
  assert.equal(bindingOf(held, null), null);
});

test("definitionPending is true only while the definition is queued or loading", () => {
  for (const state of ["queued", "loading"]) assert.equal(definitionPending({ state }), true);
  for (const state of ["idle", "cancelled", "timed-out", "done"]) assert.equal(definitionPending({ state }), false);
  assert.equal(definitionPending({ state: "failed", error: "x", message: "y" }), false);
});

test("a record search is held back when empty or longer than the core takes", () => {
  assert.equal(searchRefusal("  ", "text"), "");
  assert.equal(searchRefusal("", "path"), "");
  // A path of spaces is a path: it is compared as typed.
  assert.equal(searchRefusal(" ", "path"), null);
  assert.equal(searchRefusal("a".repeat(200), "text"), null);
  assert.equal(searchRefusal("a".repeat(201), "text"), "Search text is longer than 200 characters.");
  // Characters are counted for text, after trimming; bytes for a path.
  assert.equal(searchRefusal(` ${"é".repeat(200)} `, "text"), null);
  assert.equal(searchRefusal("a".repeat(4096), "path"), null);
  assert.equal(searchRefusal("é".repeat(2049), "path"), "Path is longer than 4096 bytes.");
});
