// Unit tests for src/badges.ts: the counters beside Heard, Broadcasts and
// Chats count only what arrives while that item is not open (owner, 1 Dec).
// Run from the repo root: node --test apps/desktop/scripts/badges.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { Badges, badgeText } from "../src/badges.ts";

test("Heard counts different stations heard while it is closed", () => {
  const b = new Badges();
  b.stationHeard("ZS6ABC");
  b.stationHeard("ZS6ABC"); // heard again: still one station
  b.stationHeard("ZS1XYZ");
  assert.equal(b.count("heard"), 2);
});

test("nothing is counted while the item is open, and opening it clears it", () => {
  const b = new Badges();
  b.stationHeard("ZS6ABC");
  b.setOpen("heard", true);
  assert.equal(b.count("heard"), 0);
  b.stationHeard("ZS1XYZ");
  assert.equal(b.count("heard"), 0, "seen as it arrives");
  b.setOpen("heard", false);
  b.stationHeard("ZS6ABC");
  assert.equal(b.count("heard"), 1, "heard again after closing: new to the operator");
});

test("Broadcasts counts each broadcast once, not its later S/N update", () => {
  const b = new Badges();
  b.broadcastHeard("b1");
  b.broadcastHeard("b1");
  b.broadcastHeard("b2");
  assert.equal(b.count("broadcasts"), 2);
  b.setOpen("broadcasts", true);
  assert.equal(b.count("broadcasts"), 0);
});

test("Chats counts received messages, once each, not one on screen", () => {
  const b = new Badges();
  b.messageReceived("m1", false);
  b.messageReceived("m1", false); // the same message changed again
  b.messageReceived("m2", true); // in the conversation on screen
  b.messageReceived("m3", false);
  assert.equal(b.count("chats"), 2);
  b.setOpen("chats", true);
  b.messageReceived("m4", false);
  assert.equal(b.count("chats"), 0);
});

test("the items are counted apart", () => {
  const b = new Badges();
  b.stationHeard("ZS6ABC");
  b.broadcastHeard("b1");
  b.setOpen("heard", true);
  assert.equal(b.count("broadcasts"), 1);
  assert.equal(b.count("chats"), 0);
});

test("a long absence stays bounded and shows as 99+", () => {
  const b = new Badges();
  for (let i = 0; i < 500; i++) b.stationHeard(`ZS${i}`);
  assert.equal(b.count("heard"), 100);
  assert.equal(badgeText(0), "");
  assert.equal(badgeText(7), "7");
  assert.equal(badgeText(100), "99+");
});

test("a broadcast or message seen once is never counted again", () => {
  const b = new Badges();
  b.broadcastHeard("b1");
  b.messageReceived("m1", false);
  b.setOpen("broadcasts", true);
  b.setOpen("chats", true);
  b.setOpen("broadcasts", false);
  b.setOpen("chats", false);
  b.broadcastHeard("b1"); // its S/N arrives later
  b.messageReceived("m1", false); // the same message changes again
  assert.equal(b.count("broadcasts"), 0);
  assert.equal(b.count("chats"), 0);
  b.messageReceived("m2", true); // shown as it arrived
  b.messageReceived("m2", false);
  assert.equal(b.count("chats"), 0, "seen on screen is seen");
});

test("another station clears every counter", () => {
  const b = new Badges();
  b.stationHeard("ZS6ABC");
  b.broadcastHeard("b1");
  b.messageReceived("m1", false);
  b.clearAll();
  assert.deepEqual([b.count("heard"), b.count("broadcasts"), b.count("chats")], [0, 0, 0]);
});
