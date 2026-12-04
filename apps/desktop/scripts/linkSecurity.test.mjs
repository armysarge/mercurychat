// Unit tests for src/linkSecurity.ts.
// Run from the repo root: node --test apps/desktop/scripts/linkSecurity.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { peerFingerprint, switchBusy, switchShown } from "../src/linkSecurity.ts";

const state = (over) => ({ available: true, hasKey: false, acknowledged: false, on: false, ...over });

test("the_switch_appears_once_encryption_can_be_turned_on", () => {
  assert.equal(switchShown(state({}), "builtIn"), false);
  assert.equal(switchShown(state({ acknowledged: true }), "builtIn"), false);
  assert.equal(switchShown(state({ acknowledged: true, hasKey: true }), "builtIn"), true);
  assert.equal(switchShown(state({ acknowledged: true }), "existing"), true);
  assert.equal(switchShown(state({}), "existing"), false);
  // A switch that is on can always be reached, to turn it off.
  assert.equal(switchShown(state({ on: true }), "builtIn"), true);
  assert.equal(switchShown(state({ on: true }), undefined), false);
});

test("the_switch_waits_for_the_end_of_a_call_or_session", () => {
  for (const s of ["calling", "negotiating", "connected", "draining"]) assert.equal(switchBusy(s), true, s);
  for (const s of ["unavailable", "attaching", "ready", "listening", "recovering", "faulted"]) assert.equal(switchBusy(s), false, s);
});

test("the_peers_fingerprint_comes_from_the_trusted_list", () => {
  const trusted = [{ callsign: "ZS6ABC-7", fingerprint: "66687aadf862bd77" }];
  assert.equal(peerFingerprint(trusted, "zs6abc-7"), "66687aadf862bd77");
  assert.equal(peerFingerprint(trusted, "ZS6ABC"), null);
});
