<script setup lang="ts">
// A small modal box (owner, 1 Dec): a title, a close button and its content,
// over a dimmed window. Escape or a click outside closes it; Tab stays inside;
// focus goes to the box on opening and back to where it came from on closing.
import { nextTick, ref, useId, watch } from "vue";
import { useI18n } from "vue-i18n";

/** `focus`: what takes focus on opening, when not the first field or button. */
const props = defineProps<{ open: boolean; title: string; focus?: string }>();
const emit = defineEmits<{ close: [] }>();
const { t } = useI18n();
const titleId = useId();
const box = ref<HTMLElement | null>(null);
let from: HTMLElement | null = null;

watch(
  () => props.open,
  async (on) => {
    if (on) {
      from = document.activeElement as HTMLElement | null;
      await nextTick();
      const first = (props.focus ? box.value?.querySelector<HTMLElement>(props.focus) : null) ?? box.value?.querySelector<HTMLElement>("input:not([disabled]), select:not([disabled]), button:not([disabled]):not(.modal-close)");
      (first ?? box.value)?.focus();
    } else if (from) {
      await nextTick();
      if (from.isConnected) from.focus();
      from = null;
    }
  },
);

const FOCUSABLE = "button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), a[href]";
function trap(e: KeyboardEvent) {
  const items = [...(box.value?.querySelectorAll<HTMLElement>(FOCUSABLE) ?? [])];
  if (!items.length) return;
  const first = items[0];
  const last = items[items.length - 1];
  const here = document.activeElement;
  const outward = e.shiftKey ? here === first || here === box.value : here === last;
  if (!outward) return;
  e.preventDefault();
  (e.shiftKey ? last : first).focus();
}
function onKey(e: KeyboardEvent) {
  if (e.key === "Escape") {
    e.stopPropagation();
    emit("close");
  } else if (e.key === "Tab") trap(e);
}
</script>

<template>
  <Teleport to="body">
    <Transition name="modal">
      <div v-if="open" class="modal-overlay" @click.self="emit('close')" @keydown="onKey">
        <section ref="box" class="modal card" role="dialog" aria-modal="true" :aria-labelledby="titleId" tabindex="-1">
          <header class="modal-head">
            <h2 :id="titleId">{{ title }}</h2>
            <button type="button" class="quiet modal-close" :aria-label="t('modal.close')" :title="t('modal.close')" @click="emit('close')">
              <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6 6 18" /></svg>
            </button>
          </header>
          <div class="modal-body"><slot /></div>
        </section>
      </div>
    </Transition>
  </Teleport>
</template>

<style scoped>
.modal-overlay { position: fixed; inset: 0; z-index: 60; display: grid; place-items: center; padding: 16px; background: var(--shadow); }
.modal { width: min(460px, 100%); max-height: calc(100vh - 32px); overflow-y: auto; display: grid; gap: calc(var(--space) * 1.5); box-shadow: 0 18px 48px var(--shadow); }
.modal-head { display: flex; align-items: center; gap: var(--space); }
.modal-head h2 { margin: 0; flex: 1; font-size: calc(16px * var(--font-scale)); }
.modal-close { min-height: 0; padding: 4px; border-radius: 8px; }
.modal-close svg { width: 18px; height: 18px; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; display: block; }
.modal-body { display: grid; gap: var(--space); }
/* The beacon card's own frame is the modal's. */
.modal-body :deep(.card) { border: 0; padding: 0; background: transparent; box-shadow: none; }
.modal-enter-active, .modal-leave-active { transition: opacity 140ms ease; }
.modal-enter-active .modal { animation: mc-pop-in 160ms ease-out; }
.modal-enter-from, .modal-leave-to { opacity: 0; }
</style>
