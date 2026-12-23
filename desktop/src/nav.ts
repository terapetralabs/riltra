// SPDX-License-Identifier: Apache-2.0

/** What the window says when the active project changes; `null` when there is nothing to say. */
export function projectChange(before: string | null, after: string | null): string | null {
  if (before === null || after === null || before === after) return null;
  return `Project changed to ${after}. Open tabs and earlier places of ${before} were reset.`;
}
