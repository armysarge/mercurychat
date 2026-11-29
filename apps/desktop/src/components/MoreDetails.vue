<script setup lang="ts">
// A long error's full text (a log tail, say) behind a "Details" button: the
// banner or line that holds it shows only the summary, so an error never
// takes over the window. Open, the text scrolls in a short box and can be
// copied for a report.
import { ref } from "vue";
import { useI18n } from "vue-i18n";

defineProps<{ text: string }>();
const { t } = useI18n();
const open = ref(false);
const copied = ref(false);

async function copy(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    copied.value = true;
    setTimeout(() => (copied.value = false), 1500);
  } catch {
    // Not copied: the text is still there to select.
  }
}
</script>

<template>
  <button class="quiet more-toggle" :aria-expanded="open" @click="open = !open">
    {{ open ? t("banner.hideDetails") : t("banner.details") }}
  </button>
  <span v-if="open" class="more-box">
    <pre class="more-text" tabindex="0">{{ text }}</pre>
    <button class="quiet" @click="copy(text)">{{ copied ? t("banner.copied") : t("banner.copy") }}</button>
  </span>
</template>

<style scoped>
.more-box { flex-basis: 100%; display: flex; gap: var(--space); align-items: flex-start; min-width: 0; }
.more-text {
  flex: 1; min-width: 0; margin: 0; max-height: 10em; overflow: auto; padding: 6px;
  background: var(--surface); border: 1px solid var(--border); border-radius: 4px;
  font-size: 0.8em; white-space: pre-wrap; overflow-wrap: anywhere;
}
</style>
