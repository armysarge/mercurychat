<script setup lang="ts">
// Settings → Encryption: the legal notice, acknowledged once per station, then
// the station's key and the trusted stations. Mercury does the encrypting.
import { computed, ref } from "vue";
import { useI18n } from "vue-i18n";
import { describeError } from "../api";
import { acknowledgeEncryptionNotice, snapshot } from "../store";
import StationKey from "./StationKey.vue";
import TrustedStations from "./TrustedStations.vue";

const { t } = useI18n();
const profile = computed(() => snapshot.value?.profiles.find((p) => p.id === snapshot.value?.activeProfileId));
const state = computed(() => snapshot.value?.encryption);
const acknowledged = computed(() => state.value?.acknowledged ?? false);
/** Why there is nothing to set up here, if there is not. */
const unavailable = computed(() => {
  if (!profile.value) return "noStation";
  if (profile.value.modem.kind === "existing") return "ownModem";
  return state.value?.available ? null : "noEncryption";
});
const error = ref("");
async function acknowledge() {
  error.value = "";
  try {
    await acknowledgeEncryptionNotice();
  } catch (e) {
    error.value = describeError(e);
  }
}
</script>

<template>
  <section class="card stack encryption" aria-labelledby="h-encryption">
    <h2 id="h-encryption">{{ t("encryption.title") }}</h2>
    <p class="muted">{{ t("encryption.intro") }}</p>
    <section class="notice stack" aria-labelledby="h-enc-notice">
      <h3 id="h-enc-notice" class="label">{{ t("encryption.noticeTitle") }}</h3>
      <p class="warn">{{ t("encryption.notice") }}</p>
      <p v-if="acknowledged" class="muted small" role="status">{{ t("encryption.acknowledged") }}</p>
      <button v-else type="button" class="acknowledge" :disabled="!profile" @click="acknowledge">{{ t("encryption.acknowledge") }}</button>
      <p v-if="error" class="err small" role="alert">{{ error }}</p>
    </section>
    <p v-if="unavailable" class="muted unavailable">{{ t(`encryption.unavailable.${unavailable}`) }}</p>
    <p v-if="unavailable === 'ownModem' && acknowledged" class="muted small">{{ t("encryption.switch.where") }}</p>
    <template v-else-if="acknowledged">
      <StationKey :key="profile?.id" />
      <TrustedStations :key="profile?.id" />
      <p class="muted small">{{ t("encryption.switch.where") }}</p>
    </template>
  </section>
</template>

<style scoped>
.encryption { max-width: 720px; }
.acknowledge { align-self: flex-start; }
</style>
