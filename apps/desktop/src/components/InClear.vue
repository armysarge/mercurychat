<script setup lang="ts">
// CQ, beacons and broadcasts are how stations find each other: they are never
// encrypted, and say so while the switch is on.
import { useI18n } from "vue-i18n";
import { snapshot } from "../store";

const { t } = useI18n();
</script>

<template>
  <p v-if="snapshot?.encryption.on" class="warn small in-clear">{{ t("encryption.link.allInClear") }}</p>
</template>

<style scoped>
.in-clear { margin: 0; }
</style>
