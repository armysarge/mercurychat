// Unit tests for src/voiceMode.ts: which rig modes are voice modes, where
// the radio would send its microphone instead of Mercury's audio (owner,
// 30 Nov: keyed on LSB). Run from the repo root:
// node --test apps/desktop/scripts/voiceMode.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { isVoiceMode } from "../src/voiceMode.ts";

test("Hamlib's voice and CW modes are flagged", () => {
  for (const m of ["USB", "LSB", "AM", "FM", "WFM", "CW", "CWR", "AMS", "DSB", "SAM", "usb"]) assert.ok(isVoiceMode(m), m);
});

test("data modes, flrig's data names and unknown names are not", () => {
  for (const m of ["PKTUSB", "PKTLSB", "PKTFM", "RTTY", "RTTYR", "USB-D", "DATA-U", "D-USB", "PKT-U", "", null, undefined]) {
    assert.ok(!isVoiceMode(m), String(m));
  }
});
