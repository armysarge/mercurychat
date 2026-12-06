<script setup lang="ts">
// A link came up unencrypted while the switch is on: nothing of the
// operator's goes until they say so. A banner, so it is seen from any page.
import { ref } from "vue";
import { useI18n } from "vue-i18n";
import { describeError } from "../api";
import { disconnect, sendUnencrypted, session } from "../store";

const { t } = useI18n();
const error = ref("");
async function release() {
  error.value = "";
  try {
    if (session.value) await sendUnencrypted(session.value.sessionId);
  } catch (e) {
    error.value = describeError(e);
  }
}
</script>

<template>
  <div v-if="session?.security === 'heldClear'" class="banner warn hold" role="alert">
    <span>{{ t("encryption.hold.text", { peer: session.peer }) }}</span>
    <button type="button" class="send-unencrypted" @click="release">{{ t("encryption.hold.send") }}</button>
    <button type="button" class="hold-disconnect" @click="disconnect">{{ t("operate.disconnect") }}</button>
    <span v-if="error" class="err small">{{ error }}</span>
  </div>
</template>
