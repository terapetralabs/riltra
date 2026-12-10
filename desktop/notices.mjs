// SPDX-License-Identifier: Apache-2.0
// Licence notices and the dependency inventory of the Windows package.
//
//   node notices.mjs                     write src-tauri/notices/ and inventory-windows.txt
//   node notices.mjs --release <exe>     the gate before an installer is shared: also fails
//                                        when anything is unresolved or has drifted
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { basename, dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const out = join(here, "src-tauri", "notices");
const manifest = join(here, "src-tauri", "Cargo.toml");

// Approved by the owner on 2026-12-10, for these exact versions (docs/licensing.md).
const APPROVED_MPL = [
  "cssparser 0.38.0",
  "cssparser-macros 0.7.1",
  "dtoa-short 0.3.5",
  "option-ext 0.2.0",
  "selectors 0.41.0",
];
const PERMISSIVE =
  /^(MIT|MIT-0|Apache-2\.0( WITH LLVM-exception)?|BSD-[23]-Clause|ISC|Zlib|Unlicense|0BSD|CC0-1\.0|Unicode-3\.0)$/;
// Published without a licence file; the sibling crate of the same project carries it.
const BORROWED = { "alloc-stdlib": "alloc-no-stdlib" };
// The WebView2 loader is linked into the executable from webview2-com-sys, which does not
// carry the SDK's licence. It is copied here byte for byte from the SDK package. A new
// loader means a new SDK package, so both digests are pinned together.
const WEBVIEW2 = join(here, "third-party", "webview2-sdk-LICENSE.txt");
const SDK = {
  version: "1.0.3800.47",
  loader: "89c6b872783b8f6c3cedbff618adb42082d455c615453ae10cfc753f1e8f25d8",
  licence: "0af8f1b807512aae39c2ac1aa4d0cae65cabecb6fd554b8439a5162a0d6eca55",
};

export function treeSet(text) {
  const set = new Map();
  for (const line of text.split("\n")) {
    const found = /^(\S+) v(\S+)[^|]*\|(.*?)( \(\*\))?$/.exec(line.trim());
    if (found) set.set(`${found[1]} ${found[2]}`, found[3].replaceAll("/", " OR "));
  }
  return set;
}

export function classify(shipped, all) {
  return [...all.keys()].sort().map((key) => {
    const [name, version] = key.split(" ");
    return { name, version, license: all.get(key), ships: shipped.has(key) };
  });
}

export function cratesInExe(bytes) {
  const paths = bytes
    .toString("latin1")
    .matchAll(/index\.crates\.io-[0-9a-f]{16}[\\/]([A-Za-z0-9_-]+-\d+\.\d+\.\d+[^\\/\0]*)/g);
  return [...new Set([...paths].map((m) => m[1]))].sort();
}

export function notShipped(inExe, inventory) {
  const shipped = new Set(
    inventory
      .split(/\r?\n/)
      .map((line) => line.split("\t"))
      .filter((row) => row[0] === "cargo" && row[4] === "shipped")
      .map((row) => `${row[1]}-${row[2]}`),
  );
  return inExe.filter((c) => !shipped.has(c));
}

const sha256 = (file) => createHash("sha256").update(readFileSync(file)).digest("hex");

export const sourceLink =(name, version) =>
  `https://static.crates.io/crates/${name}/${name}-${version}.crate`;

export function unaccepted(rows) {
  const permitted = (license) =>
    license.split(" AND ").every((part) =>
      part.replace(/[()]/g, "").split(" OR ").some((id) => PERMISSIVE.test(id.trim())),
    );
  return rows.filter((r) => !permitted(r.license) && !APPROVED_MPL.includes(`${r.name} ${r.version}`));
}

const run = (command, args) =>
  execFileSync(command, args, { encoding: "utf8", maxBuffer: 1 << 26, cwd: here });

const tree = (edges) =>
  treeSet(
    run("cargo", [
      "tree", "--locked", "--manifest-path", manifest, "--target", "x86_64-pc-windows-msvc",
      "--features", "tauri/custom-protocol", "--prefix", "none", "-f", "{p}|{l}", "-e", edges,
    ]),
  );

const licenceFiles = (dir) =>
  readdirSync(dir, { withFileTypes: true })
    .filter((e) => e.isFile() && /^(licen[cs]e|copying|notice|unlicense)/i.test(e.name))
    .map((e) => join(dir, e.name))
    .sort();

const section = (title, files) =>
  `-----\n${title}\n-----\n` +
  files.map((f) => `\n[${basename(f)}]\n${readFileSync(f, "utf8").trimEnd()}\n`).join("") +
  "\n";

// The npm packages whose code is in the built page, read from its source map.
async function pagePackages() {
  const { build } = await import("vite");
  const result = await build({ root: here, logLevel: "silent", build: { write: false, sourcemap: true } });
  const names = new Set();
  for (const chunk of [result].flat().flatMap((r) => r.output)) {
    for (const source of chunk.map?.sources ?? []) {
      const inside = source.split("node_modules/").at(1);
      if (inside) names.add(inside.split("/").slice(0, inside.startsWith("@") ? 2 : 1).join("/"));
    }
  }
  return [...names].sort().map((name) => {
    const dir = join(here, "node_modules", name);
    const meta = JSON.parse(readFileSync(join(dir, "package.json"), "utf8"));
    return { name, version: meta.version, license: meta.license, ships: true, dir };
  });
}

async function main(release, exe, inventoryFile) {
  const problems = [];
  const crates = classify(tree("normal,no-proc-macro"), tree("normal,build")).filter(
    (c) => c.name !== "riltra-desktop",
  );
  const metadata = JSON.parse(run("cargo", ["metadata", "--format-version", "1", "--locked", "--manifest-path", manifest]));
  const packages = new Map(metadata.packages.map((p) => [`${p.name} ${p.version}`, p]));
  const dirOf = (key) => dirname(packages.get(key).manifest_path);
  const shipped = crates.filter((c) => c.ships);
  const page = await pagePackages();
  for (const r of unaccepted([...shipped, ...page])) {
    problems.push(`${r.name} ${r.version}: licence "${r.license}" is not approved`);
  }

  const mpl = shipped.filter((c) => /MPL/.test(c.license));
  let text =
    "Third-party software in the Riltra desktop package for Windows\n\n" +
    "Riltra itself is under Apache-2.0 (LICENSE, NOTICE). The bundled core riltra-core.exe\n" +
    "has its own notices in the core folder. The Rust standard library is covered by\n" +
    "rust-standard-library.html.\n\n" +
    "Source code under the Mozilla Public License 2.0\n" +
    "These components are included unmodified, in executable form. The source of the exact\n" +
    "version used is available at the address given, under the MPL-2.0.\n\n" +
    mpl
      .map((c) => `${c.name} ${c.version}\nSource: ${sourceLink(c.name, c.version)}\nProject: ${packages.get(`${c.name} ${c.version}`).repository}\n\n`)
      .join("");

  for (const c of shipped) {
    const key = `${c.name} ${c.version}`;
    let files = licenceFiles(dirOf(key));
    if (!files.length && BORROWED[c.name]) {
      const donor = [...packages.keys()].find((k) => k.startsWith(`${BORROWED[c.name]} `));
      files = donor ? licenceFiles(dirOf(donor)) : [];
    }
    if (!files.length && c.license.split(" OR ").includes("MIT")) {
      const sysroot = run("rustc", ["--print", "sysroot"]).trim();
      const mit = readFileSync(join(sysroot, "share", "doc", "rust", "licenses", "MIT.txt"), "utf8");
      const holders = packages.get(key).authors.join(", ") || `The ${c.name} authors`;
      text += `-----\n${key} (${c.license})\n-----\nCopyright (c) ${holders}\n\n${mit.slice(mit.indexOf("Permission")).trimEnd()}\n\n`;
      continue;
    }
    if (!files.length) problems.push(`${key}: no licence text found`);
    text += section(`${key} (${c.license})`, files);
  }
  for (const p of page) text += section(`${p.name} ${p.version} (${p.license}, npm)`, licenceFiles(p.dir));

  const tauriTools = join(process.env.LOCALAPPDATA, "tauri");
  const newest = (dir, prefix) =>
    existsSync(dir) && readdirSync(dir).filter((n) => n.startsWith(prefix)).sort().at(-1);
  const nsis = newest(tauriTools, "NSIS-3");
  const plugin = newest(join(tauriTools, "NSIS-plugins"), "nsis_tauri_utils-");
  if (nsis && plugin) {
    text += section(`${nsis} (installer and uninstaller)`, [join(tauriTools, nsis, "COPYING")]);
    text += section(plugin, licenceFiles(join(tauriTools, "NSIS-plugins", plugin)));
  } else {
    problems.push("NSIS licences not found: build the installer once, then run again");
  }
  mkdirSync(out, { recursive: true });
  if (existsSync(WEBVIEW2) && sha256(WEBVIEW2) === SDK.licence) {
    text += section(`Microsoft Edge WebView2 SDK ${SDK.version} (loader)`, [WEBVIEW2]);
    copyFileSync(WEBVIEW2, join(out, "webview2-sdk-LICENSE.txt"));
  } else {
    problems.push(`third-party/webview2-sdk-LICENSE.txt is not the licence of SDK ${SDK.version}`);
  }
  writeFileSync(join(out, "THIRD_PARTY_NOTICES.txt"), text);
  copyFileSync(join(here, "..", "LICENSE"), join(out, "LICENSE"));
  copyFileSync(join(here, "..", "NOTICE"), join(out, "NOTICE"));
  const sysroot = run("rustc", ["--print", "sysroot"]).trim();
  copyFileSync(join(sysroot, "share", "doc", "rust", "COPYRIGHT-library.html"), join(out, "rust-standard-library.html"));
  if (!existsSync(join(out, "core", "THIRD_PARTY_LICENSES.txt"))) {
    problems.push("core notices are missing: run prepare-core.mjs");
  }

  const rows = [...crates.map((c) => ["cargo", c]), ...page.map((p) => ["npm", p])];
  const inventory =
    "# Windows x86_64 dependency inventory of desktop/, written by notices.mjs.\n" +
    "# shipped = code in the installed files; build-only = used to build, not distributed.\n" +
    rows.map(([kind, r]) => `${kind}\t${r.name}\t${r.version}\t${r.license}\t${r.ships ? "shipped" : "build-only"}\n`).join("");
  const committed = join(here, "inventory-windows.txt");

  if (release) {
    if (!existsSync(committed) || readFileSync(committed, "utf8").replaceAll("\r", "") !== inventory) {
      problems.push("inventory-windows.txt differs from this build: run without --release and review it");
    }
    // The loader this build linked is in the build script's output folder.
    const builds = join(metadata.target_directory, "release", "build");
    const loaders = (existsSync(builds) ? readdirSync(builds) : [])
      .map((d) => join(builds, d, "out", "x64", "WebView2LoaderStatic.lib"))
      .filter((f) => f.includes("webview2-com-sys-") && existsSync(f));
    if (!loaders.length || loaders.some((f) => sha256(f) !== SDK.loader)) {
      problems.push(`the build's WebView2 loader is not the one of SDK ${SDK.version}`);
    } else console.log(`webview2 loader of the build matches SDK ${SDK.version}`);

    const seen = cratesInExe(readFileSync(exe));
    if (!seen.length) problems.push("no crate paths found in the executable: this check cannot run");
    const listed = existsSync(inventoryFile) ? readFileSync(inventoryFile, "utf8") : "";
    for (const c of notShipped(seen, listed)) problems.push(`in the executable but not listed as shipped: ${c}`);
    // The link answers with a file of the size of the .crate cargo built from, and that
    // .crate has the checksum in Cargo.lock. Headers only: nothing is downloaded.
    const lock = readFileSync(join(here, "src-tauri", "Cargo.lock"), "utf8");
    const cache = join(process.env.CARGO_HOME ?? join(homedir(), ".cargo"), "registry", "cache");
    for (const c of mpl) {
      const url = sourceLink(c.name, c.version);
      const file = readdirSync(cache)
        .map((index) => join(cache, index, `${c.name}-${c.version}.crate`))
        .find(existsSync);
      const bytes = file ? readFileSync(file) : Buffer.alloc(0);
      const response = await fetch(url, { method: "HEAD" });
      const same =
        response.ok &&
        Number(response.headers.get("content-length")) === bytes.length &&
        lock.includes(createHash("sha256").update(bytes).digest("hex"));
      if (!same) problems.push(`${url}: does not match the source that was built (${response.status})`);
      else console.log(`source link ok: ${url}`);
    }
    console.log(`executable: ${seen.length} crates recognised`);
  } else {
    writeFileSync(committed, inventory);
  }

  console.log(
    `crates shipped ${shipped.length}, build-only ${crates.length - shipped.length}; npm shipped ${page.length}; ` +
      `MPL shipped: ${mpl.map((c) => `${c.name} ${c.version}`).join(", ") || "none"}`,
  );
  for (const p of problems) console.log(`OPEN: ${p}`);
  if (release && problems.length) process.exit(1);
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [mode, exe, flag, other] = process.argv.slice(2);
  const release = mode === "--release";
  if (release && !exe) throw new Error("usage: node notices.mjs --release <riltra-desktop.exe> [--inventory <file>]");
  await main(release, exe, flag === "--inventory" ? other : join(here, "inventory-windows.txt"));
}
