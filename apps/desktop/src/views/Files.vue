<script setup lang="ts">
// Files (owner, 1 Dec): the files received from other stations, completed and
// checked, newest first; nothing sent, nothing interrupted or failed (those
// stay in their conversation). As a table or a grid of icons, searched by
// name or callsign. A received file is never opened from here, only shown in
// its folder (FIL-04), so the icons go by the file's kind, never its content.
import { computed, onMounted, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { shortUtc } from "../broadcastList";
import { fileAct, files, reloadTransfers } from "../store";
import { fileKind, formatSize, receivedFiles, shownName, type FileKind } from "../transfers";

const { t, locale } = useI18n();
onMounted(reloadTransfers);

const query = ref("");
const all = computed(() => receivedFiles(files.t, ""));
const shown = computed(() => receivedFiles(files.t, query.value));

// Table or grid, per computer.
type Layout = "table" | "grid";
const VIEW_KEY = "mc.filesView";
const layout = ref<Layout>(
  (() => {
    try {
      return localStorage.getItem(VIEW_KEY) === "grid" ? "grid" : "table";
    } catch {
      return "table";
    }
  })(),
);
watch(layout, (v) => {
  try {
    localStorage.setItem(VIEW_KEY, v);
  } catch {
    // Storage may be unavailable: the choice then lasts for this run only.
  }
});

/** A page outline, plus what each kind draws on it. */
const PAGE = "M6 3h8l5 5v13H6zM14 3v5h5";
const MARK: Record<FileKind, string> = {
  image: "M8.5 18l2.5-3.5 2 2.5 1.5-1.5 2 2.5M10 11.5h.01",
  pdf: "M9 13h6M9 16h6M9 19h3",
  document: "M9 12h7M9 15h7M9 18h4",
  sheet: "M8.5 12h8M8.5 15h8M8.5 18h8M11.5 12v6M14 12v6",
  text: "M9 13h6M9 16h4",
  archive: "M11.5 3v2M12.5 5v2M11.5 7v2M12.5 9v2M11 13h2.5v3H11z",
  audio: "M11 18a1.5 1.5 0 1 1-1.5-1.5H11v-5l4.5-1v5.5a1.5 1.5 0 1 1-1.5-1.5h1.5",
  video: "M10.5 12.5l4.5 3-4.5 3z",
  other: "",
};
const kindOf = (name: string) => fileKind(name);
const when = (iso: string) => shortUtc(iso, locale.value);
const size = (n: number) => formatSize(Number(n));
const renamed = (name: string, saved: string | null) => !!saved && saved !== name;
const show = (id: string) => fileAct({ type: "showInFolder", id });
</script>

<template>
  <div class="files-view">
    <div class="top">
      <div class="title">
        <h1>{{ t("files.title") }}</h1>
        <span v-if="all.length" class="muted small count">{{ t("files.received.count", all.length) }}</span>
      </div>
      <span class="grow"></span>
      <template v-if="all.length">
        <label class="search-box">
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14Zm9 16-4-4" /></svg>
          <input v-model="query" class="files-search" type="search" :aria-label="t('files.received.searchAria')" :placeholder="t('files.received.search')" />
        </label>
        <div class="layout" role="group" :aria-label="t('files.received.viewAria')">
          <button type="button" class="seg view-table" :aria-pressed="layout === 'table'" :title="t('files.received.viewTable')" @click="layout = 'table'">
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 6h16M4 12h16M4 18h16" /></svg>
            <span class="sr-only">{{ t("files.received.viewTable") }}</span>
          </button>
          <button type="button" class="seg view-grid" :aria-pressed="layout === 'grid'" :title="t('files.received.viewGrid')" @click="layout = 'grid'">
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z" /></svg>
            <span class="sr-only">{{ t("files.received.viewGrid") }}</span>
          </button>
        </div>
      </template>
    </div>
    <p v-if="files.error" class="err" role="alert">{{ files.error }}</p>

    <!-- Nothing received yet. -->
    <div v-if="!all.length" class="card empty">
      <svg class="empty-icon" viewBox="0 0 24 24" aria-hidden="true"><path :d="PAGE" /><path d="M12 11v6M9.5 14.5 12 17l2.5-2.5" /></svg>
      <p class="empty-title">{{ t("files.received.empty") }}</p>
      <p class="muted small">{{ t("files.received.emptyHint") }}</p>
    </div>
    <p v-else-if="!shown.length" class="muted no-match" role="status">{{ t("files.received.noMatch", { query: query.trim() }) }}</p>

    <!-- The table: one row per file. -->
    <div v-else-if="layout === 'table'" class="card table-card">
      <table class="files-table">
        <thead>
          <tr>
            <th scope="col">{{ t("files.received.colName") }}</th>
            <th scope="col">{{ t("files.received.colFrom") }}</th>
            <th scope="col" class="num">{{ t("files.received.colSize") }}</th>
            <th scope="col">{{ t("files.received.colWhen") }}</th>
            <th scope="col"><span class="sr-only">{{ t("files.received.colActions") }}</span></th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="v in shown" :key="v.id" :data-transfer="v.id">
            <td class="name-cell">
              <svg :class="['kind', kindOf(shownName(v))]" viewBox="0 0 24 24" aria-hidden="true"><path :d="PAGE" /><path v-if="MARK[kindOf(shownName(v))]" :d="MARK[kindOf(shownName(v))]" /></svg>
              <span class="name" :title="renamed(v.originalName, v.savedName) ? t('files.received.sentAs', { name: v.originalName }) : shownName(v)">{{ shownName(v) }}</span>
            </td>
            <td class="mono from">{{ v.peer }}</td>
            <td class="num mono">{{ size(v.size) }}</td>
            <td class="mono when">{{ when(v.createdUtc) }}</td>
            <td class="act">
              <button class="quiet small show" @click="show(v.id)">{{ t("files.card.showInFolder") }}</button>
            </td>
          </tr>
        </tbody>
      </table>
    </div>

    <!-- The grid: a tile per file, its kind as a large icon. -->
    <ul v-else class="files-grid">
      <li v-for="v in shown" :key="v.id" class="card tile" :data-transfer="v.id">
        <svg :class="['kind', 'big', kindOf(shownName(v))]" viewBox="0 0 24 24" aria-hidden="true"><path :d="PAGE" /><path v-if="MARK[kindOf(shownName(v))]" :d="MARK[kindOf(shownName(v))]" /></svg>
        <span class="name" :title="renamed(v.originalName, v.savedName) ? t('files.received.sentAs', { name: v.originalName }) : shownName(v)">{{ shownName(v) }}</span>
        <span class="small muted meta">{{ t("files.received.tileFrom", { peer: v.peer }) }}</span>
        <span class="small muted meta mono">{{ size(v.size) }} · {{ when(v.createdUtc) }}</span>
        <button class="quiet small show" @click="show(v.id)">{{ t("files.card.showInFolder") }}</button>
      </li>
    </ul>
  </div>
</template>

<style scoped>
.files-view { padding: calc(var(--space) * 3); overflow-y: auto; height: 100%; display: grid; gap: calc(var(--space) * 2); align-content: start; }
.top { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space) calc(var(--space) * 1.5); }
.title { display: flex; align-items: baseline; gap: var(--space); }
.title h1 { margin: 0; }
.search-box { position: relative; flex-direction: row; align-items: center; }
.search-box svg { position: absolute; left: 9px; width: 16px; height: 16px; fill: none; stroke: var(--text-2); stroke-width: 2; stroke-linecap: round; pointer-events: none; }
.files-search { width: 220px; padding-left: 30px; }
.layout { display: flex; gap: 2px; padding: 3px; border: 1px solid var(--border); border-radius: 10px; background: var(--surface); }
.seg { min-height: 0; padding: 4px 8px; border: 0; border-radius: 7px; background: transparent; color: var(--text-2); }
.seg:hover:not([aria-pressed="true"]) { background: var(--raised); color: var(--text); }
.seg[aria-pressed="true"] { background: var(--accent); color: var(--accent-text); }
.seg svg { width: 18px; height: 18px; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; }

/* A file's kind: the page outline and its mark, tinted by kind. */
.kind { flex: none; width: 22px; height: 22px; fill: none; stroke: currentColor; stroke-width: 1.6; stroke-linecap: round; stroke-linejoin: round; color: var(--text-2); }
.kind.big { width: 52px; height: 52px; stroke-width: 1.2; }
.kind.image, .kind.document, .kind.audio, .kind.video { color: var(--accent); }
.kind.pdf { color: var(--danger); }
.kind.sheet { color: var(--success); }
.kind.archive { color: var(--warning); }

.empty { display: grid; justify-items: center; gap: 6px; padding: calc(var(--space) * 4); text-align: center; }
.empty p { margin: 0; }
.empty-icon { width: 56px; height: 56px; fill: none; stroke: var(--text-2); stroke-width: 1.2; stroke-linecap: round; stroke-linejoin: round; }
.empty-title { font-weight: 600; }
.no-match { margin: 0; }

.table-card { padding: 0; overflow-x: auto; }
.files-table { width: 100%; border-collapse: collapse; }
.files-table th {
  text-align: left; padding: 10px 14px; border-bottom: 1px solid var(--border);
  color: var(--text-2); font-size: calc(11px * var(--font-scale)); font-weight: 700; text-transform: uppercase; letter-spacing: 0.8px;
}
.files-table td { padding: 8px 14px; border-bottom: 1px solid var(--border); vertical-align: middle; }
.files-table tbody tr:last-child td { border-bottom: 0; }
.files-table tbody tr:hover { background: var(--raised); }
.files-table .num { text-align: right; }
.name-cell { display: flex; align-items: center; gap: 10px; min-width: 0; }
.name-cell .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 42ch; font-weight: 600; }
.from, .when { white-space: nowrap; color: var(--text-2); }
.act { text-align: right; white-space: nowrap; }

.files-grid { list-style: none; margin: 0; padding: 0; display: grid; gap: calc(var(--space) * 1.5); grid-template-columns: repeat(auto-fill, minmax(170px, 1fr)); }
.tile { display: grid; justify-items: center; align-content: start; gap: 4px; text-align: center; padding: calc(var(--space) * 2) var(--space); }
.tile { transition: transform 140ms ease, border-color 140ms ease, box-shadow 140ms ease; }
.tile:hover { border-color: var(--border-strong); transform: translateY(-2px); box-shadow: 0 6px 16px var(--shadow); }
.tile .name {
  margin-top: 6px; font-weight: 600; overflow-wrap: anywhere; line-height: 1.3;
  display: -webkit-box; -webkit-line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden;
}
.tile .meta { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; max-width: 100%; }
.tile .show { margin-top: 6px; }
</style>
