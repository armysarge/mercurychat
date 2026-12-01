// Unit tests for src/spectrumView.ts: the spectrum's window centred on
// 1.5 kHz, its smooth resampling, and the bandwidth's edges (owner, 1 Dec).
// Run from the repo root: node --test apps/desktop/scripts/spectrumView.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { bandEdges, bandwidthHz, CENTRE_HZ, resample, SPAN_HZ, ticks, windowBins, xOf } from "../src/spectrumView.ts";

test("the window is 0 to 3 kHz, centred on 1.5 kHz", () => {
  assert.equal(CENTRE_HZ, 1500);
  assert.deepEqual(SPAN_HZ, [0, 3000]);
  assert.equal(xOf(1500, 600), 300);
  assert.equal(xOf(0, 600), 0);
  assert.equal(xOf(3000, 600), 600);
});

test("only the bins inside the window are kept", () => {
  // 9 bins over 0..4000 Hz: 0, 500, ... 4000 Hz.
  const bins = [0, 1, 2, 3, 4, 5, 6, 7, 8];
  assert.deepEqual(windowBins(bins, 8000), [0, 1, 2, 3, 4, 5, 6]);
});

test("resampling interpolates between bins, to any width", () => {
  assert.deepEqual(Array.from(resample([0, 10], 3)), [0, 5, 10]);
  assert.deepEqual(Array.from(resample([0, 10, 20], 5)), [0, 5, 10, 15, 20]);
  assert.equal(resample([1, 2, 3, 4], 640).length, 640);
  assert.deepEqual(Array.from(resample([7], 3)), [7, 7, 7]);
});

test("the bandwidth sits centred on 1.5 kHz", () => {
  assert.deepEqual(bandEdges(2300), [350, 2650]);
  assert.deepEqual(bandEdges(500), [1250, 1750]);
  assert.deepEqual(bandEdges(2750), [125, 2875]);
});

test("axis ticks every 500 Hz across the window", () => {
  assert.deepEqual(ticks().map((t) => t.label), ["0", "0.5k", "1k", "1.5k", "2k", "2.5k", "3k"]);
});

test("the session's bandwidth token is read, else BW2300", () => {
  assert.equal(bandwidthHz("500"), 500);
  assert.equal(bandwidthHz("BW2750"), 2750);
  assert.equal(bandwidthHz(""), 2300);
  assert.equal(bandwidthHz(null), 2300);
  assert.equal(bandwidthHz("junk"), 2300);
});
