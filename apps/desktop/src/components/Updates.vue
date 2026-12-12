<script setup lang="ts">
// Settings → Updates (U1, 9 Dec 2026): the daily check (on by default; the
// request carries nothing about the station), Check now, and what was found.
// On Windows a downloaded update installs on Install now or at quit, only
// when the station is idle; on Linux the release page is a button away.
// `basic` (the wizard) shows only the daily-check switch.
import { invoke } from "@tauri-apps/api/core";
import { computed, onMounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { describeError } from "../api";
import { statusKey } from "../updates";
import { checkNow, installNow, setUpdateChecks, startUpdates, update } from "../updateState";
import Switch from "./Switch.vue";

defineProps<{ basic?: boolean }>();
const { t } = useI18n();
const error = ref("");
const busy = ref(false);
onMounted(startUpdates);

const key = computed(() => (update.value ? statusKey(update.value) : null));
const checking = computed(() => update.value?.state === "checking" || update.value?.state === "downloading");
const lastCheck = computed(() => (update.value?.lastCheckUtc ? new Date(update.value.lastCheckUtc).toLocaleString() : null));

async function toggle(e: Event) {
  error.value = await setUpdateChecks((e.target as HTMLInputElement).checked);
}
async function check() {
  error.value = "";
  await checkNow();
}
async function install() {
  error.value = "";
  busy.value = true;
  error.value = await installNow();
  busy.value = false;
}
async function releasePage() {
  error.value = "";
  try {
    await invoke("open_link", { link: "releases" });
  } catch (e) {
    error.value = t("about.openFailed", { reason: describeError(e) });
  }
}
</script>

<template>
  <section class="card stack updates" aria-labelledby="h-updates">
    <h2 id="h-updates">{{ t("updates.title") }}</h2>
    <template v-if="update">
      <label class="switch-row">
        <span>{{ t("updates.auto") }}</span>
        <Switch input-class="updates-auto" :checked="update.enabled" @change="toggle" />
      </label>
      <p class="muted small">{{ t("updates.autoHint") }}</p>
      <template v-if="!basic">
        <p class="update-current">{{ t("updates.current", { version: update.current }) }}</p>
        <p v-if="key" :class="['update-state', update.state === 'failed' ? 'err' : '']" role="status">
          {{ t(key, { version: update.version ?? "", reason: update.error ?? "" }) }}
        </p>
        <p class="muted small update-last">{{ lastCheck ? t("updates.lastCheck", { time: lastCheck }) : t("updates.never") }}</p>
        <div class="row buttons">
          <button type="button" class="update-check" :disabled="checking" @click="check">{{ t("updates.checkNow") }}</button>
          <button v-if="update.canInstall && update.state === 'ready'" type="button" class="primary update-install" :disabled="busy" @click="install">{{ t("updates.installNow") }}</button>
          <button v-if="!update.canInstall && update.state === 'available'" type="button" class="update-release-page" @click="releasePage">{{ t("updates.releasePage") }}</button>
        </div>
        <p v-if="update.canInstall && update.state === 'ready'" class="muted small">{{ t("updates.installHint") }}</p>
        <p v-if="!update.canInstall && update.state === 'available'" class="muted small">{{ t("updates.linuxHint") }}</p>
      </template>
    </template>
    <p v-if="error" class="err small" role="alert">{{ error }}</p>
  </section>
</template>

<style scoped>
.updates p { margin: 0; }
.row { display: flex; flex-wrap: wrap; gap: var(--space); align-items: center; }
</style>
