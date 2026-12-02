<script setup lang="ts">
// The key box the chat opens from its small settings button (owner, 2 Dec):
// the same form as Settings → Encryption, with the shorter notice.
import { useI18n } from "vue-i18n";
import EncryptionKey from "./EncryptionKey.vue";
import Modal from "./Modal.vue";

defineProps<{ open: boolean }>();
const emit = defineEmits<{ close: [] }>();
const { t } = useI18n();
</script>

<template>
  <Modal :open="open" :title="t('encryption.modalTitle')" @close="emit('close')">
    <EncryptionKey compact />
  </Modal>
</template>
