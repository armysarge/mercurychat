<script setup lang="ts">
// The idle station home (the design canvas, M5 Task 11b), shown in Operate
// while no conversation is open: the spectrum, the latest broadcasts, and the
// CQ, Broadcast and Beacon cards, with the On air log under the spectrum. The dial and the bands are gone (owner,
// 1 Dec): the station strip tunes the rig. Every control goes through the
// same commands as the strip; nothing here transmits by itself.
import { computed, onMounted, onUnmounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { activeProfile, discovery, discoveryError, modemState, sendCq } from "../store";
import BeaconControl from "./BeaconControl.vue";
import BroadcastMessage from "./BroadcastMessage.vue";
import LatestBroadcasts from "./LatestBroadcasts.vue";
import OnAirPanel from "./OnAirPanel.vue";
import Waterfall from "./Waterfall.vue";

const { t } = useI18n();
const now = ref(Date.now());
let clock: ReturnType<typeof setInterval> | undefined;
onMounted(() => (clock = setInterval(() => (now.value = Date.now()), 1000)));
onUnmounted(() => clearInterval(clock));

const idle = computed(() => modemState.value === "ready" || modemState.value === "listening");
</script>

<template>
  <section class="station-home" :aria-label="t('home.aria')">
    <div class="card spectrum">
      <Waterfall :shown="true" large />
    </div>

    <OnAirPanel class="onair" />

    <LatestBroadcasts class="card latest" :title="t('latest.title')" />

    <div class="card cq-card">
      <span class="label">{{ t("home.cqTitle") }}</span>
      <p class="muted small">{{ t("home.cqBody") }}</p>
      <button class="primary send-cq" :disabled="!activeProfile || !idle || !!discovery.onAir" :title="t('strip.idleOnly')" @click="sendCq">{{ t("home.cqNow") }}</button>
      <p v-if="discoveryError.cq" class="warn small" role="alert">{{ discoveryError.cq }}</p>
    </div>

    <div class="card broadcast-card">
      <span class="label">{{ t("broadcast.title") }}</span>
      <BroadcastMessage />
      <p class="muted small">{{ t("broadcast.hint") }}</p>
    </div>

    <div class="beacon-card">
      <BeaconControl :now="now" />
    </div>
  </section>
</template>

<style scoped>
.station-home {
  flex: 1; min-height: 0; overflow-y: auto; padding: calc(var(--space) * 2);
  display: grid; gap: calc(var(--space) * 1.5); align-content: start;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  /* Each row as tall as its content: a scrolling card (On air) is not squeezed when the page scrolls. */
  grid-auto-rows: max-content;
  grid-template-areas: "spectrum spectrum" "onair onair" "latest latest" "cq beacon" "broadcast beacon";
}
.card { border-radius: 12px; min-width: 0; }
.spectrum { grid-area: spectrum; }
.onair { grid-area: onair; }
.latest { grid-area: latest; }
.cq-card { grid-area: cq; display: grid; gap: var(--space); align-content: start; justify-items: start; }
.cq-card p { margin: 0; }
.broadcast-card { grid-area: broadcast; display: grid; gap: var(--space); align-content: start; }
.broadcast-card p { margin: 0; }
.beacon-card { grid-area: beacon; min-width: 0; }
.beacon-card :deep(.card) { border-radius: 12px; height: 100%; }
@media (max-width: 900px) {
  .station-home { grid-template-columns: minmax(0, 1fr); grid-template-areas: "spectrum" "onair" "latest" "cq" "broadcast" "beacon"; padding: calc(var(--space) * 1.5); }
}
</style>
