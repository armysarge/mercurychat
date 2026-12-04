<script setup lang="ts">
// What is known about the live link's encryption, in the conversation header.
// "Encrypted" is a button: it shows the fingerprint held for the other station.
import { computed, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { peerFingerprint } from "../linkSecurity";
import { session, snapshot } from "../store";
import { groupFingerprint } from "../trustedForm";

const { t } = useI18n();
const state = computed(() => session.value?.security ?? "plain");
const peer = computed(() => session.value?.peer ?? "");
const open = ref(false);
watch(() => session.value?.sessionId, () => (open.value = false));
const fingerprint = computed(() => peerFingerprint(snapshot.value?.encryption.trusted ?? [], peer.value));
</script>

<template>
  <div v-if="state !== 'plain'" :class="['link-security', 'small', state]" role="status">
    <template v-if="state === 'encrypted'">
      <button type="button" class="quiet lock" :aria-expanded="open" :title="t('encryption.link.showFingerprint')" @click="open = !open">
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3" /></svg>
        {{ t("encryption.link.encrypted") }}
      </button>
      <span v-if="open" class="peer-fingerprint">
        <template v-if="fingerprint">{{ t("encryption.link.fingerprintOf", { peer }) }} <span class="mono">{{ groupFingerprint(fingerprint) }}</span></template>
        <template v-else>{{ t("encryption.link.noFingerprint", { peer }) }}</template>
      </span>
    </template>
    <span v-else>{{ t(`encryption.link.state.${state}`) }}</span>
  </div>
</template>

<style scoped>
.link-security { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin-top: 4px; }
.link-security.unknown { color: var(--text-2); }
.link-security.heldClear, .link-security.releasedClear { color: var(--warning); }
.lock { display: inline-flex; align-items: center; gap: 4px; min-height: 0; padding: 2px 8px; color: var(--success); font-weight: 600; }
.lock svg { width: 14px; height: 14px; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; }
</style>
