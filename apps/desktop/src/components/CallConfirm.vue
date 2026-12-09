<script setup lang="ts">
// Ask before calling (owner, 9 Dec 2026): "Call SIM1? This transmits and
// starts a link." Call goes; Cancel, Escape or a click outside sends nothing.
// "Don't ask again" is kept only with Call (callConfirm.ts).
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import { confirmKeys } from "../callConfirm";
import { answerCall, callAsk } from "../callConfirmState";
import Modal from "./Modal.vue";

const { t } = useI18n();
const keys = computed(() => confirmKeys(callAsk.kind));
</script>

<template>
  <Modal :open="callAsk.open" :title="t(keys.title, { peer: callAsk.peer })" focus=".confirm-go" @close="answerCall(false)">
    <div class="call-confirm" :data-kind="callAsk.kind">
      <p>{{ t(keys.body) }}</p>
      <label class="row dont-ask">
        <input v-model="callAsk.dontAsk" type="checkbox" />
        <span>{{ t("callConfirm.dontAsk") }}</span>
      </label>
      <div class="row buttons">
        <span class="grow"></span>
        <button type="button" class="confirm-cancel" @click="answerCall(false)">{{ t("callConfirm.cancel") }}</button>
        <button type="button" class="primary confirm-go" @click="answerCall(true)">{{ t(keys.go) }}</button>
      </div>
    </div>
  </Modal>
</template>

<style scoped>
.call-confirm { display: grid; gap: calc(var(--space) * 1.5); min-width: min(340px, calc(100vw - 64px)); }
.call-confirm p { margin: 0; }
.row { display: flex; align-items: center; gap: var(--space); }
.buttons .grow { flex: 1; }
</style>
