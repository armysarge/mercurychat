<script setup lang="ts">
// Broadcasts (owner, 24 Nov): what went out to everyone from this station
// (CQs, beacons, messages), and the messages other stations broadcast that
// were heard. A broadcast carries no delivery receipt (DSC-02). Any one sent
// can be sent again (owner, 1 Dec): a message with its exact words, a CQ or a
// beacon as a new one, through the same commands and rules as their buttons.
import { computed, ref } from "vue";
import { useI18n } from "vue-i18n";
import InClear from "../components/InClear.vue";
import LatestBroadcasts from "../components/LatestBroadcasts.vue";
import { sentBroadcasts, type SentBroadcast } from "../broadcastList";
import GapTime from "../components/GapTime.vue";
import {
  activeProfile, discovery, discoveryError, gapLeftFor, gapTitle, modemState, sendBeaconNow, sendBroadcastMessage, sendCq, txWait,
} from "../store";

const { t } = useI18n();

/** The activity log is newest first. */
const sent = computed(() => sentBroadcasts(discovery.activity));
const idle = computed(() => modemState.value === "ready" || modemState.value === "listening");
// One send at a time: not while another waits for a clear channel (wait-for-clear design).
const canSend = computed(() => !!activeProfile.value && idle.value && !discovery.onAir && !txWait.value);
/** The kind sent again last: its refusal, if any, shows under the list. */
const resent = ref<SentBroadcast["kind"] | null>(null);
const resendError = computed(() => (resent.value ? discoveryError[resent.value] : ""));
function resend(s: SentBroadcast) {
  resent.value = s.kind;
  if (s.kind === "message") void sendBroadcastMessage(s.text);
  else if (s.kind === "cq") void sendCq();
  else void sendBeaconNow();
}
const hm = (utc: string) => utc.slice(11, 16);
</script>

<template>
  <section class="broadcasts" :aria-label="t('broadcasts.title')">
    <h1>{{ t("broadcasts.title") }}</h1>
    <p class="muted small">{{ t("broadcasts.note") }}</p>
    <InClear />
    <div class="cols">
      <section class="card" aria-labelledby="h-sent">
        <h2 id="h-sent" class="label">{{ t("broadcasts.sent") }}</h2>
        <p v-if="!sent.length" class="muted small empty-sent">{{ t("broadcasts.noneSent") }}</p>
        <ul v-else class="list sent-list">
          <li v-for="(s, i) in sent" :key="i" :data-kind="s.kind">
            <span class="mono small muted">{{ hm(s.utc) }} UTC</span>
            <b class="kind">{{ t(`broadcasts.kind.${s.kind}`) }}</b>
            <span v-if="s.text" class="text">{{ s.text }}</span>
            <button
              class="quiet small resend"
              :disabled="!canSend || !!gapLeftFor(s.kind)"
              :title="gapTitle(s.kind) || (canSend ? t('broadcasts.resendTitle') : t('strip.idleOnly'))"
              @click="resend(s)"
            >{{ t("broadcasts.resend") }}<GapTime :kind="s.kind" /></button>
          </li>
        </ul>
        <p v-if="resendError" class="warn small resend-error" role="alert">{{ resendError }}</p>
      </section>
      <LatestBroadcasts class="card heard-messages" :title="t('broadcasts.heard')" />
    </div>
  </section>
</template>

<style scoped>
.broadcasts { display: grid; gap: calc(var(--space) * 1.5); align-content: start; padding: calc(var(--space) * 2); overflow-y: auto; height: 100%; min-height: 0; }
h1 { margin: 0; font-size: calc(20px * var(--font-scale)); font-weight: 700; }
p { margin: 0; }
.cols { display: grid; grid-template-columns: repeat(auto-fit, minmax(300px, 1fr)); gap: calc(var(--space) * 2); }
.card { display: grid; gap: var(--space); align-content: start; }
.label { margin: 0; font-size: calc(11px * var(--font-scale)); letter-spacing: 0.06em; text-transform: uppercase; color: var(--text-2); }
.list { list-style: none; margin: 0; padding: 0; display: grid; gap: 6px; }
.list li { display: flex; flex-wrap: wrap; align-items: baseline; gap: 4px 10px; padding: 8px 10px; border: 1px solid var(--border); border-radius: 10px; background: var(--surface); }
.text { overflow-wrap: anywhere; flex: 1 1 12ch; }
.resend { margin-left: auto; align-self: center; }
</style>
