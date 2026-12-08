<script setup lang="ts">
// The app tour's one-time offer (app-tour design, 8 Dec 2026): a small card at
// the bottom right once the station is set up and idle, for new users after
// setup and existing users after updating. Either answer means it is not
// offered again; the tour stays in Settings → About. It never takes focus, and
// a modal box covers it (z-index below Modal's), so it cannot start the tour
// over one.
import { computed, ref } from "vue";
import { useI18n } from "vue-i18n";
import { activeProfile, discovery, modemState, session, txWait } from "../store";
import { linkCutsTour, shouldOffer } from "../tour";
import { markOffered, offered, startTour, tour } from "../tourState";

const props = defineProps<{ setup: boolean }>();
const { t } = useI18n();
/** Answered in this window: gone at once. */
const answered = ref(offered());

const idle = computed(
  () =>
    (modemState.value === "ready" || modemState.value === "listening") &&
    !txWait.value &&
    !discovery.onAir &&
    !linkCutsTour(modemState.value, !!session.value),
);
const shown = computed(() =>
  shouldOffer({ offered: answered.value, setup: props.setup, hasStation: !!activeProfile.value, idle: idle.value, tourOpen: tour.open }),
);

function take() {
  answered.value = true;
  startTour();
}
function later() {
  answered.value = true;
  markOffered();
}
</script>

<template>
  <section v-if="shown" class="tour-offer card" role="region" :aria-label="t('tour.offer.aria')">
    <p>{{ t("tour.offer.text") }}</p>
    <div class="row">
      <button type="button" class="primary" @click="take">{{ t("tour.offer.start") }}</button>
      <button type="button" class="quiet" @click="later">{{ t("tour.offer.later") }}</button>
    </div>
  </section>
</template>

<style scoped>
.tour-offer {
  position: fixed; right: 16px; bottom: 16px; z-index: 55; width: min(340px, calc(100vw - 32px));
  display: grid; gap: var(--space); padding: calc(var(--space) * 1.5) calc(var(--space) * 2);
  border-radius: 12px; background: var(--raised); box-shadow: 0 10px 28px var(--shadow);
  animation: tour-offer-in 240ms ease-out;
}
.tour-offer p { margin: 0; }
.tour-offer .row { flex-wrap: wrap; }
@keyframes tour-offer-in {
  from { opacity: 0; transform: translateY(8px); }
  to { opacity: 1; transform: none; }
}
@media (prefers-reduced-motion: reduce) {
  .tour-offer { animation: none; }
}
</style>
