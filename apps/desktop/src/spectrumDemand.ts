// Spectrum forwarding is one switch in the core (`set_waterfall_visible`),
// while the window can show more than one spectrum (the station strip's and
// the idle station home's, M5 Task 11b). Each shown spectrum holds a claim;
// the core forwards frames while at least one claim is held. The order in
// which spectra mount and unmount then never matters.
import { invoke } from "@tauri-apps/api/core";

const claims = new Set<symbol>();
/** What the core was last told and took. */
let applied = false;
/** One change at a time, each made against the claims as they are then, so
 *  answers arriving out of order can never leave it wrong (audit L29). */
let chain: Promise<string> = Promise.resolve("");

/** Hold or release one spectrum's claim; resolves to an error in words, or "". */
export function claimSpectrum(who: symbol, on: boolean): Promise<string> {
  if (on) claims.add(who);
  else claims.delete(who);
  chain = chain.then(apply, apply);
  return chain;
}

async function apply(): Promise<string> {
  const want = claims.size > 0;
  if (want === applied) return "";
  try {
    await invoke("set_waterfall_visible", { visible: want });
    applied = want;
    return "";
  } catch (e) {
    // Left as it was: the next claim or release tries again.
    return String(e);
  }
}
