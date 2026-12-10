// SPDX-License-Identifier: Apache-2.0
// Build the installer with local paths remapped:  node build-release.mjs
// The remapping is best effort, so e2e/installed.ps1 scans the result.
import { execFileSync } from "node:child_process";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const target = process.env.CARGO_TARGET_DIR ?? join(here, "src-tauri", "target");

// rustc applies the last prefix that matches, so the widest comes first. Paths can reach
// rustc with either slash, so both spellings are mapped.
const remap = [
  [homedir(), "/user"],
  [process.env.CARGO_HOME ?? join(homedir(), ".cargo"), "/cargo"],
  [resolve(here, ".."), "/riltra"],
  [resolve(target), "/target"],
].flatMap(([from, to]) =>
  [...new Set([from.replaceAll("/", "\\"), from.replaceAll("\\", "/")])].map(
    (spelling) => `--remap-path-prefix=${spelling}=${to}`,
  ),
);
// The linker writes the full .pdb path into the executable; keep only the file name.
const flags = [...remap, "-Clink-arg=/PDBALTPATH:%_PDB%"];

execFileSync("cargo", ["tauri", "build"], {
  cwd: here,
  stdio: "inherit",
  // Encoded, because a profile folder can contain spaces.
  env: { ...process.env, CARGO_ENCODED_RUSTFLAGS: flags.join("\x1f") },
});
