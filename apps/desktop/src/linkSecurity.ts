// When the encryption switch is offered, when it must wait, and whose
// fingerprint an encrypted link is shown with. No Vue here: node tests import it.
import type { EncryptionState } from "./bindings/EncryptionState";
import type { ModemState } from "./bindings/ModemState";
import type { ModemTarget } from "./bindings/ModemTarget";
import type { TrustedStation } from "./bindings/TrustedStation";

/** The switch is offered once the core would accept turning it on (the notice,
 *  and a key where the app sets keys up), and whenever it is on. */
export function switchShown(s: EncryptionState, modem: ModemTarget["kind"] | undefined): boolean {
  if (!modem) return false;
  return s.on || (s.acknowledged && (s.hasKey || modem === "existing"));
}

/** A link under way keeps the setting it started with. */
export function switchBusy(modem: ModemState["type"]): boolean {
  return ["calling", "negotiating", "connected", "draining"].includes(modem);
}

export function peerFingerprint(trusted: TrustedStation[], peer: string): string | null {
  return trusted.find((s) => s.callsign === peer.toUpperCase())?.fingerprint ?? null;
}
