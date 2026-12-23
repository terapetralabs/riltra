// SPDX-License-Identifier: Apache-2.0
import assert from "node:assert/strict";
import test from "node:test";
import { choiceAfterMove, overlays, panelShown, projectChange } from "./src/nav.ts";

test("only a switch from one project to another is said", () => {
  assert.equal(projectChange(null, "a"), null);
  assert.equal(projectChange("a", "a"), null);
  // Another data folder leaves no project: there is no name to say.
  assert.equal(projectChange("a", null), null);
  assert.equal(projectChange("a", "b"), "Project changed to b. Open tabs and earlier places of a were reset.");
});

test("the panel stands beside the page from 1200 px, and the reader's choice beats the width", () => {
  assert.equal(overlays(1199), true);
  assert.equal(overlays(1200), false);
  assert.equal(panelShown(null, 1200), true);
  assert.equal(panelShown(null, 1199), false);
  assert.equal(panelShown(false, 1280), false);
  assert.equal(panelShown(true, 800), true);
});

test("an open panel closes on a move only where it covers the page", () => {
  assert.equal(choiceAfterMove(true, 800), null);
  assert.equal(choiceAfterMove(null, 800), null);
  // Closed by hand stays closed, and beside the page an open panel stays open.
  assert.equal(choiceAfterMove(false, 800), false);
  assert.equal(choiceAfterMove(true, 1280), true);
  assert.equal(choiceAfterMove(false, 1280), false);
});
