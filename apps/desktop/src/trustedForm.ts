// The words and file names of the encryption screen (components/StationKey.vue,
// TrustedStations.vue). No Vue here: node tests import it.

/** The callsign a public key file is named after. The core decides what is
 *  accepted; this only fills the form. */
export function callsignFromFile(path: string): string {
  const name = path.split(/[\\/]/).pop() ?? "";
  return name.replace(/\.pub$/i, "").toUpperCase();
}

/** A fingerprint as two operators read it to each other. */
export function groupFingerprint(hex: string): string {
  return hex.match(/.{1,4}/g)?.join(" ") ?? "";
}

/** The name a station's public key is shared under: Mercury at the other end
 *  looks it up by callsign. */
export function publicKeyFileName(callsign: string): string {
  return `${callsign.toUpperCase().replace(/[^A-Z0-9-]+/g, "-")}.pub`;
}

/** Contacts hold the key under the old callsign. */
export function sharedUnderAnother(sharedAs: string | null, callsign: string): boolean {
  return sharedAs !== null && sharedAs.toUpperCase() !== callsign.toUpperCase();
}
