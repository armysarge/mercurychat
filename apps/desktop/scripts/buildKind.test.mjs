// Unit tests for src/buildKind.ts: Diagnostics is on the rail for development
// and pre-release builds, not for a release out of beta (owner, 1 Dec).
// Run from the repo root: node --test apps/desktop/scripts/buildKind.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { showDiagnostics } from "../src/buildKind.ts";

test("a beta or other pre-release shows Diagnostics", () => {
  assert.equal(showDiagnostics({ app_version: "0.5.0-beta.1", simulator: false }), true);
  assert.equal(showDiagnostics({ app_version: "1.0.0-rc.2", simulator: false }), true);
  assert.equal(showDiagnostics({ app_version: "1.0.0-alpha", simulator: false }), true);
});

test("a release out of beta does not", () => {
  assert.equal(showDiagnostics({ app_version: "1.0.0", simulator: false }), false);
  assert.equal(showDiagnostics({ app_version: "2.3.1+build.7", simulator: false }), false, "build metadata is not a pre-release");
});

test("a development build always does", () => {
  assert.equal(showDiagnostics({ app_version: "1.0.0", simulator: true }), true);
});

test("before the shell has said, it does not (no flash in a release)", () => {
  assert.equal(showDiagnostics(null), false);
});
