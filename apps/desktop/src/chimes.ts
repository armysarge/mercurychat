// Which core events chime (owner, 1 Dec): a message received, one of ours delivered, a station heard
// (a CQ or beacon, not the same hearing again), a broadcast heard, a file
// received, a session connected, a call failed. Each once: a later update of
// the same thing (its S/N, its state) is not news. The shell decides whether
// and where it plays (sounds.rs: never on the radio, never while
// transmitting). No Vue here: the rules are tested on their own.
import type { AppEvent } from "./bindings/AppEvent";

export const CHIME_KINDS = ["message", "delivered", "heard", "broadcast", "file", "connected", "failed"] as const;
export type ChimeKind = (typeof CHIME_KINDS)[number];

/** Things already chimed for, remembered this long. */
const SEEN_MAX = 2000;

export class Chimes {
  private seen = new Set<string>();
  private heardAt = new Map<string, string>();
  private session: string | null = null;

  /** The chime for `e`, or null. */
  fromEvent(e: AppEvent): ChimeKind | null {
    switch (e.type) {
      case "messageChanged": {
        const m = e.message;
        if (m.direction === "out") return m.state === "delivered" && this.first(`d:${m.peer}/${m.id}`) ? "delivered" : null;
        return m.direction === "in" && m.state === "received" && this.first(`m:${m.peer}/${m.id}`) ? "message" : null;
      }
      case "heard":
      case "heardUpdated": {
        const st = e.station;
        if (!st.lastHeardUtc || (st.source !== "cq" && st.source !== "beacon")) return null;
        const before = this.heardAt.get(st.callsign);
        this.heardAt.set(st.callsign, st.lastHeardUtc);
        return before !== st.lastHeardUtc ? "heard" : null;
      }
      case "broadcastHeard":
        return this.first(`b:${e.broadcast.id}`) ? "broadcast" : null;
      case "transfer": {
        const v = e.transfer;
        return v.direction === "in" && v.state === "complete" && this.first(`f:${v.id}`) ? "file" : null;
      }
      case "session": {
        const id = e.session?.sessionId ?? null;
        const isNew = id !== null && id !== this.session;
        this.session = id;
        return isNew ? "connected" : null;
      }
      case "callFailed":
        return "failed";
      default:
        return null;
    }
  }

  private first(key: string): boolean {
    if (this.seen.has(key)) return false;
    if (this.seen.size >= SEEN_MAX) this.seen.delete(this.seen.values().next().value as string);
    this.seen.add(key);
    return true;
  }
}
