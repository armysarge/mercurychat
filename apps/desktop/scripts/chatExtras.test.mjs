// Unit tests for src/chatExtras.ts: the chat extras' rules in the window
// (9 Dec 2026): when "is typing" shows and goes out, the ping result's text,
// auto-away, and the reaction set. Run from the repo root:
// node --test apps/desktop/scripts/chatExtras.test.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import {
  REACTIONS,
  TYPING_SHOWN_MS,
  autoAwayDue,
  pingText,
  shouldSendTyping,
  typingShown,
} from "../src/chatExtras.ts";

test("typing_shows_within_60_s_of_the_frame", () => {
  assert.equal(TYPING_SHOWN_MS, 60_000);
  assert.equal(typingShown(1000, null, 1000 + 59_999), true);
  assert.equal(typingShown(1000, 500, 2000), true, "typing after the last message");
  assert.equal(typingShown(1000, null, 1000 + 60_000), false, "60 s on");
  assert.equal(typingShown(1000, 1500, 2000), false, "a newer message ends it");
  assert.equal(typingShown(null, 500, 2000), false);
});

test("typing_goes_out_only_on_the_first_character_once_and_when_enabled", () => {
  assert.equal(shouldSendTyping("", "h", false, true), true);
  assert.equal(shouldSendTyping("h", "he", false, true), false, "only empty to text");
  assert.equal(shouldSendTyping("", "h", true, true), false, "only once per message");
  assert.equal(shouldSendTyping("", "h", false, false), false, "never when switched off");
  assert.equal(shouldSendTyping("", "   ", false, true), false, "spaces are not typing");
  assert.equal(shouldSendTyping("abc", "", false, true), false);
});

const t = (key, params = {}) => `${key}${Object.keys(params).length ? " " + JSON.stringify(params) : ""}`;
const ping = (over) => ({ type: "pingResult", peer: "SIM1", theyHearDb: null, weHearDb: null, away: null, outcome: "report", ...over });

test("ping_text_for_each_outcome_with_a_true_minus", () => {
  assert.equal(
    pingText(ping({ theyHearDb: -3.2, weHearDb: 2 }), t),
    'extras.ping.report {"they":"−3 dB","we":"+2 dB"}',
  );
  assert.equal(pingText(ping({ theyHearDb: 6 }), t), 'extras.ping.reportThey {"they":"+6 dB"}');
  assert.equal(pingText(ping({ outcome: "noReport" }), t), "extras.ping.noReport");
  assert.equal(pingText(ping({ outcome: "noAnswer" }), t), "extras.ping.noAnswer");
  assert.equal(pingText(ping({ outcome: "failed" }), t), "extras.ping.noAnswer");
  assert.equal(pingText(ping({ outcome: "cancelled" }), t), "extras.ping.cancelled");
  // A report without a figure reads as no report.
  assert.equal(pingText(ping({ outcome: "report" }), t), "extras.ping.noReport");
});

test("auto_away_after_the_minutes_and_never_at_0", () => {
  const min = 60_000;
  assert.equal(autoAwayDue(0, 0, 10 * 24 * 60 * min), false, "0 means never");
  assert.equal(autoAwayDue(0, 15, 15 * min - 1), false);
  assert.equal(autoAwayDue(0, 15, 15 * min), true, "the boundary is due");
});

test("reactions_match_the_protocol_set", () => {
  const rust = readFileSync(new URL("../../../crates/mch-protocol/src/payload.rs", import.meta.url), "utf8");
  const line = rust.match(/pub const REACTIONS: \[&str; \d+\] = \[(.*)\];/);
  assert.ok(line, "REACTIONS in payload.rs");
  const set = [...line[1].matchAll(/"([^"]+)"/g)].map((m) => m[1]);
  assert.deepEqual([...REACTIONS], set);
});
