// SPDX-License-Identifier: Apache-2.0
import assert from "node:assert/strict";
import { test } from "node:test";
import { classify, cratesInExe, sourceLink, treeSet, unaccepted } from "./notices.mjs";

test("a crate only in the build graph is build-only, one in both ships", () => {
  const shipped = treeSet("a v1.0.0|MIT\nb v2.0.0|MPL-2.0 (*)\n");
  const all = treeSet("a v1.0.0|MIT\nb v2.0.0|MPL-2.0\nc v3.0.0 (proc-macro)|MPL-2.0\n");
  assert.deepEqual(classify(shipped, all), [
    { name: "a", version: "1.0.0", license: "MIT", ships: true },
    { name: "b", version: "2.0.0", license: "MPL-2.0", ships: true },
    { name: "c", version: "3.0.0", license: "MPL-2.0", ships: false },
  ]);
});

test("crate paths are read from an executable, with either separator", () => {
  const bytes = Buffer.from(
    "\0x\x5cindex.crates.io-1949cf8c6b5b557f\x5cdtoa-short-0.3.5\x5csrc\x5clib.rs\0" +
      "/index.crates.io-0123456789abcdef/serde_json-1.0.157/src/a.rs\0" +
      "dtoa-short-9.9.9 outside a registry path\0",
    "latin1",
  );
  assert.deepEqual(cratesInExe(bytes), ["dtoa-short-0.3.5", "serde_json-1.0.157"]);
});

test("only the five approved MPL crate versions pass besides permissive ones", () => {
  const row = (name, version, license) => ({ name, version, license, ships: true });
  const rows = [
    row("a", "1.0.0", "MIT OR Apache-2.0 OR LGPL-2.1-or-later"),
    row("b", "1.0.0", "(MIT OR Apache-2.0) AND Unicode-3.0"),
    row("c", "1.0.0", "Apache-2.0 WITH LLVM-exception"),
    row("option-ext", "0.2.0", "MPL-2.0"),
    row("option-ext", "0.2.1", "MPL-2.0"),
    row("d", "1.0.0", "MPL-2.0"),
    row("e", "1.0.0", "MIT AND GPL-3.0-only"),
  ];
  assert.deepEqual(unaccepted(rows).map((r) => `${r.name} ${r.version}`), [
    "option-ext 0.2.1",
    "d 1.0.0",
    "e 1.0.0",
  ]);
});

test("the source link names the exact published version", () => {
  assert.equal(
    sourceLink("option-ext", "0.2.0"),
    "https://static.crates.io/crates/option-ext/option-ext-0.2.0.crate",
  );
});
