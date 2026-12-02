// Settings → Encryption and the chat's key box: what the form allows, decided
// the same way for both. Pure, so node can test it (scripts/encryptionForm.test.mjs).
// The core has the last word (it refuses a short passphrase and a missing
// acknowledgement); this only keeps the buttons honest while the operator types.
import type { Strength } from "./bindings/Strength";

/** The shortest passphrase the core accepts, in characters. */
export const MIN_CHARS = 8;

/** The passphrase as the core reads it: Unicode NFKC, outer whitespace dropped, counted in characters. */
export function passphraseLength(passphrase: string): number {
  return [...passphrase.normalize("NFKC").trim()].length;
}

export interface FormInput {
  passphrase: string;
  /** The legal notice has been acknowledged for this station. */
  acknowledged: boolean;
  /** A key is being set (hashing takes about a second). */
  saving: boolean;
}

export interface FormState {
  /** The passphrase box can be typed in. */
  inputEnabled: boolean;
  /** Something is typed, but not enough. */
  tooShort: boolean;
  /** "Set the key" can be pressed. */
  canSave: boolean;
}

export function formState({ passphrase, acknowledged, saving }: FormInput): FormState {
  const length = passphraseLength(passphrase);
  const tooShort = length > 0 && length < MIN_CHARS;
  return {
    inputEnabled: acknowledged && !saving,
    tooShort,
    canSave: acknowledged && !saving && length >= MIN_CHARS,
  };
}

/** The message key for a strength, or null while the passphrase is too short to rate. */
export function strengthKey(strength: Strength | null): string | null {
  return strength ? `encryption.strength.${strength}` : null;
}
