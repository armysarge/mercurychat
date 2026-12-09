<script setup lang="ts">
// Settings → This computer (A1, start with the computer and the tray, 9 Dec
// 2026): start when the operator signs in (the OS's own sign-in list, read
// back), start in the background (in the tray, only with the sign-in start),
// and what closing the window does. All off by default; a station in the tray
// keeps listening and sends its scheduled beacons, which the help says.
import { invoke } from "@tauri-apps/api/core";
import { onMounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { describeError } from "../api";
import { normalise, type DesktopView } from "../desktop";
import Switch from "./Switch.vue";

const { t } = useI18n();
const view = ref<DesktopView | null>(null);
const error = ref("");
const busy = ref(false);

onMounted(async () => {
  try {
    view.value = normalise(await invoke<DesktopView>("desktop_prefs_load"));
  } catch (e) {
    error.value = t("computer.saveFailed", { reason: describeError(e) });
  }
});

async function save(change: Partial<DesktopView>) {
  if (!view.value || busy.value) return;
  error.value = "";
  busy.value = true;
  const next = normalise({ ...view.value, ...change });
  try {
    view.value = normalise(await invoke<DesktopView>("desktop_prefs_save", { ...next }));
  } catch (e) {
    error.value = t("computer.saveFailed", { reason: describeError(e) });
  } finally {
    busy.value = false;
  }
}
const checked = (e: Event) => (e.target as HTMLInputElement).checked;
</script>

<template>
  <section class="card stack computer" aria-labelledby="h-computer">
    <h2 id="h-computer">{{ t("computer.heading") }}</h2>
    <template v-if="view">
      <label class="switch-row">
        <span>{{ t("computer.signIn") }}</span>
        <Switch input-class="computer-sign-in" :checked="view.startWithComputer" :disabled="busy" @change="save({ startWithComputer: checked($event) })" />
      </label>
      <p class="muted small">{{ t("computer.signInHelp") }}</p>
      <label class="switch-row">
        <span>{{ t("computer.background") }}</span>
        <Switch input-class="computer-background" :checked="view.background" :disabled="busy || !view.startWithComputer" @change="save({ background: checked($event) })" />
      </label>
      <p class="muted small">{{ t("computer.backgroundHelp") }}</p>
      <fieldset class="close-choice" :disabled="busy">
        <legend class="label">{{ t("computer.close") }}</legend>
        <label class="radio-row">
          <input class="computer-close-quit" type="radio" name="computer-close" :checked="!view.closeToTray" @change="save({ closeToTray: false })" />
          <span>{{ t("computer.closeQuit") }}</span>
        </label>
        <label class="radio-row">
          <input class="computer-close-tray" type="radio" name="computer-close" :checked="view.closeToTray" @change="save({ closeToTray: true })" />
          <span>{{ t("computer.closeTray") }}</span>
        </label>
      </fieldset>
      <p class="muted small">{{ t("computer.closeHelp") }}</p>
    </template>
    <p v-if="error" class="err small" role="alert">{{ error }}</p>
  </section>
</template>

<style scoped>
.computer { min-width: 0; }
.switch-row > :last-child { justify-self: end; }
.switch-row { border-bottom: 1px solid var(--border); }
fieldset { border: 0; padding: 0; margin: 0; min-width: 0; }
legend { padding: 0; margin-bottom: 4px; }
.radio-row { display: flex; flex-direction: row; align-items: center; gap: var(--space); padding: 4px 0; }
p.small { margin: 0; }
</style>
