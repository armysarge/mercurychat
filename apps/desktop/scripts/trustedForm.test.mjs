// Unit tests for src/trustedForm.ts.
// Run from the repo root: node --test apps/desktop/scripts/trustedForm.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { callsignFromFile, groupFingerprint, publicKeyFileName, sharedUnderAnother } from "../src/trustedForm.ts";

test("the_callsign_is_the_file_name", () => {
  assert.equal(callsignFromFile(String.raw`C:\x\zs6abc-7.pub`), "ZS6ABC-7");
  assert.equal(callsignFromFile("/home/a/N0CALL.PUB"), "N0CALL");
  assert.equal(callsignFromFile("N0CALL"), "N0CALL");
});

test("a_fingerprint_is_read_in_groups_of_four", () => {
  assert.equal(groupFingerprint("66687aadf862bd77"), "6668 7aad f862 bd77");
  assert.equal(groupFingerprint(""), "");
});

test("a_public_key_is_saved_under_the_callsign", () => {
  assert.equal(publicKeyFileName("zs6abc-7"), "ZS6ABC-7.pub");
  assert.equal(publicKeyFileName("ZS6ABC/P"), "ZS6ABC-P.pub");
});

test("a_changed_callsign_means_contacts_need_the_file_again", () => {
  assert.equal(sharedUnderAnother("ZS6ABC", "ZS6NEW"), true);
  assert.equal(sharedUnderAnother("ZS6ABC", "zs6abc"), false);
  assert.equal(sharedUnderAnother(null, "ZS6ABC"), false);
});
