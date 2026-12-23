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

/** The reader's own choice, else open where there is room beside the page. */
export function panelShown(choice: boolean | null, width: number): boolean {
  return choice ?? !overlays(width);
}

/** A panel covering the page does not follow the reader to another place. */
export function choiceAfterMove(choice: boolean | null, width: number): boolean | null {
  return overlays(width) && choice ? null : choice;
}
