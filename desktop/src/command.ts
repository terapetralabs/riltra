// SPDX-License-Identifier: Apache-2.0

// A repository name may hold spaces, quotes and `;`. For PowerShell: anything but a plain
// name is single-quoted, with every character PowerShell reads as a single quote doubled.
export const shellArg = (value: string) =>
  /^[A-Za-z0-9._-]+$/.test(value) ? value : `'${value.replace(/['‘’‚‛]/g, "$&$&")}'`;
