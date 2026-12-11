// The app tour (app-tour design, 8 Dec 2026): a spotlight that walks through
// the real controls, offered once and reopened from Settings → About. This
// module is the part with no Vue in it: the steps, when the tour is offered,
// what ends it, and where its spotlight and card go. Tour.vue draws it and
// App.vue does the navigating. Nothing here, or in the tour, transmits.

/** Set once the tour was offered (either answer) or taken: it is not offered again. */
export const OFFER_KEY = "mc.tourOffered";

/** What a step opens before it points: App.vue does it, the way the rail does. */
export type TourView = "keep" | "home" | "heard" | "chats" | "latestChat" | "map";

export type TourStepId =
  | "welcome" | "station" | "frequency" | "profiles" | "answering" | "status" | "encryption" | "cq" | "broadcast" | "beacons"
  | "onAir" | "heard" | "call" | "compose" | "qso" | "chats" | "map" | "more" | "settings" | "done";

export interface TourStep {
  id: TourStepId;
  /** The control it points at; null for a card in the middle of the window. */
  target: string | null;
  view: TourView;
  /** The station panel is open for this step. */
  strip: boolean;
  /** Pointed at instead when `target` is not on screen (a closed panel, a switch not set up yet). */
  fallback?: string;
}

const step = (id: TourStepId, target: string | null, view: TourView, strip = false, fallback?: string): TourStep =>
  fallback ? { id, target, view, strip, fallback } : { id, target, view, strip };

// Owner, 9 Dec: Broadcast before Beacons; the header's status and encryption,
// the station switch, the right panel and Settings have steps of their own.
const START: TourStep[] = [
  step("welcome", null, "keep"),
  step("station", ".station-pill", "keep"),
  step("frequency", "#station-panel .freq", "keep", true),
  step("profiles", "#station-panel .profile-switch", "keep", true),
  step("answering", ".station-mode", "keep"),
  step("status", "header .state", "keep"),
  step("encryption", ".encryption-switch", "keep", false, '[data-rail="settings"]'),
  step("cq", ".send-cq", "home"),
  step("broadcast", ".open-broadcast", "home"),
  step("beacons", ".open-beacons", "home"),
  step("onAir", ".on-air", "home"),
  step("heard", "#side-pane-heard", "heard"),
];
const WITH_CHAT: TourStep[] = [
  step("call", ".peer-header .actions", "latestChat"),
  step("compose", ".composer-box", "latestChat"),
  step("qso", ".session-pane", "latestChat", false, ".toggle-session"),
];
const END: TourStep[] = [
  step("chats", "#side-pane-chats", "chats"),
  step("map", '[data-rail="map"]', "map"),
  step("more", ".rail", "home"),
  step("settings", '[data-rail="settings"]', "home"),
  step("done", null, "keep"),
];

/** The steps in order. With no conversation yet, Call, the composer and the
 *  right panel have nothing to show: the Heard step says how a chat starts. */
export function tourSteps(hasConversation: boolean): TourStep[] {
  return [...START, ...(hasConversation ? WITH_CHAT : []), ...END];
}

export const titleKey = (id: TourStepId) => `tour.step.${id}.title`;
/** The Heard and Call steps say "Call asks first" only while it does. */
export const bodyKey = (id: TourStepId, asksFirst = true) =>
  !asksFirst && (id === "heard" || id === "call") ? `tour.step.${id}.bodyNoAsk` : `tour.step.${id}.body`;

/** Offered once, after setup, only while the station is idle and the tour is not already open. */
export function shouldOffer(s: { offered: boolean; setup: boolean; hasStation: boolean; idle: boolean; tourOpen: boolean }): boolean {
  return !s.offered && !s.setup && s.hasStation && s.idle && !s.tourOpen;
}

/** A link under way ends the tour at once: the call is what the operator must see. */
export function linkCutsTour(modem: string, hasSession: boolean): boolean {
  return hasSession || ["calling", "negotiating", "connected", "draining"].includes(modem);
}

/** Where a key takes the tour from step `i` of `total`: another step, the end, or nothing (any other key). */
export function nextIndex(i: number, key: string, total: number): number | "end" | null {
  if (key === "Escape") return "end";
  if (key === "ArrowRight" || key === "Enter") return i + 1 >= total ? "end" : i + 1;
  if (key === "ArrowLeft") return Math.max(0, i - 1);
  return null;
}

export interface Rect { x: number; y: number; w: number; h: number }
type Size = { w: number; h: number };

const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(v, Math.max(lo, hi)));

/** The target grown by `margin` on each side, cut to the window. */
export function spotlight(target: Rect, margin: number, win: Size): Rect {
  const x = Math.max(0, target.x - margin);
  const y = Math.max(0, target.y - margin);
  const right = Math.min(win.w, target.x + target.w + margin);
  const bottom = Math.min(win.h, target.y + target.h + margin);
  return { x, y, w: Math.max(0, right - x), h: Math.max(0, bottom - y) };
}

/** Where the card goes: the first side of the spot (right, left, below, above)
 *  that holds it whole, lined up with the spot's start and kept in the window;
 *  else the middle of the window. */
export function placeCard(spot: Rect, card: Size, win: Size, gap: number): { side: "right" | "left" | "below" | "above" | "centre"; x: number; y: number } {
  const alongY = clamp(spot.y, 0, win.h - card.h);
  const alongX = clamp(spot.x, 0, win.w - card.w);
  if (card.h <= win.h) {
    const right = spot.x + spot.w + gap;
    if (right + card.w <= win.w) return { side: "right", x: right, y: alongY };
    const left = spot.x - gap - card.w;
    if (left >= 0) return { side: "left", x: left, y: alongY };
  }
  if (card.w <= win.w) {
    const below = spot.y + spot.h + gap;
    if (below + card.h <= win.h) return { side: "below", x: alongX, y: below };
    const above = spot.y - gap - card.h;
    if (above >= 0) return { side: "above", x: alongX, y: above };
  }
  return { side: "centre", x: Math.max(0, (win.w - card.w) / 2), y: Math.max(0, (win.h - card.h) / 2) };
}
