// SPDX-License-Identifier: Apache-2.0
// node --test notes.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { noteError, notesEmpty } from "./src/notes.ts";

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
