<script setup lang="ts">
// Writing messages: spell check as you type (the webview's dictionary, on this
// computer), asking before Call and Ping, and the chat extras: whether "is typing" goes out, the away
// message and auto-away (kept by the core).
import { onMounted, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { askBeforeCall, sendTyping, spellcheck } from "../chatPrefs";
import { extrasUi, loadAwaySettings, saveAwaySettings } from "../chatExtrasState";
import Switch from "./Switch.vue";

const { t } = useI18n();
const AWAY_MAX = 120;
const MINUTES_MAX = 240;

const text = ref(extrasUi.awayText);
const minutes = ref(extrasUi.autoMinutes);
const error = ref("");
const saved = ref(false);
watch(() => [extrasUi.awayText, extrasUi.autoMinutes] as const, ([a, m]) => {
  text.value = a;
  minutes.value = m;
});
onMounted(loadAwaySettings);

const chars = (s: string) => [...s].length;

async function save() {
  saved.value = false;
  const m = Math.round(Number(minutes.value));
  if (!Number.isFinite(m) || m < 0 || m > MINUTES_MAX) {
    error.value = t("extras.away.minutesRange", { max: MINUTES_MAX });
    return;
  }
  error.value = await saveAwaySettings(text.value, m);
  saved.value = !error.value;
}
</script>

<template>
  <section class="card stack" aria-labelledby="h-chat">
    <h2 id="h-chat">{{ t("chatSettings.title") }}</h2>
    <label class="switch-row">
      <span>{{ t("chatSettings.spellcheck") }}</span>
      <Switch input-class="chat-spellcheck" :checked="spellcheck" @change="spellcheck = ($event.target as HTMLInputElement).checked" />
    </label>
    <p class="muted small">{{ t("chatSettings.spellcheckHint") }}</p>
    <label class="switch-row">
      <span>{{ t("extras.typingSetting") }}</span>
      <Switch input-class="chat-send-typing" :checked="sendTyping" @change="sendTyping = ($event.target as HTMLInputElement).checked" />
    </label>
    <p class="muted small">{{ t("extras.typingHint") }}</p>
    <label class="switch-row">
      <span>{{ t("callConfirm.setting") }}</span>
      <Switch input-class="chat-ask-before-call" :checked="askBeforeCall" @change="askBeforeCall = ($event.target as HTMLInputElement).checked" />
    </label>
    <p class="muted small">{{ t("callConfirm.settingHint") }}</p>

    <h3 class="label">{{ t("extras.away.title") }}</h3>
    <label class="stack">
      <span>{{ t("extras.away.message") }}</span>
      <textarea v-model="text" class="away-text" rows="2" :maxlength="AWAY_MAX * 2" :aria-describedby="'away-count'"></textarea>
      <span id="away-count" :class="['small', chars(text) > AWAY_MAX ? 'err' : 'muted']">{{ t("extras.away.count", { n: chars(text), max: AWAY_MAX }) }}</span>
    </label>
    <!-- Label, field, then hint, like the away message above (owner, 9 Dec 2026: it sat out of line). -->
    <label class="stack minutes">
      <span>{{ t("extras.away.auto") }}</span>
      <input v-model.number="minutes" class="away-minutes" type="number" min="0" :max="MINUTES_MAX" step="1" inputmode="numeric" aria-describedby="away-auto-hint" />
    </label>
    <p id="away-auto-hint" class="muted small">{{ t("extras.away.autoHint") }}</p>
    <div class="row">
      <button class="away-save" :disabled="chars(text) > AWAY_MAX" @click="save">{{ t("extras.away.save") }}</button>
      <span v-if="saved" class="ok small" role="status">{{ t("extras.away.saved") }}</span>
    </div>
    <p v-if="error" class="err small" role="alert">{{ error }}</p>
  </section>
</template>

<style scoped>
.switch-row > :last-child { justify-self: end; }
p { margin: 0; }
h3 { margin: var(--space) 0 0; }
.minutes input { width: 9ch; justify-self: start; }
textarea { resize: vertical; }
</style>
