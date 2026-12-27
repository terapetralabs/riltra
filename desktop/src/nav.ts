// SPDX-License-Identifier: Apache-2.0

/** What the window says when the active project changes; `null` when there is nothing to say. */
export function projectChange(before: string | null, after: string | null): string | null {
  if (before === null || after === null || before === after) return null;
  return `Project changed to ${after}. Open tabs and earlier places of ${before} were reset.`;
}

/** Under this width the right panel covers the page instead of standing beside it. */
export function overlays(width: number): boolean {
  return width < 1200;
}

/** Whether the right panel is open, kept apart for the two layouts: closing it where it
 *  covers the page must not close it where it stands beside the page. */
export type PanelOpen = { narrow: boolean; wide: boolean };

export function panelShown(open: PanelOpen, width: number): boolean {
  return overlays(width) ? open.narrow : open.wide;
}

export function setPanel(open: PanelOpen, width: number, shown: boolean): PanelOpen {
  return { ...open, [overlays(width) ? "narrow" : "wide"]: shown };
}

/** A panel covering the page does not follow the reader to another place. */
export function panelAfterMove(open: PanelOpen, width: number): PanelOpen {
  return overlays(width) ? { ...open, narrow: false } : open;
}

/** A form that mirrors a request is read again when this changes, not on every snapshot: on a
 *  history move, and when the adapter changes the request itself (a tree row going to the root). */
export function formKey(view: { history_move: number; changeset: { scope: string; base: string | null } | null }): string {
  return JSON.stringify([view.history_move, view.changeset?.scope, view.changeset?.base]);
}

type Press = { ctrlKey: boolean; metaKey: boolean; button?: number; preventDefault(): void };

export const screenNames = { overview: "Overview", changes: "Changes", code: "Code", knowledge: "Project records", vault: "Notes" } as const;

/** Whether what was pressed asks for a new tab: Ctrl or Cmd, or the middle button. */
export function wantsTab(e: Press): boolean {
  return e.ctrlKey || e.metaKey || e.button === 1;
}

/** The handlers of a row that opens something, for `{@attach}`: handlers spread onto an
 *  element would bundle another package, `clsx`, into the page. The middle button raises
 *  `auxclick`, not `click`, and so does the right one. */
export function opens(here: () => void, tab: () => void) {
  const handlers: Record<string, (e: Press & { key?: string }) => void> = {
    click: (e) => (wantsTab(e) ? tab() : here()),
    auxclick: (e) => {
      if (e.button === 1) tab();
    },
    keydown: (e) => {
      if (e.key !== "Enter" || !wantsTab(e)) return;
      e.preventDefault();
      tab();
    },
    mousedown: (e) => {
      if (e.button === 1) e.preventDefault();
    },
  };
  return (node: EventTarget) => {
    const listeners = Object.entries(handlers) as unknown as [string, EventListener][];
    for (const [type, listener] of listeners) node.addEventListener(type, listener);
    return () => {
      for (const [type, listener] of listeners) node.removeEventListener(type, listener);
    };
  };
}

/** Whether an entry point or hub can be opened: the adapter's `area_selector` rule. */
export function canOpen(row: { line: number | null; col: number | null; name: string | null }): boolean {
  return (row.line !== null && row.col !== null) || row.name !== null;
}

export type Crumb = { text: string; to: null | { repo: string } | { zone: string } };

/** Where the tab is: a note by its folders, anything else by its project, screen and label.
 *  The project and the zone are ways back; the last step is where the reader is. */
export function crumbs(view: {
  screen: keyof typeof screenNames; repo: string | null; vault_path: string | null;
  tabs: { label: string | null }[]; active: number;
}): Crumb[] {
  const text = (text: string): Crumb => ({ text, to: null });
  let trail: Crumb[];
  if (view.screen === "vault" && view.vault_path) {
    trail = view.vault_path.replace(/\.md$/, "").split("/").map((part, i) =>
      i === 0 && ["Scratch", "Workspace", "Wiki"].includes(part) ? { text: part, to: { zone: part } } : text(part));
  } else {
    const label = view.tabs[view.active]?.label;
    // The notes belong to no project.
    const project = view.screen !== "vault" && view.repo ? [{ text: view.repo, to: { repo: view.repo } }] : [];
    trail = [...project, text(screenNames[view.screen]), ...(label ? [text(label)] : [])];
  }
  trail[trail.length - 1].to = null;
  return trail;
}

type FolderNow = { folder: { state: string }; folder_path: string };

/** The settings dialog closes itself when the folder becomes usable, not on the press that
 *  asked for it: a cancelled picker or a folder that cannot be used leaves it open. */
export function closesSettings(before: FolderNow, after: FolderNow): boolean {
  return after.folder.state === "ready" && (before.folder.state !== "ready" || before.folder_path !== after.folder_path);
}

/** Whether the data folder is shown on the page: it cannot be used, or it is empty and the
 *  first screen has no vault to show either. */
export function folderCardShown(view: FolderNow & { screen: string; vault_status: { state: string; error?: string } }): boolean {
  if (view.folder.state === "ready") return false;
  if (view.screen !== "vault" || view.folder.state !== "empty") return true;
  return view.vault_status.state === "failed" && view.vault_status.error === "vault_missing";
}

/** Back, Forward and a tab switch aim focus at the page's heading. An Overview page has its
 *  heading only once the map is back, so focus waits on the page for it. `at` is the place
 *  waited for: the location generation changes with every move, project and folder. */
export function headingWait(at: number, now: { location_generation: number; map: { state: string } }, onPage: boolean, heading: boolean): "wait" | "focus" | "drop" {
  if (now.location_generation !== at || !onPage) return "drop";
  if (heading) return "focus";
  return now.map.state === "queued" || now.map.state === "loading" ? "wait" : "drop";
}

/** The graph keeps its own choice, closed until asked for; other screens go by the window's. */
export function detailsShown(graphView: boolean, graphPanel: boolean, windowShown: boolean): boolean {
  return graphView ? graphPanel : windowShown;
}

/** Whether the app moves: the switch's choice once it was touched, else the system's setting. */
export const animates = (choice: boolean | null, systemReduced: boolean): boolean => choice ?? !systemReduced;
