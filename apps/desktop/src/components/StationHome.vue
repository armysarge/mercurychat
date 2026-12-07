<script setup lang="ts">
// The idle station home (the design canvas, M5 Task 11b), shown in Operate
// while no conversation is open. Owner, 1 Dec: no cards for CQ, broadcasts,
// beacons or the latest broadcasts. Above the spectrum, three buttons (Call CQ
// sends at once; Broadcast and Beacons open a small box for their settings) and
// beside them a card of the station's state (next beacon, channel, the last CQ
// and broadcast), room for more later. Below: the spectrum and the On air log.
// Every control goes through the same commands as the header; nothing here
// transmits by itself.
import { computed, onMounted, onUnmounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import type { BroadcastOutcome } from "../bindings/BroadcastOutcome";
import {
  activeProfile, discovery, discoveryError, gapLeftFor, gapTitle, modemState, sendBeaconNow, sendCq, snapshot, txWait,
} from "../store";
import BeaconControl from "./BeaconControl.vue";
import BroadcastMessage from "./BroadcastMessage.vue";
import { countdown } from "./countdown";
import GapTime from "./GapTime.vue";
import Modal from "./Modal.vue";
import OnAirPanel from "./OnAirPanel.vue";
import Waterfall from "./Waterfall.vue";

const { t } = useI18n();
const now = ref(Date.now());
let clock: ReturnType<typeof setInterval> | undefined;
onMounted(() => (clock = setInterval(() => (now.value = Date.now()), 1000)));
onUnmounted(() => clearInterval(clock));

const idle = computed(() => modemState.value === "ready" || modemState.value === "listening");
/** The switch is on: what these buttons send still goes in the clear. */
const encrypting = computed(() => snapshot.value?.encryption.on ?? false);
/** Mercury is not connected (not started, failed, or being reconnected): nothing can go on the air. */
const modemDown = computed(() => ["unavailable", "attaching", "faulted", "recovering"].includes(modemState.value));
// One send at a time: not while another waits for a clear channel (wait-for-clear design).
const canSend = computed(() => !!activeProfile.value && idle.value && !discovery.onAir && !txWait.value);

/** Which settings box is open. */
const box = ref<"broadcast" | "beacons" | null>(null);

const beacon = computed(() => snapshot.value?.beacon ?? null);
/** The countdown to the next beacon, or why there is none. */
const nextBeacon = computed(() => {
  const b = beacon.value;
  if (b?.active && b.nextDueUtc) return { text: countdown(b.nextDueUtc, now.value), clock: true };
  if (!b?.active) return { text: t("home.beaconsOff"), clock: false };
  return { text: b.suppressed ? t("beacon.suppressed", { reason: b.suppressed }) : t("home.none"), clock: false };
});
const channel = computed(() => beacon.value?.channel.type ?? "unknown");

/** A broadcast's last outcome in words, or a dash before the first. */
function outcomeText(o: BroadcastOutcome | undefined): string {
  if (!o) return t("home.none");
  if (o.type === "refused") return t("strip.outcome.refused", { reason: o.reason.replace(/^not sent: /, "") });
  return t(`onAir.status.${o.type === "submitted" ? "sending" : o.type === "transmitted" ? "sent" : "notConfirmed"}`);
}
const lastCq = computed(() => outcomeText(discovery.outcome.cq));
const lastBroadcast = computed(() => outcomeText(discovery.outcome.message));
const beaconSub = computed(() => (beacon.value?.active ? t("home.beaconsOn") : t("home.beaconsOff")));
</script>

<template>
  <section class="station-home" :aria-label="t('home.aria')">
    <div class="top">
      <div class="actions" role="group" :aria-label="t('home.actionsAria')">
        <button type="button" class="action send-cq" :disabled="!canSend || !!gapLeftFor('cq')" :title="gapTitle('cq') || t('home.cqBody')" @click="sendCq">
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 12v.01M8.5 8.5a5 5 0 0 0 0 7M15.5 8.5a5 5 0 0 1 0 7M5.5 5.5a9 9 0 0 0 0 13M18.5 5.5a9 9 0 0 1 0 13" /></svg>
          <span class="name">{{ t("home.cqTitle") }}<GapTime kind="cq" /></span>
          <span class="sub">{{ discovery.onAir === "cq" ? t("home.onAirNow") : t("home.cqSub") }}</span>
          <span v-if="encrypting" class="sub clear">{{ t("encryption.link.inClear") }}</span>
        </button>
        <button type="button" class="action open-broadcast" aria-haspopup="dialog" :disabled="modemDown" :title="modemDown ? t('home.modemDown') : undefined" @click="box = 'broadcast'">
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 10v4h3l6 4V6L7 10zM16.5 9a4 4 0 0 1 0 6M19 6.5a7.5 7.5 0 0 1 0 11" /></svg>
          <span class="name">{{ t("home.broadcast") }}</span>
          <span class="sub">{{ t("home.broadcastSub") }}</span>
          <span v-if="encrypting" class="sub clear">{{ t("encryption.link.inClear") }}</span>
        </button>
        <button type="button" :class="['action', 'open-beacons', { on: beacon?.active }]" aria-haspopup="dialog" :disabled="modemDown" :title="modemDown ? t('home.modemDown') : undefined" @click="box = 'beacons'">
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3v3M5.6 5.6l2.1 2.1M18.4 5.6l-2.1 2.1M9 21h6M10 21l1-9h2l1 9M8 12h8" /></svg>
          <span class="name">{{ t("beacon.title") }}</span>
          <span class="sub">{{ beaconSub }}</span>
          <span v-if="encrypting" class="sub clear">{{ t("encryption.link.inClear") }}</span>
        </button>
        <p v-if="discoveryError.cq" class="warn small cq-error" role="alert">{{ discoveryError.cq }}</p>
      </div>

      <section class="card station-state" :aria-label="t('home.stateAria')">
        <dl>
          <div class="fact next-beacon">
            <dt>{{ t("beacon.next") }}</dt>
            <dd :class="{ mono: nextBeacon.clock }">{{ nextBeacon.text }}</dd>
          </div>
          <div :class="['fact', 'channel', channel]">
            <dt>{{ t("beacon.channelLabel") }}</dt>
            <dd>{{ t(`onAir.channel.${channel}`) }}</dd>
          </div>
          <div class="fact last-cq">
            <dt>{{ t("home.lastCq") }}</dt>
            <dd>{{ lastCq }}</dd>
          </div>
          <div class="fact last-broadcast">
            <dt>{{ t("home.lastBroadcast") }}</dt>
            <dd>{{ lastBroadcast }}</dd>
          </div>
        </dl>
      </section>
    </div>

    <div class="card spectrum">
      <Waterfall :shown="true" large />
    </div>

    <OnAirPanel />

    <Modal :open="box === 'broadcast'" :title="t('broadcast.title')" @close="box = null">
      <BroadcastMessage @sent="box = null" />
      <p class="muted small">{{ t("broadcast.hint") }}</p>
    </Modal>
    <Modal :open="box === 'beacons'" :title="t('beacon.title')" @close="box = null">
      <BeaconControl :now="now" bare />
      <button type="button" class="beacon-now" :disabled="!canSend || !!gapLeftFor('beacon')" :title="gapTitle('beacon') || undefined" @click="sendBeaconNow">{{ t("home.beaconNow") }}<GapTime kind="beacon" /></button>
    </Modal>
  </section>
</template>

<style scoped>
.station-home {
  flex: 1; min-height: 0; overflow-y: auto; padding: calc(var(--space) * 2);
  display: grid; gap: calc(var(--space) * 1.5); align-content: start;
  grid-template-columns: minmax(0, 1fr);
  /* Each row as tall as its content: a scrolling card (On air) is not squeezed when the page scrolls. */
  grid-auto-rows: max-content;
}
.card { border-radius: 12px; min-width: 0; }

/* The buttons and the station's state, side by side; stacked when narrow. */
.top { display: grid; gap: calc(var(--space) * 1.5); grid-template-columns: minmax(0, 1.4fr) minmax(0, 1fr); align-items: stretch; }
/* The buttons fill the row to the state card's height, so both edges line up (owner, 2 Dec). */
.actions { display: grid; gap: var(--space); grid-template-columns: repeat(3, minmax(0, 1fr)); grid-template-rows: minmax(84px, 1fr); grid-auto-rows: auto; }
.action {
  display: grid; justify-items: center; align-content: center; gap: 2px; min-height: 84px; min-width: 0;
  padding: calc(var(--space) * 1.5); border-radius: 12px; text-align: center;
  border: 1px solid var(--border); background: var(--surface); color: var(--text);
  transition: transform 140ms ease, border-color 140ms ease, box-shadow 140ms ease;
}
.action:hover:not(:disabled) { border-color: var(--accent); transform: translateY(-2px); box-shadow: 0 6px 16px var(--shadow); }
.action svg { width: 24px; height: 24px; margin-bottom: 4px; fill: none; stroke: var(--accent); stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
.action .name { font-weight: 700; }
.action .sub { font-size: calc(12px * var(--font-scale)); color: var(--text-2); max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.action.send-cq { background: var(--accent); border-color: var(--accent); color: var(--accent-text); }
.action.send-cq svg { stroke: currentColor; }
.action.send-cq .sub { color: inherit; }
.action:disabled { cursor: not-allowed; opacity: 0.6; }
.action.send-cq:disabled { background: var(--surface); border-color: var(--border); color: var(--text-2); }
.action.on .sub { color: var(--success); }
.action .sub.clear { color: var(--warning); font-weight: 600; }
.action.send-cq:not(:disabled) .sub.clear { color: inherit; }
.cq-error { margin: 0; grid-column: 1 / -1; }

.station-state { padding: var(--space) calc(var(--space) * 2); display: grid; align-content: center; }
.station-state dl { margin: 0; display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--space) calc(var(--space) * 2); }
.fact { min-width: 0; }
.fact dt { font-size: calc(11px * var(--font-scale)); font-weight: 700; letter-spacing: 0.8px; text-transform: uppercase; color: var(--text-2); }
.fact dd { margin: 2px 0 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.channel.clear dd { color: var(--success); }
.channel.busy dd { color: var(--warning); }
.channel.unknown dd, .channel.off dd { color: var(--text-2); }

.beacon-now { justify-self: start; }
@media (max-width: 1100px) {
  .top { grid-template-columns: minmax(0, 1fr); }
  .station-state dl { grid-template-columns: repeat(auto-fit, minmax(140px, 1fr)); }
}
@media (max-width: 560px) {
  .actions { grid-template-columns: minmax(0, 1fr); }
  .station-home { padding: calc(var(--space) * 1.5); }
}
</style>
