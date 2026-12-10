// SPDX-License-Identifier: Apache-2.0
// Put the core to bundle in place, refusing anything but the released v0.4.2 Windows
// binary:  node prepare-core.mjs <path to riltra.exe>
import { createHash } from "node:crypto";
import { copyFileSync, mkdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const SHA256 = "5476f012ccacfab5f0678b6e3e4b5d78d4419ba12f53cc4d21c3a889d6d32556";
const source = process.argv[2];
if (!source) throw new Error("usage: node prepare-core.mjs <path to riltra.exe>");
const found = createHash("sha256").update(readFileSync(source)).digest("hex");
if (found !== SHA256) throw new Error(`not the released v0.4.2 core: sha256 ${found}`);
const dir = join(dirname(fileURLToPath(import.meta.url)), "src-tauri", "binaries");
mkdirSync(dir, { recursive: true });
copyFileSync(source, join(dir, "riltra-core-x86_64-pc-windows-msvc.exe"));
// The core's own notices travel with it: they sit next to it in the release archive.
const notices = join(dirname(dir), "notices", "core");
mkdirSync(notices, { recursive: true });
for (const name of ["LICENSE", "NOTICE", "THIRD_PARTY_LICENSES.txt", "sbom.cdx.json"]) {
  copyFileSync(join(dirname(source), name), join(notices, name));
}
console.log(`core ${SHA256} and its notices ready`);
