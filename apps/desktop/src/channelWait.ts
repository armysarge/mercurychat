// Waiting for a clear channel (wait-for-clear design, 7 Dec 2026): the clocks
// the waiting line and Ignore busy show, and what the On air panel's Now cell
// says. Pure, so node tests it (scripts/channelWait.test.mjs).
import type { TxWaitView } from "./bindings/TxWaitView";

/** A duration as "m:ss", or "h:mm:ss" from an hour; never negative. */
export function clock(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  const two = (n: number) => String(n).padStart(2, "0");
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  return h > 0 ? `${h}:${two(m)}:${two(s % 60)}` : `${m}:${two(s % 60)}`;
}

/** How long `w` has waited at `nowMs`. */
export function waited(w: TxWaitView, nowMs: number): string {
  return clock(nowMs - Date.parse(w.sinceUtc));
}

/** Ignore busy's time left at `nowMs`, or null when it is off or over. A
 *  part second still left counts as one. */
export function ignoreLeft(untilUtc: string | null, nowMs: number): string | null {
  if (!untilUtc) return null;
  const left = Date.parse(untilUtc) - nowMs;
  return left > 0 ? clock(Math.ceil(left / 1000) * 1000) : null;
}

/** What is left at `nowMs` of a broadcast's gap ending at `untilUtc` (send
 *  gaps, 7 Dec 2026), as m:ss (minutes, never hours: a beacon interval reads
 *  60:00), or "" once it may go. A part second still left counts as one. */
export function gapLeft(untilUtc: string | null | undefined, nowMs: number): string {
  if (!untilUtc) return "";
  const left = Date.parse(untilUtc) - nowMs;
  if (!(left > 0)) return "";
  const s = Math.ceil(left / 1000);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

export type NowCell = "tx" | "waiting" | "busy" | "connected" | "listening";

/** What the Now cell says, first match wins: on the air, a send waiting for
 *  the channel, the channel busy, a link up, else listening. */
export function nowCell(o: { transmitting: boolean; waiting: boolean; channel: string; connected: boolean }): NowCell {
  if (o.transmitting) return "tx";
  if (o.waiting) return "waiting";
  if (o.channel === "busy") return "busy";
  if (o.connected) return "connected";
  return "listening";
}
