// SPDX-License-Identifier: Apache-2.0
// node --test command.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { coreCommand, repairCommand, shellArg } from "./src/command.ts";

test("a plain repository name stays as it is", () => {
  assert.equal(shellArg("my-repo_1.2"), "my-repo_1.2");
});

test("anything else is one literal PowerShell argument", () => {
  assert.equal(shellArg("demo repo"), "'demo repo'");
  assert.equal(shellArg("a;b $(c) & d"), "'a;b $(c) & d'");
  assert.equal(shellArg("it's"), "'it''s'");
  // PowerShell reads curly quotes as single quotes too.
  assert.equal(shellArg("a’;b"), "'a’’;b'");
});

test("a missing word index gets our own rebuild command", () => {
  assert.equal(repairCommand("concept_not_built", "demo repo"), "riltra index --repo 'demo repo'");
  assert.equal(repairCommand("concept_not_built", "a’;b"), "riltra index --repo 'a’’;b'");
  assert.equal(repairCommand("payload_too_large", "demo"), null);
});

test("a command from the core is rebuilt around our own quoting, or not offered", () => {
  assert.equal(coreCommand("riltra index --repo 'a b'", "a b"), "riltra index --repo 'a b'");
  assert.equal(coreCommand("riltra index --full --repo demo", "demo"), "riltra index --full --repo demo");
  // The repository argument is always written with our own quoting.
  assert.equal(coreCommand("riltra semantic setup --repo 'x\u2019;y'", "x\u2019;y"), "riltra semantic setup --repo 'x\u2019\u2019;y'");
  assert.equal(coreCommand("riltra knowledge restore --repo demo", "demo"), null);
  assert.equal(coreCommand(null, "demo"), null);
});
