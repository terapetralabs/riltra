// SPDX-License-Identifier: Apache-2.0
import assert from "node:assert/strict";
import test from "node:test";
import { overlays, panelAfterMove, panelShown, projectChange, setPanel } from "./src/nav.ts";

test("only a switch from one project to another is said", () => {
  assert.equal(projectChange(null, "a"), null);
  assert.equal(projectChange("a", "a"), null);
  // Another data folder leaves no project: there is no name to say.
  assert.equal(projectChange("a", null), null);
  assert.equal(projectChange("a", "b"), "Project changed to b. Open tabs and earlier places of a were reset.");
});

const open = (narrow, wide) => ({ narrow, wide });

test("the panel stands beside the page from 1200 px, and each width keeps its own choice", () => {
  assert.equal(overlays(1199), true);
  assert.equal(overlays(1200), false);
  assert.equal(panelShown(open(false, true), 1200), true);
  assert.equal(panelShown(open(false, true), 1199), false);
  assert.equal(panelShown(open(true, false), 800), true);
  assert.equal(panelShown(open(true, false), 1280), false);
  // Closing it on a narrow window leaves the wide one as it was, and the other way round.
  assert.deepEqual(setPanel(open(true, true), 800, false), open(false, true));
  assert.deepEqual(setPanel(open(true, true), 1280, false), open(true, false));
  assert.deepEqual(setPanel(open(false, false), 800, true), open(true, false));
});

test("an open panel closes on a move only where it covers the page", () => {
  assert.deepEqual(panelAfterMove(open(true, false), 800), open(false, false));
  assert.deepEqual(panelAfterMove(open(false, true), 800), open(false, true));
  assert.deepEqual(panelAfterMove(open(true, true), 1280), open(true, true));
});
