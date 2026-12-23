// SPDX-License-Identifier: Apache-2.0
import assert from "node:assert/strict";
import test from "node:test";
import { projectChange } from "./src/nav.ts";

test("only a switch from one project to another is said", () => {
  assert.equal(projectChange(null, "a"), null);
  assert.equal(projectChange("a", "a"), null);
  // Another data folder leaves no project: there is no name to say.
  assert.equal(projectChange("a", null), null);
  assert.equal(projectChange("a", "b"), "Project changed to b. Open tabs and earlier places of a were reset.");
});
