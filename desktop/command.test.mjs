// SPDX-License-Identifier: Apache-2.0
// node --test command.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { shellArg } from "./src/command.ts";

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
