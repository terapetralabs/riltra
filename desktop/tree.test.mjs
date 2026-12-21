// SPDX-License-Identifier: Apache-2.0
import assert from "node:assert/strict";
import test from "node:test";
import { folders } from "./src/tree.ts";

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
