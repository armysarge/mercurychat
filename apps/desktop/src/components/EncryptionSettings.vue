<script setup lang="ts">
// Settings → Encryption: the key of this station, behind the legal notice.
import { useI18n } from "vue-i18n";
import EncryptionKey from "./EncryptionKey.vue";

const { t } = useI18n();
</script>

<template>
  <section class="card stack encryption" aria-labelledby="h-encryption">
    <h2 id="h-encryption">{{ t("encryption.title") }}</h2>
    <p class="muted">{{ t("encryption.intro") }}</p>
    <EncryptionKey />
  </section>
</template>
