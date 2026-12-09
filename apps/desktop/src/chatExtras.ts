// The chat extras' rules in the window (9 Dec 2026): when "is typing" shows
// and when ours goes out, the ping result as text, auto-away, and the reaction
// set. No Vue here: the store and components feed it, and the rules are
// tested on their own (scripts/chatExtras.test.mjs).
import type { AppEvent } from "./bindings/AppEvent";
import { snrText } from "./onAirLog.ts";

/** The five reactions, in the protocol's order (mch-protocol REACTIONS). */
export const REACTIONS = ["👍", "😄", "🙏", "👋", "😎"] as const;

/** "X is typing…" shows at most this long after the frame. */
export const TYPING_SHOWN_MS = 60_000;

/** The peer's "is typing" shows: it came after their last message, within 60 s. */
export function typingShown(lastTypingAt: number | null, lastMessageAt: number | null, now: number): boolean {
  if (lastTypingAt === null) return false;
  if (lastMessageAt !== null && lastMessageAt >= lastTypingAt) return false;
  return now - lastTypingAt < TYPING_SHOWN_MS;
}

/** Ours goes out on the first character of a message, once, when switched on. */
export function shouldSendTyping(prev: string, next: string, sentSinceLastMessage: boolean, enabled: boolean): boolean {
  return enabled && !sentSinceLastMessage && prev.trim() === "" && next.trim() !== "";
}

export type PingResult = Extract<AppEvent, { type: "pingResult" }>;
export type Translate = (key: string, params?: Record<string, string | number>) => string;

/** The ping's result as one line: "they hear you at −3 dB · you hear them at +2 dB". */
export function pingText(r: PingResult, t: Translate): string {
  if (r.outcome === "report" && r.theyHearDb !== null) {
    const they = snrText(r.theyHearDb);
    return r.weHearDb !== null
      ? t("extras.ping.report", { they, we: snrText(r.weHearDb) })
      : t("extras.ping.reportThey", { they });
  }
  if (r.outcome === "report" || r.outcome === "noReport") return t("extras.ping.noReport");
  if (r.outcome === "cancelled") return t("extras.ping.cancelled");
  return t("extras.ping.noAnswer");
}

/** Auto-away is due: no input for `minutes` (0: never). */
export function autoAwayDue(lastInputAt: number, minutes: number, now: number): boolean {
  return minutes > 0 && now - lastInputAt >= minutes * 60_000;
}
