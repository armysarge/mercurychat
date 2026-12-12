<script setup lang="ts">
// App sounds (owner, 1 Dec): on by default, a switch per kind, the volume and
// the speaker. The radio's devices (what Mercury uses) are listed but cannot
// be chosen, and the shell refuses them anyway; it also stays silent while
// transmitting. Test plays a chime now and says why when it does not.
// `basic` (the wizard) leaves out the switch per kind.
import { computed, onMounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { describeError } from "../api";
import { CHIME_KINDS, type ChimeKind } from "../chimes";
import { listSpeakers, loadSoundPrefs, playSound, saveSoundPrefs, type SoundPrefs, type Speakers } from "../sounds";
import { transmitting } from "../store";
import Switch from "./Switch.vue";

defineProps<{ basic?: boolean }>();
const { t } = useI18n();
/** Every answer Test can get (check-i18n reads this list). */
const RESULTS = ["played", "busy", "off", "kindOff", "transmitting", "speakerMissing", "noSpeaker", "unverifiable", "radioUnknown", "radioDevice", "unknownKind"] as const;

const prefs = ref<SoundPrefs | null>(null);
const speakers = ref<Speakers | null>(null);
const error = ref("");
const result = ref("");

async function refresh() {
  try {
    const [p, s] = await Promise.all([loadSoundPrefs(), listSpeakers()]);
    prefs.value = p;
    speakers.value = s;
  } catch (e) {
    error.value = describeError(e);
  }
}
onMounted(refresh);

async function save(change: Partial<SoundPrefs>) {
  if (!prefs.value) return;
  error.value = "";
  result.value = "";
  const next = { ...prefs.value, ...change };
  prefs.value = next;
  try {
    await saveSoundPrefs(next);
  } catch (e) {
    error.value = describeError(e);
  }
}

const toggle = (k: ChimeKind | "enabled", e: Event) => save({ [k]: (e.target as HTMLInputElement).checked });
const pickSpeaker = (e: Event) => {
  const v = (e.target as HTMLSelectElement).value;
  void save({ speaker: v === "" ? null : v });
};
const setVolume = (e: Event) => save({ volume: Math.max(0, Math.min(100, Number((e.target as HTMLInputElement).value))) });

const choosable = computed(() => speakers.value?.speakers.filter((s) => !s.radio) ?? []);
const blocked = computed(() => speakers.value?.speakers.filter((s) => s.radio) ?? []);
const radioKnown = computed(() => (speakers.value?.radio.length ?? 0) > 0);

async function test() {
  error.value = "";
  result.value = "";
  try {
    const r = await playSound("message", transmitting.value, true);
    result.value = (RESULTS as readonly string[]).includes(r) ? t(`sounds.result.${r}`) : r;
  } catch (e) {
    error.value = describeError(e);
  }
}
</script>

<template>
  <section class="card stack sounds" aria-labelledby="h-sounds">
    <h2 id="h-sounds">{{ t("sounds.title") }}</h2>
    <p class="muted small">{{ t("sounds.intro") }}</p>
    <template v-if="prefs">
      <label class="switch-row master">
        <span>{{ t("sounds.enabled") }}</span>
        <Switch input-class="sounds-enabled" :checked="prefs.enabled" @change="toggle('enabled', $event)" />
      </label>

      <label class="field">
        <span>{{ t("sounds.speaker") }}</span>
        <select class="sounds-speaker" :value="prefs.speaker ?? ''" :disabled="!prefs.enabled" @change="pickSpeaker">
          <option value="">{{ speakers?.default ? t("sounds.systemDefault", { name: speakers.default }) : t("sounds.systemDefaultNone") }}</option>
          <option v-if="prefs.speaker && !choosable.some((s) => s.name === prefs!.speaker)" :value="prefs.speaker" disabled>{{ t("sounds.unavailable", { name: prefs.speaker }) }}</option>
          <option v-for="s in choosable" :key="s.name" :value="s.name">{{ s.name }}</option>
          <option v-for="s in blocked" :key="`r-${s.name}`" :value="s.name" disabled>{{ t("sounds.radioOption", { name: s.name }) }}</option>
        </select>
      </label>
      <p v-if="radioKnown" class="muted small radio-note">{{ t("sounds.radioKnown", { devices: speakers!.radio.join(", ") }) }}</p>
      <p v-else class="warn small radio-note">{{ t("sounds.radioUnknownNote") }}</p>

      <label class="field">
        <span>{{ t("sounds.volume", { n: prefs.volume }) }}</span>
        <input class="sounds-volume" type="range" min="0" max="100" step="5" :value="prefs.volume" :disabled="!prefs.enabled" @change="setVolume" />
      </label>

      <fieldset v-if="!basic" :disabled="!prefs.enabled" class="kinds">
        <legend class="label">{{ t("sounds.kindsLegend") }}</legend>
        <label v-for="k in CHIME_KINDS" :key="k" class="switch-row">
          <span>{{ t(`sounds.kind.${k}`) }}</span>
          <Switch :input-class="`sounds-${k}`" :checked="prefs[k]" :disabled="!prefs.enabled" @change="toggle(k, $event)" />
        </label>
      </fieldset>

      <div class="test-row">
        <button type="button" class="sounds-test" @click="test">{{ t("sounds.test") }}</button>
        <button type="button" class="quiet small sounds-refresh" @click="refresh">{{ t("sounds.refresh") }}</button>
        <span v-if="result" class="muted small sounds-result" role="status">{{ result }}</span>
      </div>
    </template>
    <p v-if="error" class="err small" role="alert">{{ error }}</p>
  </section>
</template>

<style scoped>
.sounds { min-width: 0; }
.sounds p { margin: 0; }
.field { display: grid; gap: 4px; }
.field select, .field input[type="range"] { width: 100%; }
.kinds { border: 0; margin: 0; padding: 0; display: grid; gap: 6px; min-width: 0; }
.kinds legend { padding: 0; margin-bottom: 4px; }
.switch-row > :last-child { justify-self: end; }
.test-row { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space); }
</style>
