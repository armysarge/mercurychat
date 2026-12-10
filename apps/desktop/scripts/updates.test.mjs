// Unit tests for src/updates.ts: the updater's words and notice in the window
// (U1, 9 Dec 2026). Run from the repo root:
// node --test apps/desktop/scripts/updates.test.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { BLOCKERS, UPDATE_STATES, blockerOf, coreStoppedReason, noticeShown, statusKey } from "../src/updates.ts";

const status = (over) => ({
  current: "0.5.0-beta.2",
  state: "idle",
  version: null,
  lastCheckUtc: null,
  canInstall: true,
  enabled: true,
  error: null,
  ...over,
});

test("each state has its words", () => {
  assert.equal(statusKey(status({ state: "upToDate" })), "updates.state.upToDate");
  assert.equal(statusKey(status({ state: "failed", error: "404" })), "updates.state.failed");
  assert.equal(statusKey(status({ state: "idle" })), null, "nothing is said before a check");
});

test("on Windows the notice waits until the update is downloaded", () => {
  assert.equal(noticeShown(status({ state: "available", version: "0.5.0-beta.3" }), null), false);
  assert.equal(noticeShown(status({ state: "downloading", version: "0.5.0-beta.3" }), null), false);
  assert.equal(noticeShown(status({ state: "ready", version: "0.5.0-beta.3" }), null), true);
});

test("on Linux a new version is a notice at once", () => {
  assert.equal(noticeShown(status({ state: "available", version: "0.5.0-beta.3", canInstall: false }), null), true);
});

test("Later hides the notice for that version only", () => {
  const ready = status({ state: "ready", version: "0.5.0-beta.3" });
  assert.equal(noticeShown(ready, "0.5.0-beta.3"), false);
  assert.equal(noticeShown(ready, "0.5.0-beta.2"), true);
});

test("no notice when up to date, failed, or with no version", () => {
  for (const state of ["idle", "checking", "upToDate", "failed"]) {
    assert.equal(noticeShown(status({ state, version: null }), null), false, state);
  }
  assert.equal(noticeShown(status({ state: "ready", version: null }), null), false);
});

test("the core's refusals are recognised, anything else is shown as it is", () => {
  for (const b of BLOCKERS) assert.equal(blockerOf(`updates.blocked.${b}`), b);
  assert.equal(blockerOf("updates.nothingToInstall"), "nothingToInstall");
  assert.equal(blockerOf("the installer could not start"), null);
  assert.equal(blockerOf("updates.blocked.somethingNew"), null);
  assert.deepEqual([...BLOCKERS], ["link", "waiting", "tuning", "transmitting", "beaconSoon"]);
});

test("the core and the window name the same refusals", () => {
  const rs = readFileSync(new URL("../../../crates/mc-core/src/app/service/updates.rs", import.meta.url), "utf8");
  const fromCore = [...rs.matchAll(/"updates\.blocked\.(\w+)"/g)].map((m) => m[1]);
  assert.deepEqual(fromCore, [...BLOCKERS]);
  const shell = readFileSync(new URL("../../../src-tauri/src/updates.rs", import.meta.url), "utf8");
  const states = /pub enum State \{([^}]*)\}/.exec(shell)[1].match(/\w+/g).map((s) => s[0].toLowerCase() + s.slice(1));
  assert.deepEqual(states, [...UPDATE_STATES]);
});

test("an installer that did not start after radio control stopped is told apart", () => {
  assert.equal(coreStoppedReason("updates.coreStopped:access denied"), "access denied");
  assert.equal(coreStoppedReason("Could not install: access denied"), null);
  assert.equal(coreStoppedReason("updates.blocked.link"), null);
  const shell = readFileSync(new URL("../../../src-tauri/src/updates.rs", import.meta.url), "utf8");
  assert.equal(/STOPPED_PREFIX: &str = "([^"]*)"/.exec(shell)[1], "updates.coreStopped:", "the shell sends the prefix the window reads");
});
