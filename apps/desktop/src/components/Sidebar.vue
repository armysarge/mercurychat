<script setup lang="ts">
// The one sidebar, on every page but first-use setup (owner, 1 Dec: no tabs).
// It shows the stations heard, under a "Heard Stations" heading, unless the
// rail's Chats was chosen: then the conversation list, under "Chats". Any
// other rail item brings the heard list back. App.vue keeps this single
// instance mounted outside the page views, so the search text, the scroll
// position and the selection survive going from page to page. Below 960 px it
// is a drawer (04 §2).
import { useI18n } from "vue-i18n";
import ConversationList from "./ConversationList.vue";
import HeardList from "./HeardList.vue";
import { app } from "../store";

const { t } = useI18n();

/** A conversation was picked: show it (from a page that cannot) and close the drawer. */
function opened() {
  if (app.page !== "operate" && app.page !== "conversations") app.page = "operate";
  app.drawer = null;
}
</script>

<template>
  <aside class="sidebar" :data-side="app.sideTab" :aria-label="t('sidebar.label')">
    <div class="head">
      <h2 id="side-title" class="side-title">{{ t(app.sideTab === "chats" ? "sidebar.chats" : "sidebar.heard") }}</h2>
      <span class="grow"></span>
      <button class="close quiet" :aria-label="t('sidebar.close')" @click="app.drawer = null">×</button>
    </div>
    <div v-show="app.sideTab === 'chats'" id="side-pane-chats" class="pane" aria-labelledby="side-title">
      <ConversationList @opened="opened" />
    </div>
    <div v-show="app.sideTab === 'heard'" id="side-pane-heard" class="pane" aria-labelledby="side-title">
      <HeardList @opened="opened" />
    </div>
  </aside>
</template>

<style scoped>
.sidebar { display: flex; flex-direction: column; min-height: 0; min-width: 0; background: var(--canvas); border-right: 1px solid var(--border); }
/* One heading for whichever list shows, in the list title's size (it was the Chats list's own). */
.head { display: flex; gap: 4px; align-items: center; padding: calc(var(--space) * 1.5) var(--space) 0 calc(var(--space) * 1.5); }
.side-title { margin: 0; font-size: calc(20px * var(--font-scale)); font-weight: 700; color: var(--text); }
.close { display: none; padding: 2px 10px; font-size: calc(18px * var(--font-scale)); line-height: 1; }
.pane { flex: 1; min-height: 0; overflow: hidden; }
@media (max-width: 960px) {
  .sidebar {
    position: fixed; top: 0; left: 0; bottom: 0; width: min(300px, 92vw); z-index: 30; border-right: 1px solid var(--border);
    transform: translateX(-100%); visibility: hidden; box-shadow: 8px 0 24px var(--shadow);
    transition: transform 120ms ease-out, visibility 120ms;
  }
  .sidebar.open { transform: none; visibility: visible; }
  .close { display: inline-block; }
}
</style>
