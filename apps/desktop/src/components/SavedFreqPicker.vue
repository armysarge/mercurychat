<script setup lang="ts">
// The saved frequency list as a dropdown (owner, 24 Nov): picking one tunes
// to it. Its own component, with no v-model, so that the station home's
// once-a-second redraw does not reset the selection: in WebView2 that closed
// the list as it opened (owner, 30 Nov: "can not open the dropdown").
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import { refusalText, rigRefusal, rigUi, tuneToEntry } from "../rig";

const { t } = useI18n();
const refusal = computed(() => refusalText(rigRefusal("frequency")));
const entryText = (e: { name: string; freqHz: number }) => `${e.name} · ${(e.freqHz / 1e6).toFixed(3)} MHz`;

function pick(ev: Event) {
  const el = ev.target as HTMLSelectElement;
  const id = el.value;
  el.value = "";
  if (id) void tuneToEntry(id);
}
</script>

<template>
  <label v-if="rigUi.entries.length" class="freq-pick small">
    {{ t("home.pickFreq") }}
    <select class="saved-frequency" value="" :disabled="!!refusal" :title="refusal || undefined" @change="pick">
      <option value="" disabled>{{ t("home.pickPlaceholder") }}</option>
      <option v-for="e in rigUi.entries" :key="e.id" :value="e.id">{{ entryText(e) }}</option>
    </select>
    <span v-if="refusal" class="muted why">{{ refusal }}</span>
  </label>
</template>

<style scoped>
.freq-pick { display: grid; gap: 4px; color: var(--text-2); max-width: 360px; }
.why { font-size: inherit; }
</style>
