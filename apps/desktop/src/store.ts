// Shared window state: the core's mirrored snapshot, the open conversation
// and the layout. Views read it; every change to the core goes through a
// typed command (api.ts) and comes back as an event.
import { computed, reactive, ref, watch } from "vue";
import { call, describeError, Mirror, type View } from "./api";
import { askToCall } from "./callConfirmState";
import { gapLeft } from "./channelWait";
import type { ActivityEntry } from "./bindings/ActivityEntry";
import type { AppEvent } from "./bindings/AppEvent";
import { Badges } from "./badges";
import { dropBefore, upsertLatest } from "./broadcastList";
import { isBusyRefusal, nextOnAir } from "./onAir";
import { OnAirLog } from "./onAirLog";
import { Chimes } from "./chimes";
import { playSound } from "./sounds";
import type { BroadcastGaps } from "./bindings/BroadcastGaps";
import type { BroadcastKind } from "./bindings/BroadcastKind";
import type { HeardBroadcast } from "./bindings/HeardBroadcast";
import type { BroadcastOutcome } from "./bindings/BroadcastOutcome";
import type { ChatMessage } from "./bindings/ChatMessage";
import type { Conversation } from "./bindings/Conversation";
import type { HeardStation } from "./bindings/HeardStation";
import type { MacroDef } from "./bindings/MacroDef";
import type { NotifyPrefs } from "./bindings/NotifyPrefs";
import type { Qso } from "./bindings/Qso";
import type { QsoEdit } from "./bindings/QsoEdit";
import type { AppCommand } from "./bindings/AppCommand";
import type { FileSettings } from "./bindings/FileSettings";
import type { TransferView } from "./bindings/TransferView";
import { applyTransfer, emptyTransfers, loadTransfers } from "./transfers";
import { applyLanguage, rememberLanguage, t } from "./i18n";

export const MAX_BYTES = 4096; // CHT-01
export const PAGE = 50; // messages per history page

export type ViewName = "operate" | "conversations" | "files" | "logbook" | "map" | "broadcasts" | "settings" | "diagnostics";
export type Drawer = "peers" | "session" | null;

export const app = reactive({
  view: null as View | null,
  page: "operate" as ViewName,
  drawer: null as Drawer,
  /** The sidebar tab: the conversation list or the heard stations. */
  /** What the sidebar shows: the heard stations, or the chats once the rail's Chats is chosen. */
  sideTab: "heard" as "chats" | "heard",
});

export const chat = reactive({
  conversations: [] as Conversation[],
  /** The peer whose conversation is open ("" when none). */
  open: "",
  messages: [] as ChatMessage[],
  hasOlder: false,
  draft: "",
  unread: {} as Record<string, number>,
  error: "",
  /** Messages that arrived (or were sent) while their conversation was open,
   *  by direction and id: they rise into view, history does not (owner, 1 Dec). */
  arrived: {} as Record<string, true>,
});

export const snapshot = computed(() => app.view?.snapshot ?? null);
export const modemState = computed(() => snapshot.value?.modem.type ?? "unavailable");
export const detail = computed(() => snapshot.value?.modemDetail ?? null);
export const activeProfile = computed(() => {
  const s = snapshot.value;
  return s?.profiles.find((p) => p.id === s.activeProfileId) ?? null;
});
export const session = computed(() => snapshot.value?.session ?? null);

// The language chosen in Settings is kept by the core: show it as soon as the
// snapshot says which it is, and whenever it changes.
watch(
  () => snapshot.value?.uiLanguage,
  (language) => {
    if (language) {
      applyLanguage(language);
      rememberLanguage(language);
    }
  },
  { immediate: true },
);

/** The peer a call or session in progress is with, if any. */
export const linkPeer = computed(() => {
  switch (modemState.value) {
    case "calling":
    case "negotiating":
      return detail.value;
    case "connected":
    case "draining":
      return session.value?.peer ?? null;
    default:
      return null;
  }
});

/** The header's mode, in words (docs/04 §2: never confuse app-online with reachable). */
export const modeWord = computed(() => {
  if (!activeProfile.value) return t("mode.noStation");
  const peer = detail.value ?? "";
  switch (modemState.value) {
    case "unavailable":
      return t("mode.notAttached");
    case "attaching":
      return t("mode.attaching");
    case "ready":
      return snapshot.value?.receiveOnly ? t("mode.receiveOnly") : t("mode.notAnswering");
    case "listening":
      return t("mode.answering");
    case "calling":
      return t("mode.calling", { peer }).trim();
    case "negotiating":
      return t("mode.negotiating", { peer }).trim();
    case "connected":
      return t("mode.connected", { peer: session.value?.peer ?? peer }).trim();
    case "draining":
      return detail.value === "aborting" ? t("mode.aborting") : t("mode.finishing");
    case "recovering":
      return t("mode.recovering");
    case "faulted":
      return t("mode.fault");
  }
});

/** What waits for a clear channel (one at a time), if anything. */
export const txWait = computed(() => snapshot.value?.txWait ?? null);
/** Idle, with nothing else waiting for the channel (the core sends one at a time). */
export const canCall = computed(() => (modemState.value === "ready" || modemState.value === "listening") && !txWait.value);
export const inSession = computed(() => modemState.value === "negotiating" || modemState.value === "connected");
export const canAbort = computed(() => inSession.value || ["calling", "draining"].includes(modemState.value));

/** When each kind of broadcast may go again (send gaps, 7 Dec 2026): the UTC
 *  end of its gap, from the core, which refuses anything sooner. */
export const broadcastGaps = computed(() => snapshot.value?.broadcastGaps ?? null);
/** Now, ticking each second while any gap runs, so the countdowns move. */
const gapNow = ref(Date.now());
let gapTick: ReturnType<typeof setInterval> | undefined;
const gapRunning = () => Object.values(broadcastGaps.value ?? {}).some((end) => gapLeft(end, Date.now()) !== "");
watch(
  broadcastGaps,
  () => {
    gapNow.value = Date.now();
    if (gapRunning() && !gapTick) {
      gapTick = setInterval(() => {
        gapNow.value = Date.now();
        if (!gapRunning()) {
          clearInterval(gapTick);
          gapTick = undefined;
        }
      }, 1000);
    }
  },
  { immediate: true },
);
/** When the link that is up came up (UTC), for the station ID notice;
 *  null with no link (station-id design, 8 Dec 2026). */
export const linkSince = computed(() => snapshot.value?.stationId.linkSinceUtc ?? null);
/** A kind of broadcast with a gap: every kind but the station ID. */
export type GappedKind = keyof BroadcastGaps;
/** What is left of `kind`'s gap as m:ss, or "" once it may go. */
export function gapLeftFor(kind: GappedKind): string {
  return gapLeft(broadcastGaps.value?.[kind], gapNow.value);
}
/** Why `kind`'s buttons are off while its gap runs, or "". */
export function gapTitle(kind: GappedKind): string {
  const time = gapLeftFor(kind);
  return time ? t(`gap.${kind}`, { time, n: snapshot.value?.beacon.intervalMin ?? 30 }) : "";
}

const eventListeners: ((e: AppEvent) => void)[] = [];
/** Be told of every core event as it is applied (desktop notifications). */
export function onAppEvent(fn: (e: AppEvent) => void) {
  eventListeners.push(fn);
}

export const mirror = new Mirror((v) => (app.view = v), {
  message: onMessage,
  heard: onHeard,
  broadcastHeard: (b) => {
    badges.broadcastHeard(String(b.id));
    onAirLog.broadcastHeard(b);
    discovery.broadcasts = upsertLatest(discovery.broadcasts, b);
    // The open details gain the S/N too, even if the row has left the list.
    if (discovery.opened?.id === b.id) discovery.opened = b;
  },
  heardPurged: (beforeUtc) => {
    discovery.broadcasts = dropBefore(discovery.broadcasts, beforeUtc);
    void reloadHeard();
  },
  activity: (e) => {
    onAirLog.activity(e.kind, e.text, Date.now());
    discovery.activity.unshift(e);
    if (discovery.activity.length > ACTIVITY_MAX) discovery.activity.length = ACTIVITY_MAX;
  },
  broadcast: (kind, outcome) => {
    onAirLog.broadcast(kind, outcome, new Date().toISOString());
    discovery.onAir = nextOnAir(discovery.onAir, kind, outcome);
    // "Still being sent" is said once, by the on-air notice, not under each button.
    if (outcome.type === "refused" && isBusyRefusal(outcome.reason)) return;
    discovery.outcome[kind] = outcome;
  },
  qso: upsertQso,
  transfer: (v: TransferView) => {
    onAirLog.transfer(v, session.value?.bandwidth ?? null);
    applyTransfer(files.t, v);
  },
  event: (e) => eventListeners.forEach((fn) => fn(e)),
  resynced: () => {
    discovery.onAir = null;
    // A PTT OFF may have been among the missed events: unless the rig says
    // it is keyed, the window no longer counts as transmitting (audit L28).
    if (snapshot.value?.rig.ptt !== "on") onAirLog.ptt(false, Date.now());
    void reloadChat();
    void reloadDiscovery();
    void reloadLogbook();
    void reloadTransfers();
  },
});

// ---- files (M4): the transfers, the send dialog, the settings

export const files = reactive({
  t: emptyTransfers(),
  /** The send dialog is open on this picked file. */
  sending: null as string | null,
  error: "",
});

/** Why Send file is not available now, in words; null when it is. */
export const sendFileBlock = computed(() => {
  const s = session.value;
  if (!s || modemState.value !== "connected") return t("files.send.noSession");
  if (!s.files) return t("files.send.unsupported");
  return null;
});

/** Re-read the transfers (start-up, resync, a new station). */
export async function reloadTransfers() {
  if (!activeProfile.value) {
    files.t = emptyTransfers();
    return;
  }
  try {
    const r = await call({ type: "transfers" });
    if (r.type === "transfers") loadTransfers(files.t, r.transfers);
  } catch {
    // Shown as empty; the next event or resync fills it.
  }
}

/** A file command; its refusal is shown in `files.error`. */
export async function fileAct(cmd: AppCommand): Promise<boolean> {
  files.error = "";
  try {
    await call(cmd);
    return true;
  } catch (e) {
    files.error = describeError(e);
    return false;
  }
}

/** Open the send dialog on `path` (the picker, or a file dropped on the window). */
export function offerFile(path: string) {
  if (sendFileBlock.value) {
    files.error = sendFileBlock.value;
    return;
  }
  files.error = "";
  files.sending = path;
}

/** The system file picker (one file); the dialog opens on what was chosen. */
export async function pickFile() {
  const { open } = await import("@tauri-apps/plugin-dialog");
  const picked = await open({ multiple: false, directory: false });
  if (typeof picked === "string") offerFile(picked);
}

export async function loadFileSettings(): Promise<FileSettings | null> {
  try {
    const r = await call({ type: "fileSettings" });
    if (r.type === "fileSettings") {
      const { type: _type, ...s } = r;
      return s;
    }
  } catch {
    // No station selected: the defaults apply.
  }
  return null;
}

// ---- discovery: the heard list, the activity log, CQ and beacon outcomes (M3a Task 10)

/** Lines the activity drawer keeps (the core's ring holds more; it is re-read on resync). */
const ACTIVITY_MAX = 500;
/** How long a newly heard row stays highlighted (04 §2, owner request: about 3 s). */
export const HIGHLIGHT_MS = 3000;

export const discovery = reactive({
  /** The heard list, newest first; favourites with nothing heard sort last. */
  heard: [] as HeardStation[],
  /** The latest general broadcasts, newest first (at most 10). */
  broadcasts: [] as HeardBroadcast[],
  /** The broadcast whose details are open. */
  opened: null as HeardBroadcast | null,
  /** The activity log, newest first. */
  activity: [] as ActivityEntry[],
  /** The broadcast on air now (sent to the modem, its outcome not yet in). */
  onAir: null as BroadcastKind | null,
  /** The latest outcome of each kind of broadcast this run. */
  outcome: {} as Partial<Record<BroadcastKind, BroadcastOutcome>>,
  /** Rows heard just now, by callsign: the time they were heard (for the highlight). */
  fresh: {} as Record<string, number>,
  /** The latest polite announcement: "{callsign} heard: {Beacon|CQ}". */
  announce: "",
});

/** Newest heard first; never-heard favourites last, by callsign. */
function heardOrder(a: HeardStation, b: HeardStation): number {
  if (a.lastHeardUtc && b.lastHeardUtc) return b.lastHeardUtc.localeCompare(a.lastHeardUtc);
  if (a.lastHeardUtc || b.lastHeardUtc) return a.lastHeardUtc ? -1 : 1;
  return a.callsign.localeCompare(b.callsign);
}

/** A heard-list row from the core: new, heard again, or changed (SNR, star). */
function onHeard(st: HeardStation) {
  onAirLog.heard(st);
  const i = discovery.heard.findIndex((h) => h.callsign === st.callsign);
  const before = i >= 0 ? discovery.heard[i] : null;
  // A new observation is a newer last-heard time; a star or a completed SNR is not.
  const heardAgain = !!st.lastHeardUtc && st.lastHeardUtc !== before?.lastHeardUtc;
  if (i >= 0) discovery.heard.splice(i, 1, st);
  else discovery.heard.push(st);
  discovery.heard.sort(heardOrder);
  if (!heardAgain || !st.source) return;
  discovery.fresh[st.callsign] = Date.now();
  setTimeout(() => {
    if (Date.now() - (discovery.fresh[st.callsign] ?? 0) >= HIGHLIGHT_MS) delete discovery.fresh[st.callsign];
  }, HIGHLIGHT_MS + 50);
  badges.stationHeard(st.callsign);
  if (st.source !== "session") discovery.announce = t("heard.announce", { callsign: st.callsign, source: t(`heard.source.${st.source}`) });
}

/** Re-read the heard list alone: a station's observations may all be gone,
 *  leaving a favourite with nothing heard. */
async function reloadHeard() {
  const profile = activeProfile.value?.id;
  if (!profile) return;
  try {
    const h = await call({ type: "heard" });
    if (activeProfile.value?.id === profile && h.type === "heard") discovery.heard = [...h.stations].sort(heardOrder);
  } catch {
    // The next event or resync fills it.
  }
}

/** Re-read the heard list, the latest broadcasts and the activity log (start-up, resync, a new station). */
export async function reloadDiscovery() {
  const profile = activeProfile.value?.id;
  if (!profile) {
    discovery.broadcasts = [];
    discovery.opened = null;
    discovery.heard = [];
    discovery.activity = [];
    return;
  }
  try {
    const [h, a, b] = await Promise.all([call({ type: "heard" }), call({ type: "activity" }), call({ type: "heardBroadcasts" })]);
    // Another station was selected meanwhile: these lists are not its own.
    if (activeProfile.value?.id !== profile) return;
    // Merged, not replaced: an S/N may have arrived while the list was read.
    if (b.type === "heardBroadcasts") discovery.broadcasts = b.broadcasts.reduce(upsertLatest, discovery.broadcasts);
    if (h.type === "heard") discovery.heard = [...h.stations].sort(heardOrder);
    if (a.type === "activity") discovery.activity = [...a.entries].reverse().slice(0, ACTIVITY_MAX);
  } catch {
    // Shown as an empty list; the next event or resync fills it.
  }
}

/** The counters beside Heard, Broadcasts and Chats (badges.ts). App.vue says
 *  which of the three is on screen; another station starts them afresh. */
export const badges = reactive(new Badges());
/** The On air log in Operate (onAirLog.ts): this run's sends and hearings,
 *  for the station selected; another station starts it afresh. */
export const onAirLog = reactive(new OnAirLog());

/** Something is on air that the window knows of: a key-up, a broadcast, the
 *  tuning carrier. The shell checks the rig's PTT and the carrier too. */
export const transmitting = computed(() => onAirLog.pttSince !== null || !!discovery.onAir || !!snapshot.value?.tune.active);

// App sounds (owner, 1 Dec): chimes.ts picks the events; the shell plays them,
// never on the radio's devices and never while transmitting (sounds.rs).
const chimes = new Chimes();
onAppEvent((e) => {
  const kind = chimes.fromEvent(e);
  if (kind) playSound(kind, transmitting.value).catch(() => {});
});
watch(
  () => activeProfile.value?.id,
  () => {
    badges.clearAll();
    onAirLog.clear();
  },
);

/** A discovery command's refusal, shown inline beside the control that sent it. */
export const discoveryError = reactive({ cq: "", beacon: "", star: "", message: "" });

async function discoveryAct(slot: keyof typeof discoveryError, step: () => Promise<unknown>) {
  discoveryError[slot] = "";
  try {
    await step();
  } catch (e) {
    const text = describeError(e);
    // The on-air notice already says a broadcast is going out.
    if (!isBusyRefusal(text)) discoveryError[slot] = text;
  }
}

export const sendCq = () => discoveryAct("cq", () => call({ type: "sendCq" }));
export const sendBroadcastMessage = (text: string) => discoveryAct("message", () => call({ type: "sendBroadcastMessage", text }));
export const sendBeaconNow = () => discoveryAct("beacon", () => call({ type: "sendBeaconNow" }));
export const setBeacon = (on: boolean) => discoveryAct("beacon", () => call({ type: "setBeacon", on }));
export const setBeaconInterval = (minutes: number) => discoveryAct("beacon", () => call({ type: "setBeaconInterval", minutes }));
export const setBeaconContent = (includeGrid: boolean) =>
  discoveryAct("beacon", async () => {
    await call({ type: "setBeaconContent", includeGrid });
    // No event carries this setting: keep the local copy in step with the core.
    if (app.view) mirror.patch({ beacon: { ...app.view.snapshot.beacon, includeGrid } });
  });
export const setFavourite = (callsign: string, on: boolean) => discoveryAct("star", () => call({ type: "setFavourite", callsign, on }));
export const selectProfile = (id: string) => act(() => call({ type: "selectProfile", id }));

let convTimer: ReturnType<typeof setTimeout> | undefined;

function upsert(m: ChatMessage) {
  const i = chat.messages.findIndex((x) => x.id === m.id && x.direction === m.direction);
  // A change of state carries no reactions (chat extras): keep the ones shown.
  if (i >= 0) chat.messages[i] = { ...m, reactions: chat.messages[i].reactions };
  else {
    chat.arrived[m.direction + m.id] = true;
    chat.messages.push(m);
    chat.messages.sort((a, b) => a.seq - b.seq);
  }
}

/** A message changed or arrived. Never moves focus or switches conversations. */
function onMessage(m: ChatMessage) {
  onAirLog.message(m, session.value?.bandwidth ?? null);
  if (m.direction === "in" && m.state === "received") {
    const onScreen = m.peer === chat.open && (app.page === "operate" || app.page === "conversations");
    badges.messageReceived(`${m.peer}/${m.id}`, onScreen);
  }
  if (m.peer === chat.open) upsert(m);
  else if (m.direction === "in" && m.state === "received") chat.unread[m.peer] = (chat.unread[m.peer] ?? 0) + 1;
  clearTimeout(convTimer);
  convTimer = setTimeout(() => void loadConversations().catch(() => {}), 300);
}

export async function loadConversations() {
  const r = await call({ type: "conversations" });
  if (r.type === "conversations") chat.conversations = r.conversations;
}

/** Open `peer`'s conversation: the latest page of history and its draft. */
export async function openPeer(peer: string) {
  const p = peer.trim().toUpperCase();
  // The draft typed for the conversation being left is saved now, and the new
  // one is shown at once: no window where one peer's text sits under another.
  if (chat.open && chat.open !== p) flushDraft(chat.open);
  chat.error = "";
  chat.open = p;
  chat.draft = draftFor(p);
  chat.messages = [];
  chat.hasOlder = false;
  chat.arrived = {};
  delete chat.unread[p];
  if (!p || !activeProfile.value) return;
  try {
    const h = await call({ type: "history", peer: p, beforeSeq: null, limit: PAGE });
    if (h.type === "history" && chat.open === p) {
      chat.messages = h.messages;
      chat.hasOlder = h.messages.length === PAGE;
    }
  } catch (e) {
    chat.error = describeError(e);
  }
}

/** Close the open conversation (its draft is kept): the station home again. */
export const closePeer = () => openPeer("");

export async function loadOlder() {
  const first = chat.messages[0];
  if (!first || !chat.open) return;
  const p = chat.open;
  try {
    const h = await call({ type: "history", peer: p, beforeSeq: first.seq, limit: PAGE });
    if (h.type === "history" && chat.open === p) {
      chat.messages = [...h.messages, ...chat.messages];
      chat.hasOlder = h.messages.length === PAGE;
    }
  } catch (e) {
    chat.error = describeError(e);
  }
}

let firstLoad = true;

/** After start-up, a resync or a new station: reload the list and the open conversation. */
/** Another station was selected: nothing of the last one's chat or
 *  broadcasts stays on screen (its unread counts, open conversation, draft
 *  and broadcast outcomes belong to that station). */
export function forgetStation() {
  chat.open = "";
  chat.messages = [];
  chat.hasOlder = false;
  chat.draft = "";
  chat.unread = {};
  chat.arrived = {};
  chat.error = "";
  discovery.broadcasts = [];
  discovery.opened = null;
  discovery.outcome = {};
  discovery.fresh = {};
  discovery.announce = "";
}

export async function reloadChat() {
  if (!activeProfile.value) {
    chat.conversations = [];
    chat.messages = [];
    chat.open = "";
    return;
  }
  try {
    await loadConversations();
    let peer = chat.open;
    // At start-up only a live link's conversation opens: otherwise the station
    // home (M5 Task 11c, owner), never the last conversation in the list.
    if (firstLoad || !peer) peer = session.value?.peer ?? linkPeer.value ?? "";
    firstLoad = false;
    await openPeer(peer);
  } catch (e) {
    chat.error = describeError(e);
  }
}

/** Run a command; its error is shown in the chat area. */
export async function act(step: () => Promise<unknown>) {
  chat.error = "";
  try {
    await step();
  } catch (e) {
    chat.error = describeError(e);
  }
}

export function send(text: string) {
  const to = chat.open;
  // The message itself arrives as MessageChanged events, which may overtake
  // the reply: never apply the reply's "queued" over a newer state.
  return act(() => call({ type: "sendChat", peer: to, text }));
}

/** Drafts this window has typed, by station and peer: newer than the list. */
const drafts = new Map<string, string>();
/** Draft saves waiting out the typing delay, by station and peer. */
const draftTimers = new Map<string, { timer: ReturnType<typeof setTimeout>; profile: string; peer: string; text: string }>();
const draftKey = (peer: string) => `${activeProfile.value?.id ?? ""}/${peer}`;

/** The draft to show for `peer`: what was typed here, else what the store holds. */
function draftFor(peer: string): string {
  return drafts.get(draftKey(peer)) ?? chat.conversations.find((c) => c.peer === peer)?.draft ?? "";
}

/** Save a pending draft for `peer` now instead of after the typing delay. */
function flushDraft(peer: string) {
  const key = draftKey(peer);
  const pending = draftTimers.get(key);
  if (!pending) return;
  clearTimeout(pending.timer);
  draftTimers.delete(key);
  storeDraft(pending);
}

/** SaveDraft goes to the active station: never send one typed for another. */
function storeDraft(d: { profile: string; peer: string; text: string }) {
  if (activeProfile.value?.id === d.profile) call({ type: "saveDraft", peer: d.peer, text: d.text }).catch(() => {});
}

/** Keep the draft for the peer it was typed for (debounced per peer); never
 *  sent. Showing a peer's own draft again saves nothing. */
export function saveDraft(text: string) {
  const forPeer = chat.open;
  if (!activeProfile.value || !forPeer) return;
  const key = draftKey(forPeer);
  if (draftFor(forPeer) === text && !draftTimers.has(key)) return;
  drafts.set(key, text);
  const conv = chat.conversations.find((c) => c.peer === forPeer);
  if (conv) conv.draft = text || null;
  clearTimeout(draftTimers.get(key)?.timer);
  const pending = { profile: activeProfile.value.id, peer: forPeer, text };
  draftTimers.set(key, {
    ...pending,
    timer: setTimeout(() => {
      draftTimers.delete(key);
      storeDraft(pending);
    }, 500),
  });
}

export const retry = (m: ChatMessage) => act(() => call({ type: "retryChat", peer: m.peer, id: m.id }));
export const setReceiveOnly = (on: boolean) => act(() => call({ type: "setReceiveOnly", on }));
/** Call the open conversation's station, once the operator says yes (callConfirm.ts). */
export async function placeCall() {
  const peer = chat.open;
  if (!peer || !(await askToCall("call", peer))) return;
  await act(() => call({ type: "call", peer }));
}
export const cancelCall = () => act(() => call({ type: "cancelCall" }));
export const disconnect = () => act(() => call({ type: "disconnect" }));
export const abort = () => act(() => call({ type: "abort" }));
/** What waits for a clear channel goes now, with the channel busy. */
export const sendNow = () => act(() => call({ type: "sendNow" }));
/** What waits for a clear channel is not sent. */
export const cancelWait = () => act(() => call({ type: "cancelWait" }));
/** Ignore busy for 2 hours (VarAC's Ignore DCD), or stop. */
export const setIgnoreBusy = (on: boolean) => act(() => call({ type: "setIgnoreBusy", on }));

/** Bytes waiting to go to the open peer (queued, submitting, awaiting receipt). */
export const queuedBytes = computed(() =>
  chat.messages
    .filter((m) => m.direction === "out" && ["queued", "submitting", "awaiting_receipt"].includes(m.state))
    .reduce((n, m) => n + new TextEncoder().encode(m.body).length, 0),
);

export function stopTimers() {
  clearTimeout(convTimer);
  for (const peer of [...draftTimers.values()].map((d) => d.peer)) flushDraft(peer);
}

/** The modem's state as a word in the current language (the pill and the Link panel). */
export const modemLabel = computed(() => t(`modem.${modemState.value}`));

// ---- the logbook, macros and history search (M3a Task 11)

/** Records the Logbook reads (the core keeps at most 500 newest). */
const LOGBOOK_MAX = 500;
/** CQs, beacons and station IDs transmitted, oldest first, from the core's
 *  activity log (it outlives a window reload): the transcript's inline rows
 *  (docs/04 §8.1). The core pins this wording (broadcast.rs,
 *  transmitted_lines_keep_the_wording_the_transcript_reads). */
const TRANSMITTED: [RegExp, "cq" | "beacon" | "id"][] = [
  [/^cq transmitted/i, "cq"],
  [/^beacon transmitted/i, "beacon"],
  [/^station id transmitted/i, "id"],
];
export const transmitted = computed(() =>
  discovery.activity
    .filter((e) => e.kind === "broadcast")
    .flatMap((e) => TRANSMITTED.filter(([re]) => re.test(e.text)).map(([, kind]) => ({ kind, utc: e.atUtc })))
    .reverse(),
);

export const logbook = reactive({ qsos: [] as Qso[], error: "" });

function upsertQso(q: Qso) {
  const i = logbook.qsos.findIndex((x) => x.id === q.id);
  if (i >= 0) logbook.qsos.splice(i, 1, q);
  else logbook.qsos.unshift(q);
}

export async function reloadLogbook() {
  if (!activeProfile.value) {
    logbook.qsos = [];
    return;
  }
  try {
    const r = await call({ type: "qsos", limit: LOGBOOK_MAX });
    if (r.type === "qsos") logbook.qsos = r.qsos;
  } catch (e) {
    logbook.error = describeError(e);
  }
}

/** Save a draft's edits; the core answers with the record (and a qso event). */
export async function updateQso(id: string, edit: QsoEdit): Promise<Qso | null> {
  const r = await call({ type: "updateQso", id, edit });
  if (r.type !== "qso") return null;
  upsertQso(r);
  return r;
}

export async function finaliseQso(id: string): Promise<Qso | null> {
  const r = await call({ type: "finaliseQso", id });
  if (r.type !== "qso") return null;
  upsertQso(r);
  return r;
}

export async function setFinaliseOnDisconnect(on: boolean) {
  await call({ type: "setFinaliseOnDisconnect", on });
  // No event carries this setting: keep the local copy in step with the core.
  mirror.patch({ finaliseOnDisconnect: on });
}

/** The MODE an ADIF export writes (owner, 24 Nov: Log4OM does not know DYNAMIC). */
export async function setAdifMode(mode: string) {
  await call({ type: "setAdifMode", mode });
  mirror.patch({ adifMode: mode.trim().toUpperCase() });
}

/** Re-read the encryption state (the notice) after a change: no event carries it. */
async function refreshEncryption() {
  const r = await call({ type: "snapshot" });
  if (r.type === "snapshot") mirror.patch({ encryption: r.encryption });
}

/** The operator read the legal notice about encryption (kept per station). */
export async function acknowledgeEncryptionNotice() {
  await call({ type: "acknowledgeEncryptionNotice" });
  await refreshEncryption();
}

export async function setEncryptionOn(on: boolean) {
  await call({ type: "setEncryptionOn", on });
  await refreshEncryption();
}

/** Release a link that came up unencrypted, for this session only. */
export async function sendUnencrypted(sessionId: string) {
  await call({ type: "sendUnencrypted", sessionId });
}

export async function createStationKey() {
  await call({ type: "createStationKey" });
  await refreshEncryption();
}

export async function deleteStationKey() {
  await call({ type: "deleteStationKey" });
  await refreshEncryption();
}

export async function exportPublicKey(path: string) {
  await call({ type: "exportPublicKey", path });
  await refreshEncryption();
}

/** What a public key file holds, before anything is trusted. */
export async function readPublicKey(path: string) {
  const r = await call({ type: "readPublicKey", path });
  if (r.type !== "peerKey") throw new Error(r.type);
  return r;
}

export async function addTrustedStation(path: string, callsign: string, fingerprint: string, replace: boolean) {
  await call({ type: "addTrustedStation", path, callsign, fingerprint, replace });
  await refreshEncryption();
}

export async function removeTrustedStation(callsign: string) {
  await call({ type: "removeTrustedStation", callsign });
  await refreshEncryption();
}


/** Report the stations heard to PSK Reporter (app-wide; on by default). */
export async function setPskReporter(on: boolean) {
  await call({ type: "setPskReporter", on });
  const r = await call({ type: "snapshot" });
  if (r.type === "snapshot") mirror.patch({ psk: r.psk });
}

/** Mercury's busy detector, "Listen before transmit" (owner, 24 Nov: on by default). */
export async function setBusyDetect(on: boolean) {
  await call({ type: "setBusyDetect", on });
  mirror.patch({ busyDetect: on });
}

export const macros = reactive({ list: [] as MacroDef[], error: "" });

export async function loadMacros() {
  macros.error = "";
  if (!activeProfile.value) {
    macros.list = [];
    return;
  }
  try {
    const r = await call({ type: "macros" });
    if (r.type === "macros") macros.list = r.macros;
  } catch (e) {
    macros.error = describeError(e);
  }
}

/** Add (empty id) or change a macro; the error is the core's, field by field. */
export async function saveMacro(def: MacroDef) {
  await call({ type: "saveMacro", macro: def });
  await loadMacros();
}

export async function deleteMacro(id: string) {
  await call({ type: "deleteMacro", id });
  await loadMacros();
}

/** A macro's text for the draft, with the tags that had no value. Nothing is sent. */
export async function expandMacro(id: string): Promise<{ text: string; missing: string[] }> {
  const r = await call({ type: "expandMacro", id, peer: chat.open || null, allowEmail: false });
  if (r.type !== "expanded") throw new Error(r.type);
  return { text: r.text, missing: r.missing };
}

/** Messages to or from anyone whose text or callsign holds `query`, newest first. */
export async function searchHistory(query: string): Promise<ChatMessage[]> {
  const r = await call({ type: "searchHistory", query, limit: 20 });
  return r.type === "history" ? r.messages : [];
}

watch(
  () => activeProfile.value?.id,
  () => {
    void reloadLogbook();
    void loadMacros();
  },
);

/** Keep the desktop notification preferences. No event carries them, so the
 *  local copy changes first (a second quick change builds on the first) and
 *  goes back if the core refuses. */
export async function setNotifyPrefs(prefs: NotifyPrefs) {
  const before = app.view?.snapshot.notifyPrefs;
  mirror.patch({ notifyPrefs: prefs });
  try {
    await call({ type: "setNotifyPrefs", prefs });
  } catch (e) {
    if (before && app.view?.snapshot.notifyPrefs === prefs) mirror.patch({ notifyPrefs: before });
    throw e;
  }
}
