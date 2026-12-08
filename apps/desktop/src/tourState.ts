// Whether the app tour is open, and whether it was offered (app-tour design,
// 8 Dec 2026). Settings → About starts it, the offer card starts it or turns it
// down, and App.vue opens it. The flag is a per-window convenience, kept like
// the station panel's (stripState.ts): if storage fails, it lasts for this run.
import { reactive } from "vue";
import { OFFER_KEY } from "./tour.ts";

export const tour = reactive({ open: false });

let offeredThisRun = false;

/** The tour was offered (either answer) or taken: it is not offered again. */
export function markOffered(): void {
  offeredThisRun = true;
  try {
    localStorage.setItem(OFFER_KEY, "1");
  } catch {
    // Storage unavailable: not offered again this run.
  }
}

export function offered(): boolean {
  if (offeredThisRun) return true;
  try {
    return localStorage.getItem(OFFER_KEY) === "1";
  } catch {
    return false;
  }
}

/** Open the tour from its first step; nothing when it is already open. */
export function startTour(): void {
  if (tour.open) return;
  markOffered();
  tour.open = true;
}
