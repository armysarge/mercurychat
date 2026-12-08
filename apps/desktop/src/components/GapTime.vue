<script setup lang="ts">
// The time left of a broadcast's gap on its button (send gaps, 7 Dec 2026):
// after the label ("Call CQ 0:42"), or with `cover` in the label's place, where
// a longer button would not fit (the station panel's one row: the button keeps
// its width, its label hidden, not removed). Nothing once it may go.
import type { BroadcastKind } from "../bindings/BroadcastKind";
import { gapLeftFor } from "../store";

defineProps<{ kind: BroadcastKind; cover?: boolean }>();
</script>

<template>
  <span v-if="gapLeftFor(kind)" :class="['gap-time', 'mono', { cover }]">{{ gapLeftFor(kind) }}</span>
</template>

<style scoped>
.gap-time { margin-inline-start: 0.4em; font-variant-numeric: tabular-nums; }
.gap-time.cover { position: absolute; inset: 0; margin: 0; display: flex; align-items: center; justify-content: center; }
</style>
