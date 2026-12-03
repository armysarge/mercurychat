<script setup lang="ts">
// The encryption switch of the station in use, in the window header. It is
// offered once it can be turned on, and waits while a call or session is up.
import { computed, ref } from "vue";
import { useI18n } from "vue-i18n";
import { describeError } from "../api";
import { switchBusy, switchShown } from "../linkSecurity";
import { activeProfile, modemState, setEncryptionOn, snapshot } from "../store";

const { t } = useI18n();
const emit = defineEmits<{ failed: [reason: string] }>();
const on = computed(() => snapshot.value?.encryption.on ?? false);
const shown = computed(() => !!snapshot.value && switchShown(snapshot.value.encryption, activeProfile.value?.modem.kind));
const busy = computed(() => switchBusy(modemState.value));
const title = computed(() => t(busy.value ? "encryption.switch.busy" : on.value ? "encryption.switch.onTitle" : "encryption.switch.offTitle"));
const working = ref(false);

/** The switch only follows the snapshot, so a refused change leaves it as it was. */
async function toggle(e: Event) {
  const box = e.target as HTMLInputElement;
  const wanted = box.checked;
  box.checked = on.value;
  working.value = true;
  try {
    await setEncryptionOn(wanted);
    emit("failed", "");
  } catch (err) {
    emit("failed", describeError(err));
  } finally {
    working.value = false;
    box.checked = on.value;
  }
}
</script>

<template>
  <span v-if="shown" class="encryption-switch" :title="title">
    <svg :class="['lock', { on }]" viewBox="0 0 24 24" aria-hidden="true"><path :d="on ? 'M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3' : 'M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 6.8-1.2'" /></svg>
    <span :class="['word', { on }]">{{ t(on ? "encryption.switch.on" : "encryption.switch.off") }}</span>
    <label class="switch">
      <input type="checkbox" role="switch" class="encryption-toggle" :checked="on" :disabled="busy || working" :aria-label="t('encryption.switch.aria')" aria-describedby="encryption-switch-why" @change="toggle" />
      <span class="track" aria-hidden="true"></span>
    </label>
    <span id="encryption-switch-why" class="sr-only">{{ title }}</span>
  </span>
</template>

<style scoped>
.encryption-switch { display: inline-flex; align-items: center; gap: var(--space); }
.word { font-weight: 600; color: var(--text-2); }
.word.on { color: var(--success); }
.lock { width: 16px; height: 16px; margin-right: -4px; fill: none; stroke: var(--text-2); stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; }
.lock.on { stroke: var(--success); }
@media (max-width: 1100px) { .word { display: none; } }
</style>
