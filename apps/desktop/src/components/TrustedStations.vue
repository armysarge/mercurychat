<script setup lang="ts">
// The stations whose public keys are held, shared by all profiles. A key is
// shown by its fingerprint before it is trusted, before it replaces another,
// and before it is removed.
import { computed, ref } from "vue";
import { useI18n } from "vue-i18n";
import { describeError } from "../api";
import { addTrustedStation, readPublicKey, removeTrustedStation, snapshot } from "../store";
import { callsignFromFile, groupFingerprint } from "../trustedForm";

const { t } = useI18n();
const trusted = computed(() => snapshot.value?.encryption.trusted ?? []);
/** A chosen file waiting for the operator's yes. */
const adding = ref<{ path: string; callsign: string; fingerprint: string } | null>(null);
const removing = ref<string | null>(null);
const busy = ref(false);
const error = ref("");

/** The key already held under the callsign in the form, if it differs. */
const replaces = computed(() => {
  const a = adding.value;
  if (!a) return null;
  const held = trusted.value.find((s) => s.callsign === a.callsign.trim().toUpperCase());
  return held && held.fingerprint !== a.fingerprint ? held : null;
});

async function act(step: () => Promise<unknown>) {
  busy.value = true;
  error.value = "";
  try {
    await step();
  } catch (e) {
    error.value = describeError(e);
  } finally {
    busy.value = false;
  }
}

const choose = () =>
  act(async () => {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const path = await open({ multiple: false, directory: false, filters: [{ name: "Public key", extensions: ["pub"] }] });
    if (typeof path !== "string") return;
    const key = await readPublicKey(path);
    adding.value = { path, callsign: key.callsign || callsignFromFile(path), fingerprint: key.fingerprint };
  });
const add = () =>
  act(async () => {
    const a = adding.value;
    if (!a) return;
    await addTrustedStation(a.path, a.callsign, a.fingerprint, replaces.value !== null);
    adding.value = null;
  });
const remove = (callsign: string) =>
  act(async () => {
    await removeTrustedStation(callsign);
    removing.value = null;
  });
</script>

<template>
  <section class="stack trusted-stations" aria-labelledby="h-enc-trusted">
    <h3 id="h-enc-trusted" class="label">{{ t("encryption.trusted.title") }}</h3>
    <p class="muted small">{{ t("encryption.trusted.intro") }}</p>
    <ul v-if="trusted.length" class="list">
      <li v-for="s in trusted" :key="s.callsign" :data-callsign="s.callsign">
        <span class="mono call">{{ s.callsign }}</span>
        <span class="mono muted small fingerprint">{{ groupFingerprint(s.fingerprint) }}</span>
        <span class="grow"></span>
        <template v-if="removing === s.callsign">
          <p class="confirm warn small" role="alert">{{ t("encryption.trusted.removeQuestion", { callsign: s.callsign }) }}</p>
          <button type="button" class="danger confirm-remove" :disabled="busy" @click="remove(s.callsign)">{{ t("encryption.trusted.removeConfirm", { callsign: s.callsign }) }}</button>
          <button type="button" :disabled="busy" @click="removing = null">{{ t("settings.cancel") }}</button>
        </template>
        <button v-else type="button" class="quiet remove-trusted" :disabled="busy" :aria-label="t('encryption.trusted.removeAria', { callsign: s.callsign })" @click="removing = s.callsign">{{ t("encryption.trusted.remove") }}</button>
      </li>
    </ul>
    <p v-else class="muted small">{{ t("encryption.trusted.empty") }}</p>
    <div v-if="!adding"><button type="button" class="add-trusted" :disabled="busy" @click="choose">{{ t("encryption.trusted.add") }}</button></div>
    <form v-else class="stack add-form" @submit.prevent="add">
      <label class="stack">
        <span>{{ t("encryption.trusted.callsign") }}</span>
        <input v-model="adding.callsign" class="mono trusted-callsign" autocomplete="off" spellcheck="false" maxlength="14" required />
      </label>
      <p class="small">
        {{ t("encryption.key.fingerprint") }}
        <span class="mono fingerprint">{{ groupFingerprint(adding.fingerprint) }}</span>
      </p>
      <p class="muted small">{{ t("encryption.trusted.compare") }}</p>
      <p v-if="replaces" class="warn small replacing" role="alert">
        {{ t("encryption.trusted.replaceQuestion", { callsign: replaces.callsign, old: groupFingerprint(replaces.fingerprint), new: groupFingerprint(adding.fingerprint) }) }}
      </p>
      <div class="row">
        <button type="submit" :class="[replaces ? 'danger' : 'primary', 'save-trusted']" :disabled="busy || !adding.callsign.trim()">{{ replaces ? t("encryption.trusted.replace") : t("encryption.trusted.save") }}</button>
        <button type="button" :disabled="busy" @click="adding = null">{{ t("settings.cancel") }}</button>
      </div>
    </form>
    <p v-if="error" class="err small" role="alert">{{ error }}</p>
  </section>
</template>

<style scoped>
.list { list-style: none; margin: 0; padding: 0; display: grid; gap: var(--space); }
.list li { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space); }
.grow { flex: 1; }
.confirm { flex-basis: 100%; margin: 0; }
.row { display: flex; flex-wrap: wrap; gap: var(--space); }
.fingerprint { white-space: nowrap; }
.add-form input { max-width: 16ch; text-transform: uppercase; }
</style>
