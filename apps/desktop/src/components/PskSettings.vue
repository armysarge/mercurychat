<script setup lang="ts">
// Settings → Station → PSK Reporter: report the stations this station hears to
// pskreporter.info (on by default; the setup guide says so, and this switch
// turns it off at any time). What is sent is listed here in words.
import { computed, ref } from "vue";
import { useI18n } from "vue-i18n";
import { describeError } from "../api";
import { setPskReporter, snapshot } from "../store";
import Switch from "./Switch.vue";

const { t } = useI18n();
const view = computed(() => snapshot.value?.psk ?? null);
const error = ref("");
const lastSent = computed(() => (view.value?.lastSentUtc ?? "").slice(0, 16).replace("T", " "));

async function toggle(e: Event) {
  error.value = "";
  try {
    await setPskReporter((e.target as HTMLInputElement).checked);
  } catch (err) {
    error.value = describeError(err);
  }
}
</script>

<template>
  <section v-if="view" class="card stack psk" aria-labelledby="h-psk">
    <h2 id="h-psk">{{ t("psk.title") }}</h2>
    <p class="muted small">{{ t("psk.what") }}</p>
    <label class="switch-row">
      <span>{{ t("psk.switch") }}</span>
      <Switch input-class="psk-enabled" :checked="view.enabled" @change="toggle" />
    </label>
    <p v-if="view.enabled && view.reporting" class="ok small psk-state" role="status">{{ t("psk.reporting") }}</p>
    <p v-else-if="view.enabled && view.whyNot" class="warn small psk-state" role="status">{{ t(`psk.whyNot.${view.whyNot}`) }}</p>
    <p v-if="view.spotsSent > 0" class="muted small">{{ t("psk.sent", { n: view.spotsSent, when: lastSent }) }}</p>
    <p v-if="view.lastError" class="err small" role="alert">{{ t("psk.error", { reason: view.lastError }) }}</p>
    <p v-if="error" class="err small" role="alert">{{ error }}</p>
  </section>
</template>
