<script setup lang="ts">
// This station's key pair: made once, the public half saved as <CALLSIGN>.pub
// to give to the other operator. The private half never reaches the window.
import { save } from "@tauri-apps/plugin-dialog";
import { computed, ref } from "vue";
import { useI18n } from "vue-i18n";
import { describeError } from "../api";
import { createStationKey, deleteStationKey, exportPublicKey, snapshot } from "../store";
import { groupFingerprint, publicKeyFileName, sharedUnderAnother } from "../trustedForm";

const { t } = useI18n();
const state = computed(() => snapshot.value?.encryption);
const profile = computed(() => snapshot.value?.profiles.find((p) => p.id === snapshot.value?.activeProfileId));
const callsign = computed(() => profile.value?.callsign ?? "");
/** No key file can be named after a callsign with "/". */
const portable = computed(() => callsign.value.includes("/"));
const confirming = ref(false);
const busy = ref(false);
const note = ref("");
const error = ref("");

async function act(step: () => Promise<unknown>) {
  busy.value = true;
  note.value = "";
  error.value = "";
  try {
    await step();
  } catch (e) {
    error.value = describeError(e);
  } finally {
    busy.value = false;
  }
}

const create = () => act(createStationKey);
const share = () =>
  act(async () => {
    const path = await save({ defaultPath: publicKeyFileName(callsign.value), filters: [{ name: "Public key", extensions: ["pub"] }] });
    if (!path) return;
    await exportPublicKey(path);
    note.value = t("encryption.key.saved", { path });
  });
const remove = () => {
  confirming.value = false;
  return act(deleteStationKey);
};
</script>

<template>
  <section class="stack station-key" aria-labelledby="h-enc-key">
    <h3 id="h-enc-key" class="label">{{ t("encryption.key.title", { callsign }) }}</h3>
    <template v-if="state?.hasKey">
      <p class="small">
        {{ t("encryption.key.fingerprint") }}
        <span class="mono fingerprint">{{ groupFingerprint(state.fingerprint ?? "") }}</span>
      </p>
      <p v-if="sharedUnderAnother(state.sharedAs, callsign)" class="warn small again" role="status">
        {{ t("encryption.key.sharedUnder", { old: state.sharedAs, callsign }) }}
      </p>
      <p v-if="portable" class="warn small slash">{{ t("encryption.key.slash") }}</p>
      <p v-else class="muted small">{{ t("encryption.key.shareHint") }}</p>
      <div v-if="!confirming" class="row">
        <button v-if="!portable" type="button" class="primary share-key" :disabled="busy" @click="share">{{ t("encryption.key.share") }}</button>
        <button type="button" class="quiet delete-key" :disabled="busy" @click="confirming = true">{{ t("encryption.key.delete") }}</button>
      </div>
      <div v-else class="stack">
        <p class="warn small" role="alert">{{ t("encryption.key.deleteWarning") }}</p>
        <div class="row">
          <button type="button" class="danger confirm-delete" :disabled="busy" @click="remove">{{ t("encryption.key.deleteConfirm") }}</button>
          <button type="button" :disabled="busy" @click="confirming = false">{{ t("settings.cancel") }}</button>
        </div>
      </div>
    </template>
    <p v-else-if="portable" class="warn small slash">{{ t("encryption.key.slash") }}</p>
    <template v-else>
      <p class="muted small">{{ t("encryption.key.none") }}</p>
      <div><button type="button" class="primary create-key" :disabled="busy" @click="create">{{ t("encryption.key.create") }}</button></div>
    </template>
    <p v-if="note" class="ok small" role="status">{{ note }}</p>
    <p v-if="error" class="err small" role="alert">{{ error }}</p>
  </section>
</template>

<style scoped>
.row { display: flex; flex-wrap: wrap; gap: var(--space); }
.fingerprint { white-space: nowrap; }
.ok { overflow-wrap: anywhere; }
</style>
