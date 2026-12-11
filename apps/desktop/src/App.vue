<script setup lang="ts">
// The MercuryChat window (docs/04 §2, M2 parts): header with the explicit
// mode, navigation rail, persistent recovery banners and the views. Every
// action is a typed command (api.ts); state comes back as events (store.ts).
import { invoke } from "@tauri-apps/api/core";
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { call, describeError } from "./api";
import { info, measureIpc } from "./diag";
import { onEvent as notifyOn, startNotifier, stopNotifier } from "./notifier";
import { t } from "./i18n";
import {
  activeProfile, app, badges, canAbort, chat, detail, selectProfile, forgetStation, discovery, linkPeer, mirror, modemLabel, modemState, modeWord, offerFile, onAppEvent, openPeer, reloadChat, reloadDiscovery,
  reloadTransfers, session, snapshot, stopTimers, txWait, type ViewName,
} from "./store";
import Conversations from "./views/Conversations.vue";
import MapView from "./views/Map.vue";
import Diagnostics from "./views/Diagnostics.vue";
import Files from "./views/Files.vue";
import Logbook from "./views/Logbook.vue";
import Broadcasts from "./views/Broadcasts.vue";
import BroadcastMenu from "./components/BroadcastMenu.vue";
import EncryptionSwitch from "./components/EncryptionSwitch.vue";
import HoldDialog from "./components/HoldDialog.vue";
import Operate from "./views/Operate.vue";
import Settings from "./views/Settings.vue";
import Welcome from "./views/Welcome.vue";
import Wizard from "./views/Wizard.vue";
import AppLogo from "./components/AppLogo.vue";
import MoreDetails from "./components/MoreDetails.vue";
import { hasMore, summaryLine } from "./errorText";
import BroadcastDetail from "./components/BroadcastDetail.vue";
import ContextMenu from "./components/ContextMenu.vue";
import StationMenu from "./components/StationMenu.vue";
import { countdown } from "./components/countdown";
import SendFileDialog from "./components/SendFileDialog.vue";
import CallConfirm from "./components/CallConfirm.vue";
import { linkStarted } from "./callConfirm";
import { answerCall, callAsk } from "./callConfirmState";
import UpdateNotice from "./components/UpdateNotice.vue";
import Sidebar from "./components/Sidebar.vue";
import StationStrip from "./components/StationStrip.vue";
import WindowControls from "./components/WindowControls.vue";
import WaitNotice from "./components/WaitNotice.vue";
import type { WaitKind } from "./bindings/WaitKind";
import type { RigBanner } from "./bindings/RigBanner";
import { currentBand, dismissRigBanner, rigView, shownBandwidth, shownFreq, shownMode } from "./rig";
import { isVoiceMode } from "./voiceMode";
import { builtin, loadBuiltin } from "./builtin";
import { formatDigits } from "./components/freqStep";
import { stripOpen } from "./stripState";
import { badgeText, type BadgeItem } from "./badges";
import { away, noteInput, setAway, startExtras, stopExtras } from "./chatExtrasState";
import { showDiagnostics } from "./buildKind";
import { loadWizard, wizard, wizardLoaded } from "./wizardState";
import Tour from "./components/Tour.vue";
import TourOffer from "./components/TourOffer.vue";
import type { TourView } from "./tour";
import { trayTooltip } from "./desktop";

const startupError = ref("");
const now = ref(new Date());
let clock: ReturnType<typeof setInterval> | undefined;

// The rail in the canvas's order (M5 Task 11c, owner): Operate (the idle
// station home, owner 25 Nov), then Chats and Heard (the Operate page with
// that list beside it), Files, Logbook; Diagnostics and
// Settings at the bottom. The Conversations page (a conversation's history
// with its search) opens from the conversation's "…" and keeps Chats selected.
type RailItem = { id: string; label: string; icon: string; page: ViewName; side?: "chats" };
const RAIL: RailItem[] = [
  { id: "operate", page: "operate", label: "nav.operate", icon: "M4 17a8 8 0 1 1 16 0M12 17l4-5M3 20h18" },
  { id: "chats", page: "operate", side: "chats", label: "nav.chats", icon: "M7 4h10a4 4 0 0 1 4 4v6a4 4 0 0 1-4 4H9l-5 3v-4a4 4 0 0 1-1-3V8a4 4 0 0 1 4-4Zm0 6h10M7 13h6" },
  { id: "files", page: "files", label: "nav.files", icon: "M6 3h8l5 5v13H6zM14 3v5h5M9 13h7M9 17h5" },
  { id: "broadcasts", page: "broadcasts", label: "nav.broadcasts", icon: "M4 11v2a1 1 0 0 0 1 1h2l5 4V6L7 10H5a1 1 0 0 0-1 1Zm13-2a4 4 0 0 1 0 6M19.5 6.5a8 8 0 0 1 0 11" },
  { id: "logbook", page: "logbook", label: "nav.logbook", icon: "M5 4h11a3 3 0 0 1 3 3v13H8a3 3 0 0 1-3-3V4Zm0 13a3 3 0 0 1 3-3h11M9 8h6" },
  { id: "map", page: "map", label: "nav.map", icon: "M12 21s-6-5.2-6-10a6 6 0 1 1 12 0c0 4.8-6 10-6 10Zm0-8a2 2 0 1 0 0-4 2 2 0 0 0 0 4Z" },
  { id: "diagnostics", page: "diagnostics", label: "nav.diagnostics", icon: "M3 13h4l3-7 4 12 3-5h4" },
  { id: "settings", page: "settings", label: "nav.settings", icon: "M4 6h5m4 0h7M4 12h9m4 0h3M4 18h3m4 0h9M9 4h4v4H9zM13 10h4v4h-4zM7 16h4v4H7z" },
];
/** "Beacon in 09:24" (the canvas's header): only while periodic beacons are on and one is due. */
const beaconIn = computed(() => {
  const b = snapshot.value?.beacon;
  if (!b?.active || !b.nextDueUtc) return "";
  const left = countdown(b.nextDueUtc, now.value.getTime());
  return left.startsWith("00:") ? left.slice(3) : left;
});
/** The status capsule's tint, from the modem's state (its words say the same). */
const stateTone = computed(() => {
  const s = modemState.value;
  if (s === "ready" || s === "listening" || s === "connected") return "ok";
  if (s === "faulted") return "danger";
  if (s === "unavailable") return "none";
  return "warn";
});
const CHAT_PAGES: ViewName[] = ["operate", "conversations"];
/** A link under way: its conversation's header stays on screen, so there is no station home. */
const linkedPeer = computed(() => (canAbort.value ? session.value?.peer ?? linkPeer.value ?? "" : ""));
/** The operator came by "Operate" (or has just started), not by Chats or Heard. */
const viaOperate = ref(true);
const atHome = computed(() => app.page === "operate" && viaOperate.value && !chat.open && !linkedPeer.value);
// Closing a conversation lands on the station home too.
watch(() => chat.open, (now, before) => { if (before && !now) viaOperate.value = true; });
// A link that starts while "Call?" is open answers it Cancel.
watch(modemState, (s) => { if (callAsk.open && linkStarted(s)) answerCall(false); });
/** The rail as shown: Diagnostics only in development builds and pre-releases (owner, 1 Dec). */
const railItems = computed(() => RAIL.filter((r) => r.id !== "diagnostics" || showDiagnostics(info.value)));
/** The rail item for where the operator is. */
function railOn(r: RailItem): boolean {
  if (r.id === "operate") return atHome.value;
  if (r.side) return !atHome.value && CHAT_PAGES.includes(app.page) && app.sideTab === r.side;
  return app.page === r.page;
}
function goRail(r: RailItem) {
  // The sidebar shows the heard stations unless Chats was chosen (owner, 1 Dec).
  if (!r.side) app.sideTab = "heard";
  if (r.id === "operate") {
    viaOperate.value = true;
    // The station home needs no conversation open (the draft is kept). With a
    // link under way, Operate shows that conversation instead.
    if (chat.open !== linkedPeer.value) void openPeer(linkedPeer.value);
    app.drawer = null;
    app.page = "operate";
    return;
  }
  if (r.side) {
    viaOperate.value = false;
    app.sideTab = r.side;
    // Below 960 px the list is a drawer: the rail opens it.
    if (window.matchMedia("(max-width: 960px)").matches) app.drawer = "peers";
    else app.drawer = null;
    app.page = "operate";
    return;
  }
  go(r.page);
}

// ---- the app tour (app-tour design, 8 Dec 2026): it opens views the way the
// rail does, and puts the operator back where they were when it ends.
const railItem = (id: string) => RAIL.find((r) => r.id === id)!;
const NARROW = "(max-width: 960px)";
async function tourGo(view: TourView) {
  switch (view) {
    case "keep":
      return;
    case "home":
      goRail(railItem("operate"));
      return;
    case "heard":
      app.sideTab = "heard";
      // Below 960 px the list is a drawer.
      app.drawer = window.matchMedia(NARROW).matches ? "peers" : null;
      return;
    case "chats":
      goRail(railItem("chats"));
      return;
    case "latestChat": {
      // The conversation itself, not the list: below 960 px the drawer would cover it.
      viaOperate.value = false;
      app.sideTab = "chats";
      app.page = "operate";
      app.drawer = null;
      const latest = chat.conversations[0]?.peer;
      if (latest && chat.open !== latest) await openPeer(latest);
      return;
    }
    case "map":
      go("map");
      return;
  }
}
type Place = { page: ViewName; sideTab: "chats" | "heard"; drawer: typeof app.drawer; strip: boolean; open: string; viaOperate: boolean; focus: HTMLElement | null };
let tourFrom: Place | null = null;
function tourBegin() {
  tourFrom = {
    page: app.page, sideTab: app.sideTab, drawer: app.drawer, strip: stripOpen.value, open: chat.open, viaOperate: viaOperate.value,
    focus: document.activeElement as HTMLElement | null,
  };
}
async function tourEnd(restore: boolean) {
  const p = tourFrom;
  tourFrom = null;
  // A link ended it: Operate shows that link's conversation, wherever the tour had got to.
  if (!restore) {
    goRail(railItem("operate"));
    return;
  }
  if (!p) return;
  if (chat.open !== p.open) await openPeer(p.open);
  app.page = p.page;
  app.sideTab = p.sideTab;
  app.drawer = p.drawer;
  stripOpen.value = p.strip;
  // After the conversation: closing one sets viaOperate on its own.
  viaOperate.value = p.viaOperate;
  await nextTick();
  if (p.focus?.isConnected) p.focus.focus();
}

/** The rig's banners (M3b): each is dismissible only once it is safe to. */
/** The radio reports a voice mode while the station is up (owner, 30 Nov):
 *  a call Mercury answers would send the microphone, not Mercury's audio. */
const voiceMode = computed(() => {
  const r = rigView.value;
  const up = modemState.value === "ready" || modemState.value === "listening";
  return up && r?.link.type === "up" && isVoiceMode(r.mode) ? r.mode : null;
});
const rigBanners = computed(() => {
  const r = rigView.value;
  if (!r) return [];
  return r.banners.map((b: RigBanner) => ({
    banner: b,
    tone: b === "lostWhileKeyed" || b === "txLimitStopFailed" ? "err" : "warn",
    text: t(`banner.rig.${b}`),
    canDismiss:
      b === "lostWhileKeyed" || b === "txLimitStopFailed" ? r.ptt === "off" : b === "pttNotFollowing" ? r.fault !== "pttNotFollowing" : true,
  }));
});

const firstUse = computed(() => snapshot.value !== null && snapshot.value.profiles.length === 0);
/** The first-run wizard (M5 §6) until it is done, ahead of the plain setup screen. */
const inWizard = computed(() => snapshot.value !== null && wizard.value !== null && !wizard.value.done);
/** Setting up: no strip, no sidebar, the rail only. */
const setup = computed(() => firstUse.value || inWizard.value);
/** What waits for a clear channel shows where a broadcast in flight shows (wait-for-clear design):
 *  here, except a call whose conversation is open, which shows it in place of its Calling step. */
const callOnOperate = computed(() => app.page === "operate" && !!txWait.value?.peer && chat.open === txWait.value.peer);
const waitKinds = computed<WaitKind[]>(() => ["cq", "beacon", "message", "qsy", "tune", ...(callOnOperate.value ? [] : (["call"] as WaitKind[]))]);
const utc = computed(() => now.value.toISOString().slice(11, 19) + " UTC");

// ---- the counters beside Heard, Broadcasts and Chats (owner, 1 Dec): they
// count only while that item is not on screen. The sidebar's list is on
// screen beside every page, or below 960 px while its drawer is open.
const narrow = ref(window.matchMedia("(max-width: 960px)").matches);
const narrowQuery = window.matchMedia("(max-width: 960px)");
const onNarrow = (e: MediaQueryListEvent) => (narrow.value = e.matches);
onMounted(() => narrowQuery.addEventListener("change", onNarrow));
onUnmounted(() => narrowQuery.removeEventListener("change", onNarrow));
watch(
  () => {
    const listShown = !!snapshot.value && !setup.value && (!narrow.value || app.drawer === "peers");
    return [listShown && app.sideTab === "heard", listShown && app.sideTab === "chats", app.page === "broadcasts"] as const;
  },
  ([heard, chats, broadcasts]) => {
    badges.setOpen("heard", heard);
    badges.setOpen("chats", chats);
    badges.setOpen("broadcasts", broadcasts);
  },
  { immediate: true },
);
/** The rail items that carry a counter, and the words read out for it. */
const RAIL_BADGE: Partial<Record<string, { item: BadgeItem; words: string }>> = {
  chats: { item: "chats", words: "sidebar.chatsNew" },
  broadcasts: { item: "broadcasts", words: "nav.broadcastsNew" },
};
const railCount = (id: string) => (RAIL_BADGE[id] ? badges.count(RAIL_BADGE[id].item) : 0);
const where = computed(() => {
  const p = activeProfile.value;
  if (!p) return "";
  if (p.modem.kind === "simulator") return info.value?.simulator === false ? t("profile.simulatorUnavailable") : t("where.simulator");
  if (p.modem.kind === "builtIn") return builtin.value?.mercury ? t("where.builtInVersion", { version: builtin.value.mercury }) : t("where.builtIn");
  return t("where.mercury", { host: p.modem.host, port: p.modem.controlPort });
});

/** The tray's words (A1), in this window's language: its tooltip follows the station's mode. */
watch(
  () => [snapshot.value ? (activeProfile.value?.callsign ?? null) : null, modeWord.value, t("tray.show")] as const,
  ([call, mode]) => {
    if (!snapshot.value) return;
    const text = {
      tooltip: trayTooltip(call, mode ?? ""),
      show: t("tray.show"),
      quit: t("tray.quit"),
      hiddenTitle: t("tray.hiddenTitle"),
      hiddenBody: t("tray.hiddenBody"),
    };
    invoke("tray_text", { text }).catch((e) => console.warn("tray text:", e));
  },
  { immediate: true },
);

/** The header's station pill (the design canvas): the dial frequency as the strip shows it. */
const pillFreq = computed(() => formatDigits(shownFreq.value?.hz));

/** Start the station again (what choosing it again in Settings does). */
const retrying = ref(false);
async function retryStation() {
  const id = activeProfile.value?.id;
  if (!id) return;
  retrying.value = true;
  try { await selectProfile(id); } finally { retrying.value = false; }
}

/** The persistent banner for the modem's state (docs/04 §3 Recover). */
const banner = computed(() => {
  switch (modemState.value) {
    case "recovering":
      return { tone: "warn", role: "alert", text: t("banner.recovering") };
    case "faulted": {
      // The first line only; a log tail after it is behind "Details".
      const d = detail.value ?? "";
      return {
        tone: "err",
        role: "alert",
        text: t("banner.fault", { detail: d ? summaryLine(d) : t("banner.faultUnknown") }),
        retry: true,
        more: d && hasMore(d) ? d : undefined,
      };
    }
    case "draining":
      return detail.value === "aborting"
        ? { tone: "warn", role: "status", text: t("banner.aborting") }
        : { tone: "info", role: "status", text: t("banner.finishing") };
    default:
      if (detail.value?.startsWith("aborted:")) {
        return { tone: "warn", role: "status", text: t("banner.aborted", { reason: detail.value.slice(8).trim() }) };
      }
      return null;
  }
});
/** The station's mode, as the core reports it (D18): never ahead of the core. */
const receiveOnly = computed(() => snapshot.value?.receiveOnly ?? false);
/** Chosen during a call or session: it takes effect when the link ends (the live link is never touched). */
const receiveOnlyPending = computed(() => snapshot.value?.receiveOnlyPending ?? false);
const modeWordKey = computed(() => (receiveOnlyPending.value ? "mode.receiveOnlyPending" : receiveOnly.value ? "mode.receiveOnly" : "mode.answering"));
/** The switch's tooltip: while pending, this session still runs (it answered or called), so it does not say "never answers". */
const switchTitleKey = computed(() =>
  receiveOnlyPending.value ? "mode.receiveOnlyPendingTitle" : receiveOnly.value ? "mode.receiveOnlyTitle" : "mode.answeringTitle",
);
/** The full status for the header's tooltip: the state, its detail and what it means. */
const stateTitle = computed(() => [...new Set([modemLabel.value, where.value, detail.value, modeWord.value].filter((x): x is string => !!x))].join(" · "));
const rxError = ref("");
const encryptionError = ref("");

/** Ask the core to switch; the switch itself only follows the snapshot, so a refused command leaves it as it was. */
async function toggleReceiveOnly(e: Event) {
  const box = e.target as HTMLInputElement;
  const wanted = box.checked;
  box.checked = receiveOnly.value;
  rxError.value = "";
  try {
    await call({ type: "setReceiveOnly", on: wanted });
  } catch (err) {
    rxError.value = describeError(err);
  } finally {
    box.checked = receiveOnly.value;
  }
}
const otherSession = computed(() => (session.value && session.value.peer !== chat.open ? session.value : null));

function go(page: ViewName) {
  app.page = page;
  app.drawer = null;
}
function onKey(e: KeyboardEvent) {
  // Escape closes a drawer; it never aborts a session (docs/04 §5).
  // A drawer is on top, so it closes first; then the station panel.
  if (e.key === "Escape" && app.drawer) {
    app.drawer = null;
    e.preventDefault();
  } else if (e.key === "Escape" && stripOpen.value) {
    stripOpen.value = false;
    e.preventDefault();
  }
}

watch(
  () => activeProfile.value?.id,
  (id, old) => {
    if (id !== old) {
      // The last station's chat and broadcasts go at once.
      if (old !== undefined) forgetStation();
      else {
        discovery.broadcasts = [];
        discovery.opened = null;
      }
      void reloadChat();
      void reloadDiscovery();
      void reloadTransfers();
    }
  },
);

// A file dropped on the window while a conversation is shown opens the send
// dialog on it (M4); elsewhere, or with no session, nothing is sent.
let unlistenDrop: (() => void) | undefined;
async function listenForDrops() {
  const { getCurrentWebview } = await import("@tauri-apps/api/webview");
  unlistenDrop = await getCurrentWebview().onDragDropEvent((e) => {
    if (e.payload.type !== "drop" || !e.payload.paths.length) return;
    if (app.page !== "operate" && app.page !== "conversations") return;
    offerFile(e.payload.paths[0]);
  });
}

onMounted(async () => {
  clock = setInterval(() => (now.value = new Date()), 1000);
  document.addEventListener("keydown", onKey);
  try {
    info.value = await invoke("app_info");
    if (info.value?.startup_error) {
      // No retry loop: the operator reads this and closes the window.
      startupError.value = info.value.startup_error;
      return;
    }
    onAppEvent(notifyOn);
    startNotifier();
    await mirror.start();
    // The chat extras' clock: the typing line and auto-away, which ends at the next input.
    startExtras();
    document.addEventListener("keydown", noteInput, true);
    document.addEventListener("pointerdown", noteInput, true);
    await loadWizard();
    void loadBuiltin();
    void reloadTransfers();
    void listenForDrops().catch((e) => console.warn("drag and drop unavailable:", e));
    // A background start (A1) stays in the tray unless the operator is needed here.
    const selfMeasure = await invoke<boolean>("ui_ready", { attention: setup.value });
    if (selfMeasure) await measureIpc(200);
  } catch (e) {
    startupError.value = describeError(e);
    // The window is still hidden behind the splash: show it now, with the error.
    void invoke("ui_ready", { attention: true }).catch(() => {});
  }
});
onUnmounted(() => {
  unlistenDrop?.();
  mirror.stop();
  stopTimers();
  stopExtras();
  document.removeEventListener("keydown", noteInput, true);
  document.removeEventListener("pointerdown", noteInput, true);
  stopNotifier();
  clearInterval(clock);
  document.removeEventListener("keydown", onKey);
});
</script>

<template>
  <div v-if="startupError" class="failed">
    <section class="card" role="alert" aria-labelledby="h-fail">
      <h2 id="h-fail">{{ t("app.startFailed") }}</h2>
      <p class="err">{{ startupError }}</p>
      <p class="muted">{{ t("app.closeToExit") }}</p>
    </section>
  </div>

  <div v-else class="shell">
    <!-- This header is the frameless window's title bar. The drag attributes
         handle dragging on platforms without WebView2's native drag region. -->
    <header data-tauri-drag-region>
      <div class="brand" data-tauri-drag-region>
        <AppLogo class="mark" :size="28" data-tauri-drag-region />
        <b>MercuryChat</b><span class="alpha small">{{ t("app.alpha") }}</span>
      </div>
      <button v-if="!setup" class="toggle-sidebar quiet" :aria-expanded="app.drawer === 'peers'" @click="app.drawer = app.drawer === 'peers' ? null : 'peers'">
        {{ t("sidebar.toggle") }}
        <!-- Below 960 px the heard list is in this drawer: its count is here (the rail has no Heard). -->
        <span v-if="badges.count('heard')" :key="badges.count('heard')" class="rail-badge toggle-badge">
          <span aria-hidden="true">{{ badgeText(badges.count("heard")) }}</span><span class="sr-only">{{ t("sidebar.heardNew", badges.count("heard")) }}</span>
        </span>
      </button>
      <!-- The station pill (design canvas): callsign, dial frequency and the strip's chips; it opens and closes the station strip. -->
      <button
        v-if="activeProfile"
        class="station station-pill"
        :aria-expanded="setup ? undefined : stripOpen"
        :aria-controls="setup ? undefined : 'station-panel'"
        :disabled="setup"
        :title="setup ? where : t(stripOpen ? 'strip.collapse' : 'strip.expand')"
        @click="stripOpen = !stripOpen"
      >
        <b class="mono call">{{ activeProfile.callsign }}</b>
        <span class="divider" aria-hidden="true"></span>
        <span class="freq-digits pill-freq">{{ pillFreq }}</span>
        <span class="chips small">
          <span class="chip mono">{{ currentBand ?? t("strip.noBand") }}</span>
          <span class="chip mono">{{ shownMode ?? t("strip.noMode") }}</span>
          <span class="chip mono">{{ shownBandwidth }}</span>
        </span>
        <span v-if="!setup" class="chevron" aria-hidden="true">{{ stripOpen ? "▴" : "▾" }}</span>
      </button>
      <span v-if="activeProfile && !inWizard" class="station-mode" role="status" aria-live="polite">
        <span :class="['mode-word', { rx: receiveOnly }]">{{ t(modeWordKey) }}</span>
        <label class="switch warn" :title="t(switchTitleKey)">
          <input type="checkbox" role="switch" :checked="receiveOnly" :disabled="modemState === 'unavailable'" :aria-label="t('mode.receiveOnly')" @change="toggleReceiveOnly" />
          <span class="track" aria-hidden="true"></span>
        </label>
      </span>
      <EncryptionSwitch v-if="!inWizard && !setup" @failed="encryptionError = $event" />
      <BroadcastMenu v-if="!inWizard && !setup" />
      <!-- "I'm away" (chat extras): the badge while it is on; a click ends it. -->
      <button v-if="away.on && !inWizard && !setup" class="away-badge small" :title="t('extras.away.badgeTitle')" @click="setAway(false)">
        {{ t(away.auto ? "extras.away.badgeAuto" : "extras.away.badge") }}
      </button>
      <span class="grow" data-tauri-drag-region></span>
      <span v-if="beaconIn && !setup" class="beacon-in small" :title="t('header.beaconInTitle')" data-tauri-drag-region>
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 12h.01M8.5 8.5a5 5 0 0 0 0 7M15.5 8.5a5 5 0 0 1 0 7" /></svg>
        <i18n-t keypath="header.beaconIn" tag="span" scope="global"><template #time><b class="mono">{{ beaconIn }}</b></template></i18n-t>
      </span>
      <!-- The modem's state, the one place it is said (owner, 17 Nov): a long detail is cut with an ellipsis; hover shows it all. -->
      <span class="state" :data-tone="stateTone" role="status" aria-live="polite" :title="stateTitle" data-tauri-drag-region>
        <span :class="['pill', modemState]"><span class="dot" aria-hidden="true"></span>{{ modemLabel }}</span>
        <span v-if="detail" class="detail muted small">{{ detail }}</span>
      </span>
      <span class="utc mono small muted" :aria-label="t('app.utcAria')" data-tauri-drag-region>{{ utc }}</span>
      <WindowControls />
    </header>

    <!-- The station panel drops from the header's station pill; closed, it shows only what needs attention. -->
    <StationStrip v-if="snapshot && !setup" :now="now.getTime()" />
    <!-- One notice while a CQ, beacon, broadcast or QSY is going out (owner, 30 Nov); the other sends wait, disabled. -->
    <p v-if="discovery.onAir && !setup" class="banner info on-air" role="status">{{ t(`banner.onAir.${discovery.onAir}`) }}</p>
    <!-- A send waiting for a clear channel, with Send now and Cancel, in the same place (wait-for-clear design, 7 Dec 2026). -->
    <WaitNotice v-if="!setup" class="banner info waiting" :kinds="waitKinds" />

    <p v-if="rxError" class="banner err" role="alert">
      {{ t("banner.receiveOnlyFailed", { reason: rxError }) }}
      <button class="quiet" @click="rxError = ''">{{ t("banner.dismiss") }}</button>
    </p>
    <p v-if="encryptionError" class="banner err" role="alert">
      {{ encryptionError }}
      <button class="quiet" @click="encryptionError = ''">{{ t("banner.dismiss") }}</button>
    </p>
    <HoldDialog v-if="!setup" />
    <UpdateNotice v-if="!setup" />
    <div v-if="banner" :class="['banner', banner.tone]" :role="banner.role">
      <span>{{ banner.text }}</span>
      <MoreDetails v-if="banner.more" :text="banner.more" />
      <button v-if="banner.retry && activeProfile" class="retry" :disabled="retrying" @click="retryStation">{{ t("banner.retry") }}</button>
    </div>
    <p v-if="voiceMode && !setup" class="banner warn voice-mode" role="alert">{{ t("banner.voiceMode", { mode: voiceMode }) }}</p>
    <p v-for="b in rigBanners" :key="b.banner" :class="['banner', 'rig-banner', b.banner, b.tone]" role="alert">
      {{ b.text }}
      <button v-if="b.canDismiss" class="quiet" @click="dismissRigBanner(b.banner)">{{ t("banner.dismiss") }}</button>
    </p>
    <p v-if="app.view?.callFailed" class="banner err" role="alert">
      {{ t("banner.callFailed", { reason: app.view.callFailed }) }}
      <button class="quiet" @click="app.view && (app.view.callFailed = null)">{{ t("banner.dismiss") }}</button>
    </p>
    <p v-if="otherSession && app.page === 'operate'" class="banner info" role="status">
      <i18n-t keypath="banner.otherSession" tag="span" scope="global">
        <template #peer><b class="mono">{{ otherSession.peer }}</b></template>
        <template #direction>{{ t(otherSession.direction === "incoming" ? "direction.incomingInline" : "direction.outgoingInline") }}</template>
      </i18n-t>
      <button class="quiet" @click="openPeer(otherSession.peer)">{{ t("banner.open") }}</button>
    </p>


    <div :class="['body', { solo: setup || !snapshot }]">
      <nav class="rail" :aria-label="t('nav.label')">
        <button
          v-for="r in railItems"
          :key="r.id"
          :class="{ selected: railOn(r) && !setup }"
          :data-rail="r.id"
          :aria-current="railOn(r) ? 'page' : undefined"
          :title="t(r.label)"
          :aria-label="t(r.label)"
          @click="goRail(r)"
        >
          <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="r.icon" /></svg>
          {{ t(r.label) }}
          <!-- Keyed by its number: each new count pops in (owner, 1 Dec). -->
          <span v-if="railCount(r.id)" :id="`rail-${r.id}-new`" :key="railCount(r.id)" :class="['rail-badge', `rail-badge-${r.id}`]">
            <span aria-hidden="true">{{ badgeText(railCount(r.id)) }}</span><span class="sr-only">{{ t(RAIL_BADGE[r.id]!.words, railCount(r.id)) }}</span>
          </span>
        </button>
      </nav>
      <Sidebar v-if="snapshot && !setup" :class="{ open: app.drawer === 'peers' }" />
      <div v-if="app.drawer === 'peers'" class="scrim" @click="app.drawer = null"></div>
      <main class="view">
        <p v-if="!snapshot || !wizardLoaded" class="muted loading">{{ t("app.loading") }}</p>
        <Wizard v-else-if="inWizard" />
        <Welcome v-else-if="firstUse" />
        <Operate v-else-if="app.page === 'operate'" />
        <Conversations v-else-if="app.page === 'conversations'" />
        <Files v-else-if="app.page === 'files'" />
        <Logbook v-else-if="app.page === 'logbook'" />
        <MapView v-else-if="app.page === 'map'" />
        <Broadcasts v-else-if="app.page === 'broadcasts'" />
        <Settings v-else-if="app.page === 'settings'" />
        <Diagnostics v-else />
      </main>
    </div>
  </div>
  <ContextMenu />
  <StationMenu />
  <SendFileDialog />
  <CallConfirm />
  <BroadcastDetail />
  <Tour v-if="snapshot && !setup && !startupError" :go="tourGo" @begin="tourBegin" @end="tourEnd" />
  <TourOffer v-if="snapshot && !setup && !startupError" :setup="setup" />
</template>

<style scoped>
.failed { padding: calc(var(--space) * 3); }
/* A column: the banners come and go, and the body always takes what is left. */
.shell { display: flex; flex-direction: column; height: 100%; }
header {
  display: flex; align-items: center; gap: calc(var(--space) * 2); min-height: 46px; flex: none;
  padding: 0 0 0 calc(var(--space) * 2); background: var(--surface); border-bottom: 1px solid var(--border);
  user-select: none; -webkit-user-select: none;
  app-region: drag;
}
header > * { flex: none; }
/* With the whole header a native drag region, every control in it must opt out or it stops taking clicks. */
header button, header input, header label, header select, header a { app-region: no-drag; }
header > .grow { flex: 1; align-self: stretch; }
header > .state { flex: 0 1 auto; min-width: 0; }
.utc { margin-right: var(--space); }
.brand { display: flex; align-items: center; gap: var(--space); font-weight: 650; }
.mark { display: block; -webkit-user-drag: none; }
.alpha { color: var(--warning); border: 1px solid currentColor; border-radius: 999px; padding: 0 8px; }
.station-pill {
  display: inline-flex; align-items: center; gap: 10px; min-width: 0; height: 34px; padding: 0 12px 0 14px;
  border-radius: 999px; border: 1px solid var(--border); background: var(--raised); color: var(--text); font: inherit;
}
.station-pill:disabled { opacity: 1; cursor: default; }
.station-pill .divider { width: 1px; align-self: stretch; margin: 8px 0; background: var(--border-strong); }
/* The dial frequency at the top, in the theme's own accent (owner, 1 Dec): the
   colour each theme is built around, checked readable on the pill in every
   theme (themes/contrast.ts), larger, with a soft glow of the same colour. */
.pill-freq {
  font-size: calc(19px * var(--font-scale)); color: var(--accent); letter-spacing: 1.5px;
  text-shadow: 0 0 10px color-mix(in srgb, var(--accent) 45%, transparent);
}
.station-pill .chips { display: inline-flex; gap: 4px; }
.station-pill .chip { padding: 0 7px; border-radius: 999px; border: 1px solid var(--border-strong); color: var(--text-2); line-height: 1.5; white-space: nowrap; }
.chevron { color: var(--text-2); }
.state .pill { display: inline-flex; align-items: center; gap: 6px; }
.state .pill .dot { flex: none; width: 7px; height: 7px; border-radius: 50%; background: currentColor; }
.station-mode { display: inline-flex; align-items: center; gap: var(--space); }
.mode-word { font-weight: 600; color: var(--success); }
.mode-word.rx { color: var(--warning); }
.toggle-sidebar { display: none; position: relative; }
.toggle-badge { position: static; margin-left: 4px; }
.scrim { display: none; }
.state {
  display: flex; align-items: center; gap: var(--space); min-width: 0; cursor: default;
  padding: 3px 12px 3px 10px; border-radius: 999px; border: 1px solid var(--border); background: var(--surface);
}
/* The canvas's tinted capsule: "● Modem ready · Simulator". */
.state[data-tone="ok"] { background: color-mix(in srgb, var(--success) 12%, var(--surface)); border-color: color-mix(in srgb, var(--success) 35%, var(--border)); }
.state[data-tone="warn"] { background: color-mix(in srgb, var(--warning) 12%, var(--surface)); border-color: color-mix(in srgb, var(--warning) 35%, var(--border)); }
.state[data-tone="danger"] { background: color-mix(in srgb, var(--danger) 12%, var(--surface)); border-color: color-mix(in srgb, var(--danger) 35%, var(--border)); }
.state .pill { border: 0; padding: 0; }
.beacon-in { display: inline-flex; align-items: center; gap: 6px; color: var(--text-2); white-space: nowrap; }
.beacon-in b { color: var(--text); font-weight: 600; }
.beacon-in svg { width: 16px; height: 16px; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; }
.away-badge { min-height: 0; padding: 2px 10px; border-radius: 999px; border-color: var(--warning); color: var(--warning); white-space: nowrap; }
.detail { min-width: 0; max-width: 36ch; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.banner {
  flex: none; margin: 0; padding: 6px calc(var(--space) * 2); border-bottom: 1px solid var(--border);
  background: var(--raised); display: flex; gap: var(--space); align-items: center; flex-wrap: wrap;
}
.banner.warn { border-left: 3px solid var(--warning); }
.banner.err { border-left: 3px solid var(--danger); }
.banner.info { border-left: 3px solid var(--accent); }

.body { flex: 1; display: grid; grid-template-columns: minmax(84px, 112px) 260px minmax(0, 1fr); min-height: 0; }
.body.solo { grid-template-columns: minmax(84px, 112px) minmax(0, 1fr); }
.rail { display: flex; flex-direction: column; gap: 6px; padding: var(--space) 6px; border-right: 1px solid var(--border); background: var(--surface); }
.rail button {
  display: grid; justify-items: center; gap: 3px; padding: 9px 2px; font-size: calc(11px * var(--font-scale));
  border-color: transparent; background: transparent; color: var(--text-2); border-radius: 12px;
  overflow-wrap: anywhere; hyphens: auto; text-align: center;
}
.rail svg {
  width: 20px; height: 20px; fill: none; stroke: currentColor;
  stroke-width: 1.7; stroke-linecap: round; stroke-linejoin: round;
}
.rail button:hover { color: var(--text); }
.rail button.selected { background: var(--raised); color: var(--accent); }
.rail button { position: relative; }
.rail button[data-rail="diagnostics"] { margin-top: auto; }
/* Without Diagnostics (a release out of beta), Settings goes to the foot alone. */
.rail button[data-rail="logbook"] + button[data-rail="settings"] { margin-top: auto; }
.rail-badge {
  position: absolute; top: 4px; right: 8px; min-width: 18px; padding: 0 5px; border-radius: 999px;
  background: var(--accent); color: var(--accent-text); font-size: calc(10px * var(--font-scale)); line-height: 18px; text-align: center;
  animation: mc-badge-pop 260ms ease-out;
}
.view { min-height: 0; min-width: 0; overflow: hidden; }
.loading { padding: calc(var(--space) * 3); }
@media (max-width: 1279px) {
  .station-pill .chips { display: none; }
}
@media (max-width: 1099px) {
  /* 150 % zoom on a 1366 px screen is 911 px: the window controls must still show (Task 13). */
  .detail, .alpha, .utc { display: none; }
  header { gap: var(--space); }
}
/* Up to 960 px the sidebar is a drawer (Sidebar.vue): the grid loses its column. */
@media (max-width: 960px) {
  .body, .body.solo { grid-template-columns: minmax(84px, 112px) minmax(0, 1fr); }
  .toggle-sidebar { display: inline-block; }
  .scrim { display: block; position: fixed; inset: 0; background: var(--scrim); z-index: 20; }
}
@media (max-width: 900px) {
  .body, .body.solo { grid-template-columns: minmax(64px, 84px) minmax(0, 1fr); }
  .rail button { font-size: calc(9px * var(--font-scale)); }
  .alpha, .utc { display: none; }
  /* The strip right below shows the frequency: the pill keeps the callsign only. */
  .station-pill .divider, .pill-freq, .beacon-in { display: none; }
}
/* Zoomed to 200 % (about 680 px): the Answering-calls word goes, its switch stays (Task 13: the window controls stay in view). */
@media (max-width: 760px) {
  .mode-word { display: none; }
}
</style>
