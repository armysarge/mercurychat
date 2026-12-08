<script setup lang="ts">
// The station ID notice (station-id design, 8 Dec 2026). Mercury sends no
// callsign during a link, and MercuryChat identifies once the link ends: the
// station that hangs up at once. From 9 minutes into a link this says so,
// with End and identify. Mounted only while a link is up.
import { computed, onUnmounted, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { idNotice } from "../stationId";
import { disconnect, linkSince, session } from "../store";

const { t } = useI18n();

// The time ticks each second while the link is up.
const now = ref(Date.now());
const tick = setInterval(() => (now.value = Date.now()), 1000);
onUnmounted(() => clearInterval(tick));

const notice = computed(() => idNotice(linkSince.value, now.value));
/** The station answering never sent its callsign in this link. */
const answered = computed(() => session.value?.direction === "incoming");
/** The time as the notice came up: what a screen reader hears, once. */
const shownAt = ref("");
watch(
  () => notice.value.show,
  (show) => (shownAt.value = show ? notice.value.elapsed : ""),
  { immediate: true },
);
</script>

<template>
  <div v-if="notice.show" class="id-notice">
    <!-- Read out once: the ticking time is hidden from screen readers, which hear the time it came up. -->
    <i18n-t v-if="answered" keypath="stationId.noticeAnswered" tag="span" scope="global" class="line" role="status">
      <template #time><span class="mono" aria-hidden="true">{{ notice.elapsed }}</span><span class="sr-only">{{ shownAt }}</span></template>
    </i18n-t>
    <i18n-t v-else keypath="stationId.notice" tag="span" scope="global" class="line" role="status">
      <template #time><span class="mono" aria-hidden="true">{{ notice.elapsed }}</span><span class="sr-only">{{ shownAt }}</span></template>
    </i18n-t>
    <button type="button" class="small end" @click="disconnect">{{ t("stationId.end") }}</button>
  </div>
</template>

<style scoped>
.id-notice {
  display: flex; flex-wrap: wrap; align-items: center; gap: 6px 10px; min-width: 0;
  padding: 6px calc(var(--space) * 2); border-bottom: 1px solid var(--border);
  border-left: 3px solid var(--warning); background: var(--raised);
}
.line { flex: 1 1 30ch; min-width: 0; }
.end { flex: none; }
</style>
