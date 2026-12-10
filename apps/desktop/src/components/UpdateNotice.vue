<script setup lang="ts">
// The update notice (U1): a downloaded update on Windows, or a new version on
// Linux, until Later is chosen for that version. Install now asks the shell,
// which installs only when the core says the station is idle.
import { invoke } from "@tauri-apps/api/core";
import { computed, onMounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { describeError } from "../api";
import { noticeShown } from "../updates";
import { dismissed, installNow, later, startUpdates, update } from "../updateState";

const { t } = useI18n();
const error = ref("");
const busy = ref(false);
onMounted(startUpdates);

const shown = computed(() => !!update.value && noticeShown(update.value, dismissed.value));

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
  <div v-if="shown && update" class="banner info update-notice" role="status">
    <span>{{ t(update.canInstall ? "updates.notice.ready" : "updates.notice.available", { version: update.version }) }}</span>
    <button v-if="update.canInstall" type="button" class="primary update-notice-install" :disabled="busy" @click="install">{{ t("updates.installNow") }}</button>
    <button v-else type="button" class="update-notice-page" @click="releasePage">{{ t("updates.releasePage") }}</button>
    <button type="button" class="quiet update-notice-later" @click="later(update.version!)">{{ t("updates.later") }}</button>
    <span v-if="error" class="err small" role="alert">{{ error }}</span>
  </div>
</template>
