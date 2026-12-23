// SPDX-License-Identifier: Apache-2.0
import assert from "node:assert/strict";
import test from "node:test";
import { canOpen, crumbs, formKey, opens, overlays, panelAfterMove, panelShown, projectChange, setPanel, wantsTab } from "./src/nav.ts";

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

test("the scope form is read again on a move or a new request, not on any other snapshot", () => {
  const at = (history_move, scope, base = null) => formKey({ history_move, changeset: { scope, base } });
  assert.equal(at(1, "compare", "main"), at(1, "compare", "main"));
  // A tree row goes back to the root without a history move.
  assert.notEqual(at(1, "compare", "main"), at(1, "all"));
  assert.notEqual(at(1, "compare", "main"), at(1, "compare", "dev"));
  // Back to the same request still drops what was picked and not loaded.
  assert.notEqual(at(1, "all"), at(2, "all"));
  assert.notEqual(formKey({ history_move: 1, changeset: null }), at(1, "staged"));
});

const press = (over) => ({ button: 0, ctrlKey: false, metaKey: false, preventDefault() {}, ...over });

test("Ctrl, Cmd and the middle button ask for a new tab", () => {
  assert.equal(wantsTab(press()), false);
  assert.equal(wantsTab(press({ ctrlKey: true })), true);
  assert.equal(wantsTab(press({ metaKey: true })), true);
  assert.equal(wantsTab(press({ button: 1 })), true);
  assert.equal(wantsTab(press({ button: 2 })), false);
});

test("a row opens here or in a new tab, and a right click opens nothing", () => {
  const log = [];
  const row = opens(() => log.push("here"), () => log.push("tab"));
  row.onclick(press());
  row.onclick(press({ ctrlKey: true }));
  row.onauxclick(press({ button: 1 }));
  assert.deepEqual(log, ["here", "tab", "tab"]);
  // The right button raises auxclick too, with Ctrl held or not.
  row.onauxclick(press({ button: 2 }));
  row.onauxclick(press({ button: 2, ctrlKey: true }));
  assert.equal(log.length, 3);
  // The middle button must not start the page's autoscroll.
  let stopped = 0;
  row.onmousedown(press({ button: 0, preventDefault: () => stopped++ }));
  row.onmousedown(press({ button: 1, preventDefault: () => stopped++ }));
  assert.equal(stopped, 1);
});

test("an entry point or hub opens with a position or a name, else not at all", () => {
  assert.equal(canOpen({ line: 3, col: 1, name: null }), true);
  assert.equal(canOpen({ line: null, col: null, name: "run" }), true);
  assert.equal(canOpen({ line: 3, col: null, name: "run" }), true);
  assert.equal(canOpen({ line: 3, col: null, name: null }), false);
  assert.equal(canOpen({ line: null, col: null, name: null }), false);
});

const at = (screen, over = {}, label = null) => ({ screen, repo: "one", vault_path: null, tabs: [{ label }], active: 0, ...over });
const text = (t) => ({ text: t, to: null });

test("the location names the project and the zone as ways back, and never the last step", () => {
  assert.deepEqual(crumbs(at("vault", { vault_path: "Wiki/a/b.md" })), [{ text: "Wiki", to: { zone: "Wiki" } }, text("a"), text("b")]);
  // A top folder that is no zone, and a note that is all there is, are text.
  assert.deepEqual(crumbs(at("vault", { vault_path: "Other/a.md" })), [text("Other"), text("a")]);
  assert.deepEqual(crumbs(at("vault", { vault_path: "Wiki.md" })), [text("Wiki")]);
  const one = { text: "one", to: { repo: "one" } };
  assert.deepEqual(crumbs(at("code", {}, "main")), [one, text("Code"), text("main")]);
  assert.deepEqual(crumbs(at("knowledge")), [one, text("Project records")]);
  // The notes belong to no project; without a project there is none to name.
  assert.deepEqual(crumbs(at("vault", {}, "Wiki")), [text("Notes"), text("Wiki")]);
  assert.deepEqual(crumbs(at("overview", { repo: null })), [text("Overview")]);
});

// A focused button raises `click` for Enter, but not for Ctrl+Enter.
test("Ctrl+Enter on a row opens one new tab, and plain Enter is left to the button", () => {
  const log = [];
  const row = opens(() => log.push("here"), () => log.push("tab"));
  let stopped = 0;
  const key = (over) => press({ key: "Enter", preventDefault: () => stopped++, ...over });
  row.onkeydown(key());
  row.onkeydown(key({ key: "a", ctrlKey: true }));
  assert.deepEqual([log, stopped], [[], 0]);
  row.onkeydown(key({ ctrlKey: true }));
  row.onkeydown(key({ metaKey: true }));
  // Stopped, so a browser that does raise `click` does not open a second one.
  assert.deepEqual([log, stopped], [["tab", "tab"], 2]);
});
