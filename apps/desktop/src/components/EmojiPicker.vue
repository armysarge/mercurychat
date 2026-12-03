<script setup lang="ts">
// A small emoji menu beside the composer. It inserts at the cursor (the composer
// does that) and says what an emoji costs: 4 bytes or more of the message.
import { onBeforeUnmount, ref } from "vue";
import { useI18n } from "vue-i18n";
import { EMOJI } from "../emoji";

const emit = defineEmits<{ pick: [emoji: string] }>();
const { t } = useI18n();
const open = ref(false);
const root = ref<HTMLElement | null>(null);

function away(e: MouseEvent) {
  if (root.value && !root.value.contains(e.target as Node)) open.value = false;
}
function toggle() {
  open.value = !open.value;
  if (open.value) document.addEventListener("mousedown", away);
  else document.removeEventListener("mousedown", away);
}
onBeforeUnmount(() => document.removeEventListener("mousedown", away));
function pick(e: string) {
  emit("pick", e);
}
</script>

<template>
  <div ref="root" class="emoji" @keydown.esc="open = false">
    <button type="button" class="quiet icon-btn" :aria-expanded="open" :title="t('emoji.open')" :aria-label="t('emoji.open')" @click="toggle">
      <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="9" /><path d="M8.5 14.5a4 4 0 0 0 7 0M9 9.5h.01M15 9.5h.01" /></svg>
    </button>
    <div v-if="open" class="pop" role="dialog" :aria-label="t('emoji.title')">
      <div class="grid">
        <button v-for="e in EMOJI" :key="e" type="button" class="quiet cell" @click="pick(e)">{{ e }}</button>
      </div>
      <p class="muted small note">{{ t("emoji.airtime") }}</p>
    </div>
  </div>
</template>

<style scoped>
.emoji { position: relative; }
.icon-btn { min-height: 0; padding: 8px; border-color: transparent; }
.icon-btn svg { width: 18px; height: 18px; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
.pop { background: var(--raised); border: 1px solid var(--border-strong); border-radius: 12px; position: absolute; bottom: calc(100% + 8px); left: 0; z-index: 20; width: 300px; max-width: 80vw; padding: var(--space); display: grid; gap: 6px; box-shadow: 0 6px 18px var(--shadow); }
.grid { display: grid; grid-template-columns: repeat(8, 1fr); gap: 2px; }
.cell { min-height: 0; padding: 4px 0; font-size: 1.25rem; line-height: 1.2; border-color: transparent; }
.note { margin: 0; }
</style>
