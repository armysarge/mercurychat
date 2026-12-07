<script setup lang="ts">
// On air (owner, 1 Dec): what this station sent and heard this run, newest
// first, under the spectrum in Operate. The strip above the list is what the
// modem reports now. Rows come from onAirLog.ts: only what the core reports,
// never Mercury's own ARQ frames, which the app does not see.
import { computed, onUnmounted, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { AIR_FILTERS, type AirFilter, type AirRow, filterRows, pttText, snrText } from "../onAirLog";
import { modemState, onAirLog, session, snapshot, txWait } from "../store";
import { nowCell } from "../channelWait";
import IgnoreBusy from "./IgnoreBusy.vue";
import { formatSize } from "../transfers";

const { t } = useI18n();

const filter = ref<AirFilter>("all");

// Paused: the rows on screen stay put (their state still updates); new ones wait.
const frozen = ref<Set<string> | null>(null);
const paused = computed(() => frozen.value !== null);
function togglePause() {
  frozen.value = frozen.value ? null : new Set(onAirLog.rows.map((r) => r.key));
}
const shownAll = computed(() => (frozen.value ? onAirLog.rows.filter((r) => frozen.value!.has(r.key)) : onAirLog.rows));
const waiting = computed(() => onAirLog.rows.length - shownAll.value.length);
const rows = computed(() => filterRows(shownAll.value, filter.value));

// A clock for the "transmitting for N s" line, running only while PTT is on.
const now = ref(Date.now());
let tick: ReturnType<typeof setInterval> | undefined;
watch(
  () => onAirLog.pttSince,
  (on) => {
    clearInterval(tick);
    tick = undefined;
    now.value = Date.now();
    if (on !== null) tick = setInterval(() => (now.value = Date.now()), 500);
  },
  { immediate: true },
);
onUnmounted(() => clearInterval(tick));

const tel = computed(() => snapshot.value?.telemetry ?? null);
const channel = computed(() => snapshot.value?.beacon.channel.type ?? "unknown");
const transmitting = computed(() => onAirLog.pttSince !== null);
/** On the air, a send waiting for a clear channel, the channel busy, a link up, else listening. */
const cell = computed(() =>
  nowCell({
    transmitting: transmitting.value,
    waiting: !!txWait.value,
    channel: channel.value,
    connected: modemState.value === "connected" && !!session.value,
  }),
);
const nowText = computed(() => {
  const w = txWait.value;
  switch (cell.value) {
    case "tx":
      return t("onAir.now.tx", { time: pttText(Math.max(0, now.value - (onAirLog.pttSince ?? now.value))) });
    case "waiting":
      return w ? t("onAir.now.waiting", { what: t(`wait.what.${w.what}`, { peer: w.peer ?? "" }) }) : "";
    case "busy":
      return t("onAir.now.busy");
    case "connected":
      return t("onAir.now.connected", { peer: session.value?.peer ?? "" });
    default:
      return t("onAir.now.listening");
  }
});
const none = computed(() => t("onAir.none"));
const snrNow = computed(() => snrText(tel.value?.snrDb?.value ?? null) || none.value);
const queue = computed(() => {
  const n = tel.value?.queuedBytes;
  if (n === null || n === undefined) return none.value;
  return n === 0 ? t("onAir.queueEmpty") : formatSize(n);
});

const time = (utc: string) => utc.slice(11, 19);
/** A bare bandwidth ("2300") as the header shows it ("BW2300"). */
const modeText = (m: string | null) => (m === null ? none.value : /^\d+$/.test(m) ? `BW${m}` : m);

function detail(r: AirRow): string {
  const callsign = r.peer ?? "";
  if (r.kind === "chat") return t(r.dir === "tx" ? "onAir.detail.chatTo" : "onAir.detail.chatFrom", { peer: callsign, text: r.text ?? "" });
  if (r.kind === "file") return t(r.dir === "tx" ? "onAir.detail.fileTo" : "onAir.detail.fileFrom", { peer: callsign, name: r.text ?? "" });
  if (r.dir === "tx") return r.kind === "broadcast" && r.text ? r.text : t(`onAir.detail.sent.${r.kind}`);
  if (r.kind === "broadcast") return t("onAir.detail.heardBroadcast", { callsign, text: r.text ?? "" });
  return t(`onAir.detail.heard.${r.kind}`, { callsign });
}

function result(r: AirRow): string {
  if (r.kind === "chat") return t(`transcript.status.${r.status}`);
  if (r.kind === "file") return r.progress !== null ? `${t(`files.state.${r.status}`)} ${r.progress}%` : t(`files.state.${r.status}`);
  if (r.dir === "rx") return snrText(r.snrDb) || none.value;
  const status = t(`onAir.status.${r.status}`);
  return r.pttMs !== null ? t("onAir.withPtt", { status, time: pttText(r.pttMs) }) : status;
}
</script>

<template>
  <section class="card on-air" aria-labelledby="on-air-title">
    <div class="head">
      <h2 id="on-air-title">{{ t("onAir.title") }}</h2>
      <span class="muted small">{{ t("onAir.hint") }}</span>
      <span class="grow"></span>
      <div class="filters" role="group" :aria-label="t('onAir.filterAria')">
        <button v-for="f in AIR_FILTERS" :key="f" type="button" class="seg" :data-filter="f" :aria-pressed="filter === f" @click="filter = f">{{ t(`onAir.filter.${f}`) }}</button>
      </div>
      <button type="button" class="quiet small pause" :aria-pressed="paused" @click="togglePause">
        {{ paused ? t("onAir.resume", { n: waiting }, waiting) : t("onAir.pause") }}
      </button>
    </div>

    <dl class="live">
      <div :class="['cell', 'now', cell]">
        <dt>{{ t("onAir.live.now") }}</dt>
        <dd><span class="dot" aria-hidden="true"></span>{{ nowText }}</dd>
      </div>
      <div class="cell">
        <dt>{{ t("onAir.live.modes") }}</dt>
        <dd class="mono">{{ tel?.txMode ?? none }} / {{ tel?.rxMode ?? none }}</dd>
      </div>
      <div class="cell">
        <dt>{{ t("onAir.live.snr") }}</dt>
        <dd class="mono">{{ snrNow }}</dd>
      </div>
      <div :class="['cell', 'channel', channel]">
        <dt>{{ t("onAir.live.channel") }}</dt>
        <!-- Ignore busy sits by the channel it overrides (wait-for-clear design). -->
        <dd><span class="state">{{ t(`onAir.channel.${channel}`) }}</span><IgnoreBusy /></dd>
      </div>
      <div class="cell">
        <dt>{{ t("onAir.live.queue") }}</dt>
        <dd class="mono">{{ queue }}</dd>
      </div>
    </dl>

    <div class="list">
      <table v-if="rows.length" class="air-table">
        <thead>
          <tr>
            <th scope="col">{{ t("onAir.col.time") }}</th>
            <th scope="col">{{ t("onAir.col.dir") }}</th>
            <th scope="col">{{ t("onAir.col.what") }}</th>
            <th scope="col">{{ t("onAir.col.detail") }}</th>
            <th scope="col">{{ t("onAir.col.mode") }}</th>
            <th scope="col" class="num">{{ t("onAir.col.result") }}</th>
          </tr>
        </thead>
        <TransitionGroup tag="tbody" name="air-row">
          <tr v-for="r in rows" :key="r.key" :data-dir="r.dir" :data-kind="r.kind">
            <td class="mono muted when">{{ time(r.atUtc) }}</td>
            <td><span :class="['dir', r.dir, { live: r.dir === 'tx' && r.status === 'sending' && transmitting }]">{{ t(`onAir.dir.${r.dir}`) }}</span></td>
            <td><span :class="['kind', r.kind]">{{ t(`onAir.kind.${r.kind}`) }}</span></td>
            <td class="detail">
              <span class="text" :title="detail(r)">{{ detail(r) }}</span>
              <span v-if="r.progress !== null" class="bar" aria-hidden="true"><span :style="{ width: `${r.progress}%` }"></span></span>
            </td>
            <td class="mono muted">{{ modeText(r.mode) }}</td>
            <td class="mono num result">{{ result(r) }}</td>
          </tr>
        </TransitionGroup>
      </table>
      <p v-else class="muted small empty">{{ filter === "all" ? t("onAir.empty") : t("onAir.emptyFiltered") }}</p>
    </div>

    <p class="muted small foot">{{ t("onAir.foot") }}</p>
  </section>
</template>

<style scoped>
.on-air { display: grid; padding: 0; overflow: hidden; }
.head { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space) calc(var(--space) * 1.25); padding: calc(var(--space) * 1.25) calc(var(--space) * 2); border-bottom: 1px solid var(--border); }
.head h2 { margin: 0; font-size: calc(15px * var(--font-scale)); }
.filters { display: flex; gap: 2px; padding: 3px; border: 1px solid var(--border); border-radius: 10px; background: var(--surface); }
.seg { min-height: 0; padding: 3px 10px; border: 0; border-radius: 7px; background: transparent; color: var(--text-2); font-size: calc(12px * var(--font-scale)); }
.seg:hover:not([aria-pressed="true"]) { background: var(--raised); color: var(--text); }
.seg[aria-pressed="true"] { background: var(--accent); color: var(--accent-text); }
.pause[aria-pressed="true"] { color: var(--accent); }

/* What the modem reports now. */
.live { display: flex; flex-wrap: wrap; gap: 1px; margin: 0; background: var(--border); border-bottom: 1px solid var(--border); }
.cell { flex: 1 1 140px; padding: var(--space) calc(var(--space) * 2); background: var(--surface); min-width: 0; }
.cell dt { font-size: calc(11px * var(--font-scale)); font-weight: 700; letter-spacing: 0.8px; text-transform: uppercase; color: var(--text-2); }
.cell dd { margin: 2px 0 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.now dd { display: flex; align-items: center; gap: 6px; font-weight: 600; color: var(--success); }
.now .dot { flex: none; width: 8px; height: 8px; border-radius: 50%; background: currentColor; }
.now.tx dd { color: var(--danger); }
.now.tx .dot { animation: air-pulse 1.1s ease-in-out infinite; }
.now.busy dd, .now.waiting dd { color: var(--warning); }
/* What waits is read in full: the cell wraps rather than cut it off. */
.now.waiting dd { white-space: normal; }
.channel dd { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 8px; white-space: normal; }
.channel.clear .state { color: var(--success); }
.channel.busy .state { color: var(--warning); }
.channel.off .state { color: var(--text-2); }

.list { max-height: 340px; overflow: auto; }
.air-table { width: 100%; border-collapse: collapse; font-size: calc(13px * var(--font-scale)); }
.air-table th {
  position: sticky; top: 0; z-index: 1; background: var(--surface);
  text-align: left; padding: 8px 10px; border-bottom: 1px solid var(--border);
  color: var(--text-2); font-size: calc(11px * var(--font-scale)); font-weight: 700; letter-spacing: 0.8px; text-transform: uppercase; white-space: nowrap;
}
.air-table th:first-child, .air-table td:first-child { padding-left: calc(var(--space) * 2); }
.air-table th:last-child, .air-table td:last-child { padding-right: calc(var(--space) * 2); }
.air-table td { padding: 7px 10px; border-bottom: 1px solid var(--raised); vertical-align: middle; }
.air-table tbody tr:hover { background: var(--raised); }
.air-table .num { text-align: right; }
.when, .result { white-space: nowrap; }
.detail { min-width: 0; max-width: 0; width: 100%; }
.detail .text { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.bar { display: block; margin-top: 4px; max-width: 260px; height: 4px; border-radius: 2px; background: var(--canvas); overflow: hidden; }
.bar span { display: block; height: 100%; background: var(--success); transition: width 300ms ease; }

.dir { display: inline-block; min-width: 28px; text-align: center; padding: 1px 6px; border-radius: 6px; font-size: calc(11px * var(--font-scale)); font-weight: 700; }
.dir.tx { color: var(--danger); background: color-mix(in srgb, var(--danger) 16%, transparent); }
.dir.rx { color: var(--success); background: color-mix(in srgb, var(--success) 16%, transparent); }
.dir.live { animation: air-pulse 1.1s ease-in-out infinite; }
.kind { display: inline-block; padding: 1px 8px; border: 1px solid currentColor; border-radius: 999px; font-size: calc(12px * var(--font-scale)); white-space: nowrap; }
.kind.cq { color: var(--badge-cq); }
.kind.beacon { color: var(--badge-beacon); }
.kind.broadcast { color: var(--badge-session); }
.kind.qsy { color: var(--warning); }
.kind.chat { color: var(--accent); }
.kind.file { color: var(--success); }

.empty { margin: 0; padding: calc(var(--space) * 3) calc(var(--space) * 2); text-align: center; }
.foot { margin: 0; padding: var(--space) calc(var(--space) * 2); border-top: 1px solid var(--border); }

.air-row-enter-active { animation: mc-rise 220ms ease-out; }
@keyframes air-pulse { 0%, 100% { opacity: 1; } 50% { opacity: 0.35; } }
</style>
