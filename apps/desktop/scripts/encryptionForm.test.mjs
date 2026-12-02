// Unit tests for src/encryptionForm.ts: what the encryption key form allows.
// Run from the repo root: node --test apps/desktop/scripts/encryptionForm.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { MIN_CHARS, formState, passphraseLength, strengthKey } from "../src/encryptionForm.ts";

const state = (passphrase, over = {}) => formState({ passphrase, acknowledged: true, saving: false, ...over });

test("the minimum is eight characters, as in the core", () => {
  assert.equal(MIN_CHARS, 8);
});

test("a passphrase is counted as the core counts it", () => {
  assert.equal(passphraseLength("abcdefgh"), 8);
  assert.equal(passphraseLength("  abcdefgh \n"), 8, "outer whitespace is dropped");
  assert.equal(passphraseLength("ab cdefg"), 8, "inner spaces count");
  assert.equal(passphraseLength("café"), 4);
  assert.equal(passphraseLength("café"), 4, "an accent typed as two characters is one");
  assert.equal(passphraseLength("\u{1f511}\u{1f511}"), 2, "a character outside the basic plane is one");
});

test("seven characters cannot be saved, eight can", () => {
  assert.equal(state("abcdefg").canSave, false);
  assert.equal(state("abcdefg").tooShort, true);
  assert.equal(state("abcdefgh").canSave, true);
  assert.equal(state("abcdefgh").tooShort, false);
});

test("an empty box is neither too short nor savable", () => {
  assert.deepEqual(state(""), { inputEnabled: true, tooShort: false, canSave: false });
});

test("nothing can be typed or saved before the notice is acknowledged", () => {
  const s = state("a long enough phrase", { acknowledged: false });
  assert.equal(s.inputEnabled, false);
  assert.equal(s.canSave, false);
});

test("while a key is being set the box and the button are locked", () => {
  const s = state("a long enough phrase", { saving: true });
  assert.equal(s.inputEnabled, false);
  assert.equal(s.canSave, false);
});

test("a strength maps to its message, none to nothing", () => {
  assert.equal(strengthKey("weak"), "encryption.strength.weak");
  assert.equal(strengthKey("fair"), "encryption.strength.fair");
  assert.equal(strengthKey("good"), "encryption.strength.good");
  assert.equal(strengthKey(null), null);
});
