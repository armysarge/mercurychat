<script setup lang="ts">
// The station strip across the top of every page (owner direction, 16 Nov):
//  1. Station: the radio's frequency in seven-segment digits, read-only from
//     telemetry with its age (dashes when there is none, never 0), band, mode,
//     bandwidth and the station switcher. M3b makes it the rig's tuning
//     control: tunable digits, band and mode menus and the frequency list,
//     with a "Rig" panel for the rest (RigPopover.vue).
//  2. Actions: Call CQ, Beacon now, Tune (refusals inline), and the beacon
//     countdown or why it is held; the PTT chips and the next scheduled QSY. Call / Disconnect / Abort stay in the
//     conversation header, which is always on screen (docs/04 §7), so a
//     collapsed strip never hides them.
// The spectrum is on the station home, not here (owner, 30 Nov). The panel
// closes on a click anywhere outside it (owner, 30 Nov), on Escape and from
// the header's station pill. One row no taller than 80 px (owner, 20 Nov).
import { away, setAway } from "../chatExtrasState";
import { computed, onMounted, onUnmounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import type { BroadcastOutcome } from "../bindings/BroadcastOutcome";
import {
  activeProfile, app, discovery, discoveryError, gapLeftFor, gapTitle, inSession, modemState, selectProfile, sendBeaconNow, sendCq,
  snapshot, txWait,
} from "../store";
import type { FrequencyEntry } from "../bindings/FrequencyEntry";
import { stripOpen } from "../stripState";
import {
  addFrequencyRequest, currentBand, refusalText, rigRefusal, rigSet, rigUi, rigUp, rigView, setTune, shownBandwidth, shownFreq, shownMode, tuneToEntry, tuneView,
} from "../rig";
import { countdown } from "./countdown";
import type { WaitKind } from "../bindings/WaitKind";
import WaitNotice from "./WaitNotice.vue";
import GapTime from "./GapTime.vue";
import FreqDigits from "./FreqDigits.vue";
import Popover from "./Popover.vue";
import RigPopover from "./RigPopover.vue";
import { settingsTabRequest } from "../builtin";
import { summaryLine } from "../errorText";

const { t } = useI18n();
const props = defineProps<{ now: number }>();

const open = stripOpen;

// The built-in modem's own state (M5): a sound card to choose, starting, stopped.
const builtinDetail = computed(() => snapshot.value?.builtinDetail ?? null);
function openAudio() {
  settingsTabRequest.value = "audio";
  app.page = "settings";
}
const beacon = computed(() => snapshot.value?.beacon ?? null);
const idle = computed(() => modemState.value === "ready" || modemState.value === "listening");
// The frequency's age is in its tooltip (FreqDigits), not beside it (owner, 24 Nov).
const bandwidth = shownBandwidth;
const mode = shownMode;

// ---- the rig (M3b)
const rigConfigured = computed(() => !!rigView.value && rigView.value.link.type !== "unconfigured");
const freqRefusal = computed(() => refusalText(rigRefusal("frequency")));
const modeRefusal = computed(() => refusalText(rigRefusal("mode")));
const bandName = computed(() => currentBand.value ?? t("strip.noBand"));
const bandEntries = computed(() => rigUi.entries.filter((e) => e.band === currentBand.value));
const entryLabel = (e: FrequencyEntry) => t("strip.entry", { name: e.name, mhz: (e.freqHz / 1e6).toFixed(3) });
const bandBtn = ref<HTMLElement | null>(null);
const bandOpen = ref(false);
const modeBtn = ref<HTMLElement | null>(null);
const modeOpen = ref(false);
const moreBtn = ref<HTMLElement | null>(null);
const moreOpen = ref(false);
function pickEntry(id: string) {
  bandOpen.value = false;
  void tuneToEntry(id);
}
function pickMode(m: string) {
  modeOpen.value = false;
  void rigSet({ type: "mode", mode: m, passbandHz: 0 });
}
/** The list's last option: not a frequency, the way to add one. */
const ADD_FREQ = "__add__";
function onListPick(e: Event) {
  const el = e.target as HTMLSelectElement;
  const id = el.value;
  el.value = "";
  if (id === ADD_FREQ) return addFrequency();
  if (id) void tuneToEntry(id);
}
/** Nothing is tuned: Settings → Rig opens at the frequency list's form. */
function addFrequency() {
  open.value = false;
  addFrequencyRequest.value = true;
  settingsTabRequest.value = "rig";
  app.page = "settings";
}
const tuneFreq = (hz: number) => void rigSet({ type: "frequency", hz });

// Tune: a confirmation the first time in a run (kept in memory only).
const tuneBtn = ref<HTMLElement | null>(null);
const confirmOpen = ref(false);
/** Every kind: open, this panel covers the banner that shows what waits. */
const ALL_WAITS: WaitKind[] = ["call", "cq", "beacon", "message", "qsy", "tune"];
/** Tune is waiting for a clear channel (wait-for-clear design): the button cancels it. */
const tuneWaiting = computed(() => txWait.value?.what === "tune");
const tuneRefusal = computed(() => {
  const tv = tuneView.value;
  if (tv?.active || tuneWaiting.value) return "";
  if (tv?.supported === false) return t("strip.tuneNoSupport");
  if (!tv || tv.supported === null) return t("strip.tuneUnknown");
  return refusalText(rigRefusal("tune"));
});
const tuneLeft = computed(() => {
  const tv = tuneView.value;
  return tv?.active && tv.endsUtc ? countdown(tv.endsUtc, props.now).slice(3) : "";
});
const tuneLabel = computed(() => {
  if (tuneView.value?.active) return t("strip.tuneStop", { time: tuneLeft.value });
  // How long it has waited is in the line under the buttons: the label stays short.
  if (tuneWaiting.value) return t("strip.tuneWaiting");
  return t("strip.tune");
});
function onTune() {
  // Tune off stops it, and cancels it while it waits for the channel.
  if (tuneView.value?.active || tuneWaiting.value) return void setTune(false);
  if (!rigUi.tuneConfirmed) {
    confirmOpen.value = true;
    return;
  }
  void setTune(true);
}
function confirmTune() {
  rigUi.tuneConfirmed = true;
  confirmOpen.value = false;
  void setTune(true);
}
const nextQsy = computed(() => snapshot.value?.scheduleNext ?? null);
const fault = computed(() => rigView.value?.fault ?? null);
/** Something the operator must see even with the panel closed. */
// The red banner under the header already says why the modem is faulted; saying it again here
// put the same line on screen two or three times (owner, 2 Dec).
const stoppedShown = computed(() => builtinDetail.value?.kind === "mercuryStopped" && modemState.value !== "faulted");
const alerting = computed(
  () => builtinDetail.value?.kind === "chooseSoundCard" || stoppedShown.value || !!fault.value || !!rigUi.error,
);
const checkOff = computed(() => !!rigView.value?.pttCheckOff);
const next = computed(() => (beacon.value?.active && beacon.value.nextDueUtc ? countdown(beacon.value.nextDueUtc, props.now) : null));

/** A CQ or beacon outcome in words: "transmitted", never "delivered" (DSC-02). */
function outcomeText(o: BroadcastOutcome | undefined): string {
  if (!o) return "";
  // The core's reason already starts "not sent: "; the key adds those words in the UI's language.
  if (o.type === "refused") return t("strip.outcome.refused", { reason: o.reason.replace(/^not sent: /, "") });
  if (o.type === "notConfirmed") return t(o.reason ? `broadcast.notConfirmed.${o.reason}` : "strip.outcome.notConfirmed");
  return t(`strip.outcome.${o.type}`);
}
const cqLine = computed(() => discoveryError.cq || outcomeText(discovery.outcome.cq));
const beaconLine = computed(() => outcomeText(discovery.outcome.beacon));
const tone = (o: BroadcastOutcome | undefined) => (o?.type === "transmitted" ? "ok" : o?.type === "submitted" ? "muted" : "warn");

// A click outside the panel closes it. Its own menus (teleported popovers)
// and the header's station pill (which toggles it itself) are not outside.
const panel = ref<HTMLElement | null>(null);
function onAway(e: MouseEvent) {
  if (!open.value) return;
  const el = e.target as Element | null;
  if (!el || panel.value?.contains(el) || el.closest(".popover, .station-pill")) return;
  open.value = false;
}
onMounted(() => document.addEventListener("mousedown", onAway, true));
onUnmounted(() => document.removeEventListener("mousedown", onAway, true));
</script>

<template>
  <div class="strip-host">
  <!-- The station panel (owner, 23 Nov: no permanent bar): it drops from the header's station pill, which opens and closes it. -->
  <section v-show="open" id="station-panel" ref="panel" class="strip" :aria-label="t('strip.aria')">
    <div class="groups">
      <div class="group station">
        <div class="freq">
          <FreqDigits :hz="shownFreq?.hz ?? null" :age-ms="shownFreq?.ageMs ?? null" :editable="rigUp" :refusal="freqRefusal" @tune="tuneFreq" />
        </div>
        <div class="tags small">
          <button v-if="rigUp" ref="bandBtn" class="tag chip-btn band-chip mono" :aria-expanded="bandOpen" :title="t('strip.bandMenu', { band: bandName })" @click="bandOpen = !bandOpen">{{ bandName }}</button>
          <span v-else class="tag mono">{{ bandName }}</span>
          <button v-if="rigUp && rigView?.caps?.modes.length" ref="modeBtn" class="tag chip-btn mode-chip mono" :aria-expanded="modeOpen" :title="modeRefusal || t('strip.modeMenu')" :disabled="!!modeRefusal" @click="modeOpen = !modeOpen">{{ mode ?? t("strip.noMode") }}</button>
          <span v-else class="tag mono">{{ mode ?? t("strip.noMode") }}</span>
          <span class="tag mono">{{ bandwidth }}</span>
          <select v-if="rigConfigured" class="freq-list small" value="" :aria-label="t('strip.freqList')" :title="freqRefusal || t('strip.freqList')" @change="onListPick">
            <option value="">{{ t("strip.freqListPick") }}</option>
            <!-- While the rig cannot be tuned only the frequencies are off: adding one still works. -->
            <option v-for="e in rigUi.entries" :key="e.id" :value="e.id" :disabled="!!freqRefusal">{{ entryLabel(e) }}</option>
            <option :value="ADD_FREQ" class="add-freq">{{ t("strip.freqListAdd") }}</option>
          </select>
          <select class="profile-switch small" :value="activeProfile?.id ?? ''" :aria-label="t('strip.profile')" :disabled="inSession" @change="selectProfile(($event.target as HTMLSelectElement).value)">
            <option v-for="p in snapshot?.profiles ?? []" :key="p.id" :value="p.id">{{ p.callsign }}</option>
          </select>
        </div>
      </div>

      <div class="group actions">
        <div class="buttons">
          <!-- While a gap runs its time takes the label's place: a longer button would push Tune off the row at 768 px (send gaps). -->
          <button class="cq small" :disabled="!activeProfile || !idle || !!discovery.onAir || !!txWait || !!gapLeftFor('cq')" :title="gapTitle('cq') || t('strip.idleOnly')" :aria-label="gapLeftFor('cq') ? t('strip.gapLabel', { label: t('strip.cq'), time: gapLeftFor('cq') }) : undefined" @click="sendCq"><span :class="{ covered: !!gapLeftFor('cq') }">{{ t("strip.cq") }}</span><GapTime kind="cq" cover /></button>
          <button class="beacon-now small" :disabled="!activeProfile || !idle || !!discovery.onAir || !!txWait || !!gapLeftFor('beacon')" :title="gapTitle('beacon') || t('strip.idleOnly')" :aria-label="gapLeftFor('beacon') ? t('strip.gapLabel', { label: t('strip.beaconNow'), time: gapLeftFor('beacon') }) : undefined" @click="sendBeaconNow"><span :class="{ covered: !!gapLeftFor('beacon') }">{{ t("strip.beaconNow") }}</span><GapTime kind="beacon" cover /></button>
          <button v-if="activeProfile" ref="tuneBtn" :class="['tune', 'small', { danger: tuneView?.active }]" :disabled="!!tuneRefusal" :title="tuneRefusal || (tuneWaiting ? t('strip.tuneWaitingTitle') : t('strip.tuneTitle'))" @click="onTune">{{ tuneLabel }}</button>
          <!-- "I'm away" (chat extras): an incoming link hears the away message; answering is unchanged. -->
          <button v-if="activeProfile" class="away-toggle small" :aria-pressed="away.on" :title="t('extras.away.toggleTitle')" @click="setAway(!away.on)">{{ t(away.on ? "extras.away.back" : "extras.away.go") }}</button>
          <button v-if="rigConfigured" ref="moreBtn" class="rig-more small" :aria-expanded="moreOpen" :title="t('strip.rigMore')" @click="moreOpen = !moreOpen">{{ t("strip.rig") }}</button>
          <span v-if="next" class="mono small next-beacon">{{ t("strip.nextBeacon", { time: next }) }}</span>
          <span v-else-if="beacon?.active && beacon.suppressed" class="warn small next-beacon line" :title="t('beacon.suppressed', { reason: beacon.suppressed })">{{ t("beacon.suppressed", { reason: beacon.suppressed }) }}</span>
          <span v-else class="muted small next-beacon">{{ t("beacon.off") }}</span>
        </div>
        <div class="status small">
          <WaitNotice compact class="strip-wait" :kinds="ALL_WAITS" />
          <button v-if="builtinDetail?.kind === 'chooseSoundCard'" type="button" class="builtin-note link warn line" @click="openAudio">{{ t("strip.chooseSoundCard") }}</button>
          <span v-else-if="builtinDetail?.kind === 'startingMercury'" class="builtin-note muted line" role="status">{{ t("strip.startingMercury") }}</span>
          <span v-else-if="stoppedShown && builtinDetail?.kind === 'mercuryStopped'" class="builtin-note err line" role="alert" :title="builtinDetail.reason">{{ t("strip.mercuryStopped", { reason: summaryLine(builtinDetail.reason) }) }}</span>
          <span v-if="fault" class="chip ptt-fault" role="alert" :title="t('strip.pttFaultTitle')">{{ t("strip.pttFault") }}</span>
          <span v-if="checkOff" class="chip ptt-check-off" :title="t('strip.pttCheckOffTitle')">{{ t("strip.pttCheckOff") }}</span>
          <span v-if="snapshot?.encryption.on" class="chip in-clear warn" :title="t('encryption.link.allInClear')">{{ t("encryption.link.inClear") }}</span>
          <span v-if="activeProfile && !idle" class="muted idle-only line" :title="t('strip.idleOnly')">{{ t("strip.idleOnly") }}</span>
          <span v-if="rigUi.error" class="warn rig-error line" role="alert" :title="rigUi.error">{{ rigUi.error }}</span>
          <span v-if="nextQsy" class="mono muted next-qsy line" :title="t('strip.nextQsy', { time: nextQsy.atUtc, name: nextQsy.entryName })">{{ t("strip.nextQsy", { time: nextQsy.atUtc, name: nextQsy.entryName }) }}</span>
          <span v-if="cqLine" :class="['cq-outcome', 'line', discoveryError.cq ? 'warn' : tone(discovery.outcome.cq)]" role="status" :title="t('strip.cqOutcome', { what: cqLine })">{{ t("strip.cqOutcome", { what: cqLine }) }}</span>
          <span v-if="beaconLine" :class="['beacon-outcome', 'line', tone(discovery.outcome.beacon)]" role="status" :title="t('strip.beaconOutcome', { what: beaconLine })">{{ t("strip.beaconOutcome", { what: beaconLine }) }}</span>
          <span v-if="discoveryError.beacon" class="warn beacon-error line" role="alert" :title="discoveryError.beacon">{{ discoveryError.beacon }}</span>
        </div>
      </div>
    </div>
    <Popover :open="bandOpen" :anchor="bandBtn" :label="t('strip.bandMenu', { band: bandName })" @close="bandOpen = false">
      <button v-for="e in bandEntries" :key="e.id" class="quiet small menu-item" :disabled="!!freqRefusal" :title="freqRefusal" @click="pickEntry(e.id)">{{ entryLabel(e) }}</button>
      <p v-if="!bandEntries.length" class="muted menu-empty">{{ t("strip.bandEmpty") }}</p>
    </Popover>
    <Popover :open="modeOpen" :anchor="modeBtn" :label="t('strip.modeMenu')" @close="modeOpen = false">
      <button v-for="m in rigView?.caps?.modes ?? []" :key="m" :class="['quiet', 'small', 'menu-item', 'mono', { current: m === mode }]" @click="pickMode(m)">{{ m }}</button>
    </Popover>
    <Popover :open="confirmOpen" :anchor="tuneBtn" :label="t('strip.tune')" @close="confirmOpen = false">
      <p class="menu-empty">{{ t("strip.tuneConfirm") }}</p>
      <div class="confirm-buttons">
        <button class="danger small tune-confirm" @click="confirmTune">{{ t("strip.tuneConfirmYes") }}</button>
        <button class="quiet small" @click="confirmOpen = false">{{ t("strip.cancel") }}</button>
      </div>
    </Popover>
    <RigPopover :open="moreOpen" :anchor="moreBtn" @close="moreOpen = false" />
    <button class="collapse quiet small" :title="t('strip.collapse')" @click="open = false">
      <span aria-hidden="true">▴</span><span class="sr-only">{{ t("strip.collapse") }}</span>
    </button>
  </section>
  <!-- With the panel closed, what needs the operator's eye still shows: a sound card to choose, Mercury stopped, a PTT fault, a refused rig command. -->
  <p v-if="!open && alerting" class="strip-alerts small">
    <button v-if="builtinDetail?.kind === 'chooseSoundCard'" type="button" class="link warn alert-sound-card" @click="openAudio">{{ t("strip.chooseSoundCard") }}</button>
    <span v-else-if="stoppedShown && builtinDetail?.kind === 'mercuryStopped'" class="err line alert-mercury-stopped" role="alert" :title="builtinDetail.reason">{{ t("strip.mercuryStopped", { reason: summaryLine(builtinDetail.reason) }) }}</span>
    <span v-if="fault" class="chip ptt-fault alert-ptt-fault" role="alert" :title="t('strip.pttFaultTitle')">{{ t("strip.pttFault") }}</span>
    <span v-if="rigUi.error" class="warn line alert-rig-error" role="alert" :title="rigUi.error">{{ rigUi.error }}</span>
  </p>
  </div>
</template>

<style scoped>
/* A panel over the workspace, never a bar in the layout (owner, 23 Nov): one row,
   never taller than 80 px: station, then actions. Long status text is cut with an ellipsis and shown in full on hover. */
.strip-host { position: relative; flex: none; z-index: 25; }
.strip {
  position: absolute; top: 0; left: calc(var(--space) * 2); right: calc(var(--space) * 2);
  display: flex; align-items: center; gap: var(--space);
  box-sizing: border-box; height: 80px; max-height: 80px; overflow: hidden;
  padding: 6px var(--space) 6px calc(var(--space) * 2);
  background: var(--surface); border: 1px solid var(--border); border-top: 0;
  border-radius: 0 0 12px 12px; box-shadow: 0 10px 24px var(--shadow);
  /* Drops down as it opens (owner, 1 Dec): it runs each time v-show shows it. */
  animation: mc-drop 180ms ease-out;
}
.strip-alerts {
  display: flex; flex-wrap: wrap; align-items: center; gap: 6px 12px; margin: 0;
  padding: 4px calc(var(--space) * 2); background: var(--raised); border-bottom: 1px solid var(--border);
}
.link { min-height: 0; padding: 0; border: 0; background: transparent; font: inherit; color: var(--warning); }
.groups { flex: 1; min-width: 0; height: 100%; display: flex; align-items: center; gap: calc(var(--space) * 2); }
.group { display: flex; flex-direction: column; justify-content: center; gap: 6px; min-width: 0; height: 100%; }
.group + .group { border-left: 1px solid var(--border); padding-left: calc(var(--space) * 2); }
.station { flex: none; }
.actions { flex: 1 1 auto; }
.freq { display: flex; align-items: baseline; gap: var(--space); line-height: 1; }
.big { font-size: calc(30px * var(--font-scale)); line-height: 1; }
.tags { display: flex; gap: 4px; align-items: center; flex-wrap: nowrap; }
.tag { padding: 1px 8px; border-radius: 999px; border: 1px solid var(--border-strong); color: var(--text-2); line-height: 1.5; white-space: nowrap; }
.profile-switch { max-width: 140px; padding: 0 4px; height: 24px; }
.buttons { display: flex; align-items: center; gap: 6px; min-width: 0; }
/* A gap's time over the label (GapTime cover): the button keeps its width. */
.cq, .beacon-now { position: relative; }
.covered { visibility: hidden; }
.next-beacon { margin-left: 6px; white-space: nowrap; }
.status { display: flex; gap: 12px; min-width: 0; height: 1.3em; }
.line { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0; }
.collapse { flex: none; border-color: transparent; padding: 0 8px; }
/* Band and Mode are buttons, sized and drawn as the BW tag beside them (owner, 1 Dec):
   the general button's height, line and colour do not apply. */
button.tag { background: transparent; font: inherit; height: auto; min-height: 0; line-height: 1.5; color: var(--text-2); cursor: pointer; }
button.tag:disabled { cursor: not-allowed; }
.freq-list { max-width: 170px; padding: 0 4px; height: 24px; }
.chip { flex: none; padding: 0 6px; border-radius: 999px; border: 1px solid; white-space: nowrap; font-weight: 600; }
.ptt-fault { color: var(--danger); border-color: var(--danger); }
.ptt-check-off { color: var(--warning); border-color: var(--warning); }
.next-qsy { flex: none; }
.menu-item { text-align: left; justify-content: flex-start; }
.menu-item.current { color: var(--accent); }
.menu-empty { margin: 0; }
.confirm-buttons { display: flex; gap: 8px; justify-content: flex-end; }
</style>
