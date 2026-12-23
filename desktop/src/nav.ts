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
