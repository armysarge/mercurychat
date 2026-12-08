<script setup lang="ts">
// A transmission waiting for a clear channel (wait-for-clear design, 7 Dec
// 2026): what waits and for how long, with Send now (go anyway) and Cancel.
// Shown only for the kinds of send its place started; the core sends one at
// a time, so there is never more than one. `compact`: one line, for the
// station panel, which covers the banner while it is open.
import { computed, onUnmounted, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import type { WaitKind } from "../bindings/WaitKind";
import { waited } from "../channelWait";
import { cancelWait, sendNow, txWait } from "../store";

/** `cancel`: false where a Cancel is already beside it (a call's header).
 *  `compact`: one line with link buttons, and no second status to announce. */
const props = withDefaults(defineProps<{ kinds: WaitKind[]; cancel?: boolean; compact?: boolean }>(), {
  cancel: true,
  compact: false,
});
const { t } = useI18n();

const wait = computed(() => (txWait.value && props.kinds.includes(txWait.value.what) ? txWait.value : null));
const what = computed(() => (wait.value ? t(`wait.what.${wait.value.what}`, { peer: wait.value.peer ?? "" }) : ""));

// The waiting time ticks each second while shown.
const now = ref(Date.now());
let tick: ReturnType<typeof setInterval> | undefined;
watch(
  wait,
  (w) => {
    clearInterval(tick);
    tick = undefined;
    now.value = Date.now();
    if (w) tick = setInterval(() => (now.value = Date.now()), 1000);
  },
  { immediate: true },
);
onUnmounted(() => clearInterval(tick));
/** The line in full, for the compact copy's hover: the panel cuts it short. */
const full = computed(() => (wait.value ? t("wait.line", { what: what.value, time: waited(wait.value, now.value) }) : ""));
</script>

<template>
  <div v-if="wait" :class="['wait-notice', { compact }]">
    <!-- Read out once: the ticking time is hidden from screen readers, and the compact copy is not a second status. -->
    <i18n-t keypath="wait.line" tag="span" scope="global" class="line" :role="compact ? undefined : 'status'" :title="compact ? full : undefined">
      <template #what>{{ what }}</template>
      <template #time><span class="mono" aria-hidden="true">{{ waited(wait, now) }}</span></template>
    </i18n-t>
    <button type="button" class="small send-now" @click="sendNow">{{ t("wait.sendNow") }}</button>
    <button v-if="cancel" type="button" class="quiet small cancel-wait" @click="cancelWait">{{ t("wait.cancel") }}</button>
  </div>
</template>

<style scoped>
.wait-notice { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 10px; min-width: 0; }
.line { min-width: 0; }
.compact { flex-wrap: nowrap; gap: 8px; white-space: nowrap; overflow: hidden; }
.compact .line { overflow: hidden; text-overflow: ellipsis; }
.compact button {
  flex: none; min-height: 0; height: auto; padding: 0; border: 0; background: transparent;
  font: inherit; color: var(--accent); text-decoration: underline; cursor: pointer;
}
</style>
