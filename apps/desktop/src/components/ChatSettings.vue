<script setup lang="ts">
// Writing messages: spell check as you type (the webview's dictionary, on this computer).
import { useI18n } from "vue-i18n";
import { spellcheck } from "../chatPrefs";
import Switch from "./Switch.vue";

const { t } = useI18n();
</script>

<template>
  <section class="card stack" aria-labelledby="h-chat">
    <h2 id="h-chat">{{ t("chatSettings.title") }}</h2>
    <label class="switch-row">
      <span>{{ t("chatSettings.spellcheck") }}</span>
      <Switch input-class="chat-spellcheck" :checked="spellcheck" @change="spellcheck = ($event.target as HTMLInputElement).checked" />
    </label>
    <p class="muted small">{{ t("chatSettings.spellcheckHint") }}</p>
  </section>
</template>

<style scoped>
.switch-row > :last-child { justify-self: end; }
p { margin: 0; }
</style>
