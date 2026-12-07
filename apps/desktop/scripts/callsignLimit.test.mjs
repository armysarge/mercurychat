// Unit tests for src/callsignLimit.ts.
// Run from the repo root: node --test apps/desktop/scripts/callsignLimit.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { callsignLimit } from "../src/callsignLimit.ts";

test("callsigns_mercury_can_call_and_cq_from_need_no_warning", () => {
  for (const c of ["ZS6ABC", "zs6abc-7", "N0CALL-100", "ABCDEFGHIJKLMN", " ZS6ABC "]) assert.equal(callsignLimit(c), null, c);
});

test("a_slash_cannot_call_or_cq", () => {
  for (const c of ["ZS6ABC/P", "vk2/zs6abc"]) assert.equal(callsignLimit(c), "profile.callsignNoCallOrCq", c);
});

test("fifteen_characters_cannot_call", () => {
  assert.equal(callsignLimit("ABCDEFGHIJKLMNO"), "profile.callsignNoCall");
});

test("what_is_not_a_callsign_is_left_to_the_form", () => {
  for (const c of ["", "ZS6 ABC", "ZS6ABC!", "ABCDEFGHIJKLMNOP"]) assert.equal(callsignLimit(c), null, c);
});
