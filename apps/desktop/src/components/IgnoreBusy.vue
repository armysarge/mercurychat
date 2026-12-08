<script setup lang="ts">
// Ignore busy for 2 hours (VarAC's "Ignore DCD"; wait-for-clear design, 7 Dec
// 2026): for a channel that reads busy with nothing on it. Nothing waits for
// the channel meanwhile; it ends by itself, at a profile switch and when the
// app stops. Shown while Listen before transmit is on and a modem is attached.
import { computed, onUnmounted, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { ignoreLeft } from "../channelWait";
import { modemState, setIgnoreBusy, snapshot } from "../store";

const { t } = useI18n();
const DETACHED = ["unavailable", "attaching", "recovering", "faulted"];
const shown = computed(() => (snapshot.value?.busyDetect ?? false) && !DETACHED.includes(modemState.value));
const until = computed(() => snapshot.value?.ignoreBusyUntilUtc ?? null);

// The time left ticks each second while it is on.
const now = ref(Date.now());
let tick: ReturnType<typeof setInterval> | undefined;
watch(
  until,
  (u) => {
    clearInterval(tick);
    tick = undefined;
    now.value = Date.now();
    if (u) tick = setInterval(() => (now.value = Date.now()), 1000);
  },
  { immediate: true },
);
onUnmounted(() => clearInterval(tick));
const left = computed(() => ignoreLeft(until.value, now.value));
</script>

<template>
  <span v-if="shown" class="ignore-box">
    <template v-if="left">
      <span class="warn small ignoring">{{ t("wait.ignoring", { left }) }}</span>
      <button type="button" class="quiet small stop-ignoring" @click="setIgnoreBusy(false)">{{ t("wait.stopIgnoring") }}</button>
    </template>
    <button v-else type="button" class="quiet small ignore-busy" @click="setIgnoreBusy(true)">{{ t("wait.ignore") }}</button>
  </span>
</template>

<style scoped>
.ignore-box { display: inline-flex; flex-wrap: wrap; align-items: center; gap: 4px 8px; min-width: 0; max-width: 100%; }
/* A narrow cell (the On air panel's, at tablet widths) wraps the words rather than cut them off. */
.ignore-box button { white-space: normal; text-align: start; max-width: 100%; padding-block: 3px; }
</style>
