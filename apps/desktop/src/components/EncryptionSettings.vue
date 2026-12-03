<script setup lang="ts">
// Settings → Encryption: the legal notice, acknowledged once per station.
import { computed, ref } from "vue";
import { useI18n } from "vue-i18n";
import { describeError } from "../api";
import { acknowledgeEncryptionNotice, snapshot } from "../store";

const { t } = useI18n();
const acknowledged = computed(() => snapshot.value?.encryption.acknowledged ?? false);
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
      <button v-else type="button" class="acknowledge" @click="acknowledge">{{ t("encryption.acknowledge") }}</button>
      <p v-if="error" class="err small" role="alert">{{ error }}</p>
    </section>
  </section>
</template>

<style scoped>
.encryption { max-width: 720px; }
.acknowledge { align-self: flex-start; }
</style>
