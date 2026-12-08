// The On air log in Operate (owner, 1 Dec): what this station sent and heard,
// newest first, as rows the operator can read at a glance. Built only from what
// the core reports: broadcast outcomes, PTT lines, chat messages, transfers,
// heard stations and heard broadcasts. Mercury's own ARQ frames, acks and
// retries never reach the app, so they are never listed or guessed. No Vue
// here: the store feeds it and the rules are tested on their own.
import type { BroadcastKind } from "./bindings/BroadcastKind";
import type { BroadcastOutcome } from "./bindings/BroadcastOutcome";
import type { ChatMessage } from "./bindings/ChatMessage";
import type { HeardBroadcast } from "./bindings/HeardBroadcast";
import type { HeardStation } from "./bindings/HeardStation";
import type { TransferView } from "./bindings/TransferView";

export const AIR_DIRS = ["tx", "rx"] as const;
export const AIR_KINDS = ["cq", "beacon", "broadcast", "qsy", "chat", "file", "id"] as const;
/** What can be sent with no peer, and heard as a station (check-i18n reads these). */
export const SENT_KINDS = ["cq", "beacon", "broadcast", "qsy", "id"] as const;
export const HEARD_KINDS = ["cq", "beacon"] as const;
/** A broadcast row's states. */
export const TX_STATUSES = ["sending", "sent", "notConfirmed"] as const;
export const AIR_FILTERS = ["all", "tx", "rx"] as const;
export type AirDir = (typeof AIR_DIRS)[number];
export type AirKind = (typeof AIR_KINDS)[number];
/** Where a row stands. Broadcasts: sending, sent, notConfirmed. Chat and files
 *  use the core's own state names (queued, delivered, receiving, complete…);
 *  heard rows are `heard`. */
export type AirStatus = string;

export interface AirRow {
  key: string;
  atUtc: string;
  dir: AirDir;
  kind: AirKind;
  /** The other station: the peer, or the callsign heard. */
  peer: string | null;
  /** The message, the file name, or null when there is no text. */
  text: string | null;
  mode: string | null;
  snrDb: number | null;
  status: AirStatus;
  /** 0–100 while a file moves. */
  progress: number | null;
  /** PTT time while this broadcast was on air (a broadcast has no ARQ, so the
   *  key-up is its own); null for everything else. */
  pttMs: number | null;
}

/** Rows kept; older ones drop off the end. */
export const AIR_MAX = 200;
const MESSAGE_SENT = "Message sent: ";

export class OnAirLog {
  rows: AirRow[] = [];
  /** PTT keyed since this time (ms), or null. */
  pttSince: number | null = null;
  /** The broadcast row on air now (submitted, outcome not yet in). */
  private inFlight: string | null = null;
  private seq = 0;

  clear() {
    this.rows = [];
    this.pttSince = null;
    this.inFlight = null;
  }

  /** A PTT activity line. */
  ptt(on: boolean, nowMs: number) {
    if (on) {
      if (this.pttSince === null) this.pttSince = nowMs;
      return;
    }
    if (this.pttSince === null) return;
    const span = Math.max(0, nowMs - this.pttSince);
    this.pttSince = null;
    const row = this.inFlight ? this.find(this.inFlight) : null;
    if (row) row.pttMs = (row.pttMs ?? 0) + span;
  }

  /** A broadcast outcome: a send the modem took opens a row, its outcome
   *  closes it. A refusal never went out, so it is not listed. */
  broadcast(kind: BroadcastKind, outcome: BroadcastOutcome, nowUtc: string) {
    const air: AirKind = kind === "message" ? "broadcast" : kind;
    if (outcome.type === "refused") return;
    if (outcome.type === "submitted") {
      const key = `bc:${++this.seq}`;
      this.add({ key, atUtc: nowUtc, dir: "tx", kind: air, peer: null, text: null, mode: null, snrDb: null, status: "sending", progress: null, pttMs: null });
      this.inFlight = key;
      return;
    }
    const row = this.inFlight ? this.find(this.inFlight) : null;
    if (!row || row.kind !== air) return;
    row.status = outcome.type === "transmitted" ? "sent" : "notConfirmed";
    this.inFlight = null;
  }

  /** An activity line: PTT, or the text of the broadcast message just sent. */
  activity(kind: string, text: string, nowMs: number) {
    if (kind === "ptt") this.ptt(text === "PTT on", nowMs);
    else if (kind === "message" && text.startsWith(MESSAGE_SENT)) {
      const row = this.rows.find((r) => r.dir === "tx" && r.kind === "broadcast" && r.text === null);
      if (row) row.text = text.slice(MESSAGE_SENT.length);
    }
  }

  /** A chat message queued, changed or received. `mode`: the session's. */
  message(m: ChatMessage, mode: string | null) {
    const dir: AirDir = m.direction === "in" ? "rx" : "tx";
    const key = `chat:${m.direction}:${m.peer}/${m.id}`;
    const row = this.find(key);
    if (row) {
      row.status = m.state;
      return;
    }
    this.add({ key, atUtc: m.receivedUtc ?? m.createdUtc, dir, kind: "chat", peer: m.peer, text: m.body, mode, snrDb: null, status: m.state, progress: null, pttMs: null });
  }

  /** A file transfer changed state or moved on. */
  transfer(v: TransferView, mode: string | null) {
    const key = `file:${v.direction}:${v.id}`;
    const moving = v.state === "sending" || v.state === "receiving";
    const progress = moving && v.wireSize > 0 ? Math.min(100, Math.round((v.bytesDone / v.wireSize) * 100)) : null;
    const row = this.find(key);
    if (row) {
      row.status = v.state;
      row.progress = progress;
      if (v.savedName) row.text = v.savedName;
      return;
    }
    const dir: AirDir = v.direction === "in" ? "rx" : "tx";
    this.add({ key, atUtc: v.createdUtc, dir, kind: "file", peer: v.peer, text: v.savedName ?? v.originalName, mode, snrDb: null, status: v.state, progress, pttMs: null });
  }

  /** A heard-list row: a CQ or beacon heard is a row; its S/N may follow. */
  heard(st: HeardStation) {
    if (!st.lastHeardUtc || (st.source !== "cq" && st.source !== "beacon")) return;
    const key = `heard:${st.callsign}:${st.lastHeardUtc}`;
    const row = this.find(key);
    const snr = st.snr?.value ?? null;
    if (row) {
      if (snr !== null) row.snrDb = snr;
      if (st.bandwidth) row.mode = st.bandwidth;
      return;
    }
    this.add({ key, atUtc: st.lastHeardUtc, dir: "rx", kind: st.source, peer: st.callsign, text: null, mode: st.bandwidth, snrDb: snr, status: "heard", progress: null, pttMs: null });
  }

  /** A general broadcast heard, or its S/N a moment later. */
  broadcastHeard(b: HeardBroadcast) {
    const key = `bh:${b.id}`;
    const row = this.find(key);
    const snr = b.snr?.value ?? null;
    if (row) {
      if (snr !== null) row.snrDb = snr;
      if (b.mode) row.mode = b.mode;
      return;
    }
    this.add({ key, atUtc: b.atUtc, dir: "rx", kind: "broadcast", peer: b.callsign, text: b.message, mode: b.mode, snrDb: snr, status: "heard", progress: null, pttMs: null });
  }

  private find(key: string): AirRow | undefined {
    return this.rows.find((r) => r.key === key);
  }

  private add(row: AirRow) {
    this.rows.unshift(row);
    if (this.rows.length > AIR_MAX) {
      const gone = this.rows.pop();
      if (gone && gone.key === this.inFlight) this.inFlight = null;
    }
  }
}

/** Rows for a filter: everything, what was sent, or what was heard. */
export type AirFilter = (typeof AIR_FILTERS)[number];
export function filterRows(rows: AirRow[], f: AirFilter): AirRow[] {
  return f === "all" ? rows : rows.filter((r) => r.dir === f);
}

/** "+7 dB", "−4 dB" (a true minus sign), or "" with no reading. */
export function snrText(db: number | null): string {
  if (db === null || !Number.isFinite(db)) return "";
  const n = Math.round(db);
  return n < 0 ? `−${-n} dB` : `+${n} dB`;
}

/** PTT time as "6.1 s". */
export function pttText(ms: number | null): string {
  return ms === null ? "" : `${(ms / 1000).toFixed(1)} s`;
}
