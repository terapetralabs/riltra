// SPDX-License-Identifier: Apache-2.0
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { animates, canOpen, closesSettings, crumbs, detailsShown, folderCardShown, formKey, headingWait, opens, overlays, panelAfterMove, panelShown, projectChange, setPanel, wantsTab } from "./src/nav.ts";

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

/** A button with a row's handlers attached: `send` says whether the page's own action was stopped. */
function button() {
  const log = [];
  const node = new EventTarget();
  const detach = opens(() => log.push("here"), () => log.push("tab"))(node);
  const send = (type, over) => {
    const event = Object.assign(new Event(type, { cancelable: true }), press(), over);
    delete event.preventDefault;
    node.dispatchEvent(event);
    return event.defaultPrevented;
  };
  return { log, send, detach };
}

test("a row opens here or in a new tab, and a right click opens nothing", () => {
  const { log, send, detach } = button();
  send("click");
  send("click", { ctrlKey: true });
  send("auxclick", { button: 1 });
  assert.deepEqual(log, ["here", "tab", "tab"]);
  // The right button raises auxclick too, with Ctrl held or not.
  send("auxclick", { button: 2 });
  send("auxclick", { button: 2, ctrlKey: true });
  assert.equal(log.length, 3);
  // The middle button must not start the page's autoscroll.
  assert.equal(send("mousedown", { button: 0 }), false);
  assert.equal(send("mousedown", { button: 1 }), true);
  // A row drawn again takes its old handlers with it.
  detach();
  send("click");
  assert.equal(log.length, 3);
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
  const { log, send } = button();
  assert.equal(send("keydown", { key: "Enter" }), false);
  assert.equal(send("keydown", { key: "a", ctrlKey: true }), false);
  assert.deepEqual(log, []);
  // Stopped, so a browser that does raise `click` does not open a second one.
  assert.equal(send("keydown", { key: "Enter", ctrlKey: true }), true);
  assert.equal(send("keydown", { key: "Enter", metaKey: true }), true);
  assert.deepEqual(log, ["tab", "tab"]);
});

const folderAt = (state, folder_path = "a") => ({ folder: { state }, folder_path });

test("the settings dialog closes itself only when the folder becomes ready", () => {
  for (const before of ["queued", "checking", "empty", "unavailable", "failed", "cancelled", "timed-out"]) {
    assert.equal(closesSettings(folderAt(before), folderAt("ready")), true, before);
  }
  assert.equal(closesSettings(folderAt("ready"), folderAt("ready", "b")), true);
  // Nothing changed: opening it on a ready folder, or a cancelled picker.
  assert.equal(closesSettings(folderAt("ready"), folderAt("ready")), false);
  for (const after of ["queued", "checking", "empty", "unavailable", "failed", "cancelled", "timed-out"]) {
    assert.equal(closesSettings(folderAt("ready"), folderAt(after, "b")), false, after);
  }
});

test("the folder card stands where the folder cannot be used, and on the empty first screen", () => {
  const none = { state: "idle" };
  const missing = { state: "failed", error: "vault_missing" };
  const card = (state, screen, vault_status = none) => folderCardShown({ ...folderAt(state), screen, vault_status });
  assert.equal(card("ready", "overview", missing), false);
  assert.equal(card("empty", "vault", missing), true);
  // A vault to read is the page itself; until the core says there is none, nothing is claimed.
  assert.equal(card("empty", "vault", { state: "done" }), false);
  assert.equal(card("empty", "vault", none), false);
  assert.equal(card("empty", "vault", { state: "failed", error: "vault_invalid" }), false);
  assert.equal(card("empty", "overview"), true);
  for (const state of ["queued", "checking", "unavailable", "failed", "cancelled", "timed-out"]) {
    assert.equal(card(state, "vault", missing), true, state);
    assert.equal(card(state, "overview"), true, state);
  }
});

test("focus waits for a heading only while the map is on its way and the reader stays", () => {
  const at = 7;
  const now = (map, location_generation = at) => ({ location_generation, map: { state: map } });
  assert.equal(headingWait(at, now("queued"), true, false), "wait");
  assert.equal(headingWait(at, now("loading"), true, false), "wait");
  assert.equal(headingWait(at, now("done"), true, true), "focus");
  // No heading will come: the load failed or stopped, or the report lists no areas.
  for (const state of ["failed", "cancelled", "timed-out", "done"]) assert.equal(headingWait(at, now(state), true, false), "drop", state);
  // Another place, project or folder, or focus moved by the reader: nothing is taken from them.
  assert.equal(headingWait(at, now("done", at + 1), true, true), "drop");
  assert.equal(headingWait(at, now("done"), false, true), "drop");
});

test("the graph shows the panel only when asked", () => {
  assert.equal(detailsShown(true, false, true), false);
  assert.equal(detailsShown(true, true, false), true);
  assert.equal(detailsShown(false, false, true), true);
  assert.equal(detailsShown(false, true, false), false);
});

test("animation follows the system until the switch is touched", () => {
  // Never touched: the system's setting, either way.
  assert.equal(animates(null, false), true);
  assert.equal(animates(null, true), false);
  // Touched: the choice, also against the system.
  assert.equal(animates(true, true), true);
  assert.equal(animates(false, false), false);
});

test("the style sheet goes by the app's own setting, not by the system alone", () => {
  const css = readFileSync(new URL("./src/app.css", import.meta.url), "utf8");
  assert.doesNotMatch(css, /@media[^{]*prefers-reduced-motion/);
  // `:where` adds no weight: the two blocks keep the order of precedence they had.
  assert.match(css, /:where\(\[data-motion="off"\]\) \* \{ animation: none !important; transition: none !important; \}/);
});
