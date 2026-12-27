// SPDX-License-Identifier: Apache-2.0
import assert from "node:assert/strict";
import test from "node:test";
import { TEMPLATE, dirty, fromDisk, held, keeps, newDraft, settle, startEdit, toDisk } from "./src/edit.ts";

const idle = { state: "idle" };
const done = (data) => ({ state: "done", list: 1, at: 0, data });
const note = (content, hash = "h1") => ({ path: "Scratch/a.md", hash, content });
const typed = (draft, text) => ({ ...draft, text });
const sent = (draft, id = 1) => ({ ...draft, sent: id });
// What the window sends and the core then holds.
const written = (draft) => toDisk(draft.text, draft.original);

test("a CRLF note is written back as CRLF", () => {
  const draft = startEdit(note("# A\r\n\r\nbody\r\n"));
  assert.equal(draft.text, "# A\n\nbody\n");
  assert.equal(written(typed(draft, "# A\n\nbody\nmore\n")), "# A\r\n\r\nbody\r\nmore\r\n");
});

test("an LF note stays LF", () => {
  const draft = startEdit(note("# A\nbody\n"));
  assert.equal(written(typed(draft, "# B\nbody\n")), "# B\nbody\n");
});

test("a mixed file is written as CRLF", () => {
  const draft = startEdit(note("a\r\nb\nc\rd"));
  assert.equal(draft.text, "a\nb\nc\nd");
  assert.equal(written(draft), "a\r\nb\r\nc\r\nd");
  assert.equal(fromDisk("x\ry"), "x\ny");
});

test("an untouched draft is clean", () => {
  assert.equal(dirty(startEdit(note("# A\r\nbody\r\n"))), false);
  assert.equal(dirty(newDraft()), false);
  assert.deepEqual(newDraft().note, { kind: "create", zone: "Scratch", name: "" });
  assert.equal(newDraft().text, TEMPLATE);
  assert.equal(TEMPLATE, "---\nprojects: \n---\n\n# \n");
});

test("a new draft with a name is dirty", () => {
  const draft = newDraft();
  assert.equal(dirty({ ...draft, note: { ...draft.note, name: "idea" } }), true);
  assert.equal(dirty(typed(draft, "x")), true);
});

const changed = () => typed(startEdit(note("a")), "ab");

test("an unknown command is held", () => {
  for (const command of ["back", "tab_close", "vault_open", "vault_init", "choose_folder", "close", "anything_new"]) {
    assert.equal(held(command, {}, changed()), true, command);
    assert.equal(held(command, {}, startEdit(note("a"))), false, command);
    assert.equal(held(command, {}, null), false, command);
  }
});

test("the editor commands are not held", () => {
  for (const command of ["set_dirty", "vault_show", "vault_tree", "show_map", "again", "cancel", "reload", "set_animation"]) {
    assert.equal(held(command, {}, changed()), false, command);
    assert.equal(keeps(command, {}), true, command);
  }
  for (const kind of ["create", "update"]) assert.equal(held("vault_write", { note: { kind } }, changed()), false, kind);
  assert.equal(keeps("back", {}), false);
});

test("a move is held while a draft is open", () => {
  assert.equal(held("vault_write", { note: { kind: "move" } }, changed()), true);
});

test("a written draft settles without the reread", () => {
  const draft = sent(typed(startEdit(note("a\r\n")), "b\n"));
  const after = settle(draft, 1, done({ path: "Scratch/a.md", hash: "h2" }), idle);
  assert.deepEqual(after.note, { kind: "update", path: "Scratch/a.md", expected_hash: "h2" });
  assert.equal(after.sent, null);
  assert.equal(dirty(after), false);
  assert.equal(written(after), "b\r\n");

  const made = sent({ ...newDraft(), note: { kind: "create", zone: "Scratch", name: "idea" } });
  const saved = settle(made, 1, done({ path: "Scratch/idea.md", hash: "h3" }), idle);
  assert.deepEqual(saved.note, { kind: "update", path: "Scratch/idea.md", expected_hash: "h3" });
  assert.equal(dirty(saved), false);
});

test("a clean draft takes the core's text", () => {
  const draft = startEdit(note("origin: agent", "h2"));
  const reread = done(note("origin: human", "h2"));
  const after = settle(draft, 1, idle, reread);
  assert.equal(after.text, "origin: human");
  assert.equal(dirty(after), false);
  // Another hash is another text, typed text is the user's, a cut note would lose its end.
  assert.equal(settle(draft, 1, idle, done(note("new", "h9"))), draft);
  const mine = typed(draft, "mine");
  assert.equal(settle(mine, 1, idle, reread), mine);
  assert.equal(settle(draft, 1, idle, done({ ...note("orig", "h2"), truncated: true })), draft);
  // Nothing new gives the same object, so the window does not loop on it.
  assert.equal(settle(after, 1, idle, reread), after);
});

test("a refused save keeps the text", () => {
  for (const write of [{ state: "failed", error: "hash_mismatch", message: "m" }, { state: "timed-out" }, { state: "cancelled" }]) {
    const after = settle(sent(changed()), 1, write, idle);
    assert.equal(after.text, "ab");
    assert.equal(after.sent, null);
    assert.equal(after.note.expected_hash, "h1");
    assert.equal(dirty(after), true);
  }
});

test("an older answer is ignored", () => {
  const draft = sent(changed(), 2);
  assert.equal(settle(draft, 1, done({ path: "Scratch/a.md", hash: "h2" }), idle), draft);
  for (const state of ["queued", "loading"]) assert.equal(settle(draft, 2, { state }, idle), draft);
});
