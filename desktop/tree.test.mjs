// SPDX-License-Identifier: Apache-2.0
import assert from "node:assert/strict";
import test from "node:test";
import { folders, noteOnScreen, notesRow } from "./src/tree.ts";

test("folders come from the paths and rows keep their index", () => {
  const got = folders("Wiki", [
    { path: "Wiki/architecture/a.md", title: "A" },
    { path: "Wiki/architecture/deep/b.md", title: "B" },
    { path: "Wiki/c.md", title: "C" },
    { path: "Wiki/architecture/d.md", title: "D" },
  ]);
  assert.deepEqual(got.map((r) => r.name), ["architecture", "C"]);
  const [architecture, c] = got;
  assert.equal(c.index, 2);
  assert.deepEqual(architecture.items.map((r) => r.name), ["A", "deep", "D"]);
  assert.equal(architecture.items[2].index, 3);
  assert.equal(architecture.items[1].items[0].path, "Wiki/architecture/deep/b.md");
});

test("an open note has a row only when its zone and folders are unfolded", () => {
  const path = "Wiki/architecture/deep/b.md";
  const on = (zones, closed, listed = [path]) => noteOnScreen(path, zones, closed, listed);
  assert.equal(on({ Wiki: true }, {}), true);
  assert.equal(on({ Wiki: false }, {}), false);
  assert.equal(on({ Wiki: true }, { "Wiki/architecture": true }), false);
  assert.equal(on({ Wiki: true }, { "Wiki/architecture/deep": true }), false);
  assert.equal(on({ Wiki: true }, { "Wiki/other": true }), true);
  // A truncated list does not carry it.
  assert.equal(on({ Wiki: true }, {}, []), false);
});

test("one row of the notes stands for what the middle shows", () => {
  const view = (screen, vault_path = null, query = {}) => ({ screen, vault_path, vault_query: { text: null, zone: null, ...query } });
  assert.equal(notesRow(view("overview", "Wiki/a.md"), true, true), null);
  assert.equal(notesRow(view("vault"), true, false), "all");
  assert.equal(notesRow(view("vault", null, { zone: "Wiki" }), true, false), "Wiki");
  assert.equal(notesRow(view("vault", null, { text: "x" }), true, false), "heading");
  assert.equal(notesRow(view("vault", "Wiki/a.md"), true, true), "note");
  assert.equal(notesRow(view("vault", "Wiki/a.md"), true, false), "heading");
  // No vault: the heading is the only row there is.
  assert.equal(notesRow(view("vault"), false, false), "heading");
});
