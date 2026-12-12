<script setup lang="ts">
// The window's language (Settings → Appearance, and the wizard's Welcome so
// the rest of the setup reads in it). The core keeps the choice; the window
// changes language at once.
import { computed, ref } from "vue";
import { useI18n } from "vue-i18n";
import { call, describeError } from "../api";
import { DRAFT_LOCALES, LANGUAGE_SETTINGS, NATIVE_NAMES, type Locale } from "../i18n/locale";
import { mirror, snapshot } from "../store";

const { t } = useI18n();

/** Each language in its own name (with "(draft)" while its file is unreviewed); System default in this language. */
const languages = computed(() =>
  LANGUAGE_SETTINGS.map((value) => {
    if (value === "system") return { value, label: t("appearance.system") };
    const draft = DRAFT_LOCALES.includes(value as Locale) ? ` ${t("appearance.draft")}` : "";
    return { value, label: NATIVE_NAMES[value as Locale] + draft };
  }),
);
const language = computed(() => snapshot.value?.uiLanguage ?? "system");
const error = ref("");
async function choose(value: string) {
  error.value = "";
  try {
    await call({ type: "setUiLanguage", language: value });
    mirror.setUiLanguage(value);
  } catch (e) {
    error.value = `${t("appearance.saveFailed")}: ${describeError(e)}`;
  }
}
</script>

<template>
  <label class="lang">
    {{ t("appearance.language") }}
    <select class="ui-language" :value="language" @change="choose(($event.target as HTMLSelectElement).value)">
      <option v-for="l in languages" :key="l.value" :value="l.value">{{ l.label }}</option>
    </select>
  </label>
  <p v-if="error" class="err" role="alert">{{ error }}</p>
</template>
