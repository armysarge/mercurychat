<script setup lang="ts">
// The encryption key of this station (docs/E1-encryption-design.md): the legal
// notice first, then a passphrase box with a strength hint, the key check to
// read to the other station, and removal. Used by Settings → Encryption and by
// the chat's key box (`compact`: the shorter notice). The core holds the key;
// this only ever sees whether one exists and its check.
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { describeError } from "../api";
import type { Strength } from "../bindings/Strength";
import { MIN_CHARS, formState, strengthKey } from "../encryptionForm";
import { acknowledgeEncryptionNotice, encryptionHint, removeEncryptionKey, setEncryptionKey, snapshot } from "../store";

defineProps<{ compact?: boolean }>();
const { t } = useI18n();
const state = computed(() => snapshot.value?.encryption ?? { hasKey: false, keyCheck: null, acknowledged: false });
const passphrase = ref("");
const shown = ref(false);
const saving = ref(false);
const error = ref("");
const strength = ref<Strength | null>(null);
const form = computed(() => formState({ passphrase: passphrase.value, acknowledged: state.value.acknowledged, saving: saving.value }));

// The strength is the core's opinion, asked a moment after typing stops. An
// answer for a phrase that has since changed is dropped.
let timer: ReturnType<typeof setTimeout> | undefined;
let asked = 0;
watch(passphrase, (p) => {
  clearTimeout(timer);
  strength.value = null;
  error.value = "";
  if (!p.trim()) return;
  const mine = ++asked;
  timer = setTimeout(async () => {
    try {
      const hint = await encryptionHint(p);
      if (mine === asked) strength.value = hint?.strength ?? null;
    } catch {
      /* the hint is a courtesy: the core still checks on saving */
    }
  }, 250);
});
onBeforeUnmount(() => clearTimeout(timer));

async function run(step: () => Promise<void>) {
  error.value = "";
  try {
    await step();
  } catch (e) {
    error.value = describeError(e);
  }
}
const acknowledge = () => run(acknowledgeEncryptionNotice);
async function save() {
  saving.value = true;
  await run(async () => {
    await setEncryptionKey(passphrase.value);
    passphrase.value = "";
    shown.value = false;
  });
  saving.value = false;
}
const remove = () => run(removeEncryptionKey);
const ratingKey = computed(() => strengthKey(strength.value));
</script>

<template>
  <div class="encryption-key stack">
    <p class="muted small">{{ t("encryption.notYet") }}</p>

    <section class="notice" :aria-labelledby="compact ? undefined : 'h-enc-notice'">
      <h3 v-if="!compact" id="h-enc-notice" class="label">{{ t("encryption.noticeTitle") }}</h3>
      <p class="warn">{{ compact ? t("encryption.noticeShort") : t("encryption.notice") }}</p>
      <p v-if="state.acknowledged" class="muted small" role="status">{{ t("encryption.acknowledged") }}</p>
      <button v-else type="button" class="acknowledge" @click="acknowledge">{{ t("encryption.acknowledge") }}</button>
    </section>

    <p v-if="state.hasKey" class="key-set" role="status">
      <strong>{{ t("encryption.keySet") }}</strong>
      <span class="check">{{ t("encryption.keyCheck", { check: state.keyCheck ?? "" }) }}</span>
      <span class="muted small">{{ t("encryption.keyCheckHelp") }}</span>
    </p>
    <p v-else class="muted small">{{ t("encryption.noKey") }}</p>

    <form class="stack" @submit.prevent="save">
      <label class="field">
        <span class="label">{{ state.hasKey ? t("encryption.newKeyLabel") : t("encryption.keyLabel") }}</span>
        <span class="row">
          <input
            v-model="passphrase"
            class="passphrase"
            :type="shown ? 'text' : 'password'"
            autocomplete="off"
            autocapitalize="off"
            spellcheck="false"
            :disabled="!form.inputEnabled"
            :aria-describedby="'enc-hint-' + (compact ? 'modal' : 'card')"
          />
          <button type="button" class="quiet" :disabled="!form.inputEnabled" :aria-pressed="shown" @click="shown = !shown">
            {{ shown ? t("encryption.hide") : t("encryption.show") }}
          </button>
        </span>
      </label>
      <p :id="'enc-hint-' + (compact ? 'modal' : 'card')" class="small hint" role="status">
        <template v-if="form.tooShort">{{ t("encryption.tooShort", { min: MIN_CHARS }) }}</template>
        <template v-else-if="ratingKey">
          <strong :class="['strength', strength]">{{ t(ratingKey) }}</strong> {{ t("encryption.strengthNote") }}
        </template>
        <template v-else>{{ t("encryption.advice", { min: MIN_CHARS }) }}</template>
      </p>
      <p class="muted small">{{ t("encryption.sameKey") }}</p>
      <p class="warn small">{{ t("encryption.storage") }}</p>
      <div class="actions">
        <button type="submit" class="save" :disabled="!form.canSave">{{ saving ? t("encryption.saving") : t("encryption.save") }}</button>
        <button v-if="state.hasKey" type="button" class="quiet remove" :disabled="saving" @click="remove">{{ t("encryption.remove") }}</button>
      </div>
    </form>
    <p v-if="error" class="err small" role="alert">{{ error }}</p>
  </div>
</template>

<style scoped>
.encryption-key { max-width: 720px; }
.row { display: flex; gap: var(--space); align-items: center; }
.passphrase { flex: 1; min-width: 0; }
.check { font-variant-numeric: tabular-nums; letter-spacing: 0.04em; margin: 0 var(--space); }
.key-set { display: flex; flex-wrap: wrap; align-items: baseline; gap: 4px; margin: 0; }
.actions { display: flex; gap: var(--space); flex-wrap: wrap; }
.strength.weak { color: var(--warning); }
.strength.fair { color: var(--text); }
.strength.good { color: var(--success); }
.hint { min-height: 1.4em; margin: 0; }
</style>
