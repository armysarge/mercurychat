// Whether the app tour is open, and whether it was offered (app-tour design,
// 8 Dec 2026). Settings → About starts it, the offer card starts it or turns it
// down, and App.vue opens it. The flag is a per-window convenience, kept like
// the station panel's (stripState.ts): if storage fails, it lasts for this run.
// It is reactive, so a tour taken from About also answers an offer on screen.
import { reactive } from "vue";
import { OFFER_KEY } from "./tour.ts";

function stored(): boolean {
  try {
    return localStorage.getItem(OFFER_KEY) === "1";
  } catch {
    return false;
  }
}

export const tour = reactive({ open: false, offered: stored() });

/** The tour was offered (either answer) or taken: it is not offered again. */
export function markOffered(): void {
  tour.offered = true;
  try {
    localStorage.setItem(OFFER_KEY, "1");
  } catch {
    // Storage unavailable: not offered again this run.
  }
}

/** Open the tour from its first step; nothing when it is already open. */
export function startTour(): void {
  if (tour.open) return;
  markOffered();
  tour.open = true;
}
