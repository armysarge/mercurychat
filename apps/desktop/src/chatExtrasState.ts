// The chat extras in the window (9 Dec 2026): ping (get report), "is typing",
// reactions and "I'm away". The rules are in chatExtras.ts; this keeps what the
// core reported and sends the commands. The core decides what goes on the air.
import { computed, reactive } from "vue";
import { call, describeError } from "./api";
import type { ChatMessage } from "./bindings/ChatMessage";
import { askToCall } from "./callConfirmState";
import { autoAwayDue, pingText, type PingResult, shouldSendTyping, typingShown } from "./chatExtras.ts";
import { sendTyping } from "./chatPrefs";
import { t } from "./i18n";
import { menuNote } from "./stationMenu";
import { act, chat, onAppEvent, session, snapshot } from "./store";

/** The MCH/1 capability the extras need on both sides. */
export const CAP_EXTRAS = "extras/1";

export const extrasUi = reactive({
  /** When each peer last said "is typing", and when its last message came. */
  typingAt: {} as Record<string, number>,
  lastInAt: {} as Record<string, number>,
  /** The away text a linked peer sent, until the link ends. */
  peerAway: {} as Record<string, string>,
  /** The last ping result per station (the Heard row shows it). */
  pings: {} as Record<string, PingResult>,
  /** The station being pinged now, or "". */
  pinging: "",
  /** The clock the typing line and auto-away follow (ticks every 5 s). */
  now: Date.now(),
  /** The away settings, as the core holds them. */
  awayText: "",
  autoMinutes: 0,
});

/** The linked peer of the open conversation speaks the extras. */
export const linkHasExtras = computed(() => {
  const s = session.value;
  return !!s && s.peer === chat.open && s.caps.includes(CAP_EXTRAS);
});

/** Why the React button is off, or "" when reactions can go out. */
export const reactRefusal = computed(() => {
  const s = session.value;
  if (!s || s.peer !== chat.open) return "extras.react.noLink";
  if (!s.caps.includes(CAP_EXTRAS)) return "extras.react.unsupported";
  return "";
});

/** "SIM1 is typing…" shows under the open conversation. */
export const peerTyping = computed(() => {
  const p = chat.open;
  if (!p || session.value?.peer !== p) return false;
  return typingShown(extrasUi.typingAt[p] ?? null, extrasUi.lastInAt[p] ?? null, extrasUi.now);
});

export const away = computed(() => snapshot.value?.away ?? { on: false, auto: false });

function setReaction(e: Extract<import("./bindings/AppEvent").AppEvent, { type: "reaction" }>) {
  if (e.peer !== chat.open) return;
  for (const m of chat.messages) {
    if (m.id !== e.messageId) continue;
    if (e.byMe) m.reactions.mine = e.emoji;
    else m.reactions.theirs = e.emoji;
  }
}

onAppEvent((e) => {
  switch (e.type) {
    case "peerTyping":
      extrasUi.typingAt[e.peer] = Date.now();
      extrasUi.now = Date.now();
      break;
    case "messageChanged":
      if (e.message.direction === "in" && e.message.state === "received") extrasUi.lastInAt[e.message.peer] = Date.now();
      break;
    case "session":
      // The link ended: typing and the peer's away note go with it.
      if (!e.session) {
        extrasUi.typingAt = {};
        extrasUi.peerAway = {};
        typingSent = false;
      }
      break;
    case "reaction":
      setReaction(e);
      break;
    case "peerAway":
      extrasUi.peerAway[e.peer] = e.text;
      break;
    case "pingResult":
      extrasUi.pings[e.peer] = e;
      if (extrasUi.pinging === e.peer) extrasUi.pinging = "";
      // Said at once wherever the ping was asked from (a note in the corner).
      menuNote.failed = false;
      menuNote.text = pingLine(e);
      break;
  }
});

// ---- ping

/** "SIM1: they hear you at −3 dB · you hear them at +2 dB", with any away text. */
export function pingLine(r: PingResult, withPeer = true): string {
  const line = withPeer ? `${r.peer}: ${pingText(r, t)}` : pingText(r, t);
  return r.away ? `${line} · ${t("extras.ping.away", { text: r.away })}` : line;
}

export async function pingStation(peer: string) {
  if (!(await askToCall("ping", peer))) return;
  extrasUi.pinging = peer;
  await act(async () => {
    try {
      await call({ type: "ping", peer });
    } catch (e) {
      extrasUi.pinging = "";
      throw e;
    }
  });
}

// ---- is typing

/** "Is typing" went out for the message being written. */
let typingSent = false;

/** The open conversation's draft changed from `prev` to `next`. */
export function draftChanged(prev: string, next: string) {
  if (!linkHasExtras.value || !shouldSendTyping(prev, next, typingSent, sendTyping.value)) return;
  typingSent = true;
  call({ type: "typing", peer: chat.open }).catch(() => {});
}

/** Our message went: the next one may say "is typing" again. */
export function messageSent() {
  typingSent = false;
}

// ---- reactions

/** Choose `emoji` for `m`; the same one again takes it back. */
export function react(m: ChatMessage, emoji: string) {
  const next = m.reactions.mine === emoji ? null : emoji;
  return act(() => call({ type: "react", messageId: m.id, emoji: next }));
}

// ---- I'm away

export const setAway = (on: boolean, auto = false) => act(() => call({ type: "setAway", on, auto }));

export async function loadAwaySettings() {
  try {
    const r = await call({ type: "awaySettings" });
    if (r.type === "away") Object.assign(extrasUi, { awayText: r.text, autoMinutes: r.autoMinutes });
  } catch {
    // No settings yet: the defaults stand.
  }
}

/** Save the away settings; the error's text, or "" when saved. */
export async function saveAwaySettings(text: string, autoMinutes: number): Promise<string> {
  try {
    const r = await call({ type: "setAwaySettings", text, autoMinutes });
    if (r.type === "away") Object.assign(extrasUi, { awayText: r.text, autoMinutes: r.autoMinutes });
    return "";
  } catch (e) {
    return describeError(e);
  }
}

let lastInputAt = Date.now();
let timer: ReturnType<typeof setInterval> | undefined;

/** Keyboard or mouse input: auto-away ends here. */
export function noteInput() {
  lastInputAt = Date.now();
  if (away.value.on && away.value.auto) void setAway(false);
}

/** Start the 5 s clock (typing line, auto-away). */
export function startExtras() {
  if (timer) return;
  void loadAwaySettings();
  timer = setInterval(() => {
    extrasUi.now = Date.now();
    if (!away.value.on && snapshot.value?.activeProfileId && autoAwayDue(lastInputAt, extrasUi.autoMinutes, extrasUi.now)) {
      void setAway(true, true);
    }
  }, 5000);
}

export function stopExtras() {
  clearInterval(timer);
  timer = undefined;
}
