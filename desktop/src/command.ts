// SPDX-License-Identifier: Apache-2.0

// A repository name may hold spaces, quotes and `;`. For PowerShell: anything but a plain
// name is single-quoted, with every character PowerShell reads as a single quote doubled.
export const shellArg = (value: string) =>
  /^[A-Za-z0-9._-]+$/.test(value) ? value : `'${value.replace(/['‘’‚‛]/g, "$&$&")}'`;

// A refusal that a rebuild cures. The command is ours, not the one inside the message.
export const repairCommand = (error: string, repo: string) =>
  error === "concept_not_built" ? `riltra index --repo ${shellArg(repo)}` : null;

// `next_actions[].command` of the core is only ever copied. Its repository argument is
// written again here, and anything but the commands that read or rebuild an index is not
// offered.
export const coreCommand = (command: string | null, repo: string) => {
  const known = /^riltra (?:index(?: --full)?|semantic setup) --repo /.exec(command ?? "");
  return known ? known[0] + shellArg(repo) : null;
};
