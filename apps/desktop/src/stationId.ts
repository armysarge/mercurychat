// The station ID notice (station-id design, 8 Dec 2026): Mercury sends no
// callsign during a link, and MercuryChat identifies only once the link
// ends, so a link that runs on is flagged before 10 minutes pass. Pure, so
// node tests it (scripts/stationId.test.mjs).
import { clock } from "./channelWait.ts";

/** How long into a link the notice shows: a minute before the 10 minutes. */
export const NOTICE_AFTER_MS = 9 * 60_000;

/** At `nowMs`, for the link that came up at `linkSinceUtc`: whether the
 *  notice shows, and the time since the start ("m:ss", or "h:mm:ss" from an
 *  hour). No start, or one that does not parse, hides it. */
export function idNotice(linkSinceUtc: string | null, nowMs: number): { show: boolean; elapsed: string } {
  const since = linkSinceUtc ? Date.parse(linkSinceUtc) : NaN;
  if (!Number.isFinite(since)) return { show: false, elapsed: "" };
  const ms = nowMs - since;
  return { show: ms >= NOTICE_AFTER_MS, elapsed: clock(ms) };
}
