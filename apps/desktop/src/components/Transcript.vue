<script setup lang="ts">
// The open conversation's messages, oldest first. Text only ({{ }}, never
// v-html). Every state is said in words with an icon, not by colour alone
// (docs/04 §3 Chat); there are no read ticks. System events are muted,
// non-bubble rows between the messages (docs/04 §8.1): a QSO summary when a
// session with this peer ended (frequency with its source, duration, bytes
// exchanged), and each CQ or beacon transmitted (from the activity log).
import { computed, nextTick, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import type { ChatMessage } from "../bindings/ChatMessage";
import type { Qso } from "../bindings/Qso";
import type { TransferView } from "../bindings/TransferView";
import TransferCard from "./TransferCard.vue";
import { REACTIONS } from "../chatExtras";
import { extrasUi, peerTyping, react, reactRefusal } from "../chatExtrasState";
import { chat, files, loadOlder, logbook, retry, snapshot, transmitted } from "../store";

const props = defineProps<{ filter?: string }>();
const { t } = useI18n();

// Each state's words are the keys transcript.status.<state>.
const STATUS: Record<string, { icon: string; tone: string }> = {
  queued: { icon: "◷", tone: "muted" },
  submitting: { icon: "↑", tone: "muted" },
  awaiting_receipt: { icon: "…", tone: "muted" },
  delivered: { icon: "✓✓", tone: "ok" },
  failed: { icon: "✕", tone: "err" },
  uncertain: { icon: "?", tone: "warn" },
  received: { icon: "", tone: "muted" },
};
const status = (m: ChatMessage) => {
  const s = STATUS[m.state];
  return s ? { ...s, text: t(`transcript.status.${m.state}`) } : { icon: "", tone: "muted", text: m.state };
};
const when = (m: ChatMessage) => (m.receivedUtc ?? m.createdUtc).slice(11, 16) + " UTC";
/** Not yet on the air: drawn with a dashed border and a progress bar (the canvas's sending bubble). */
const sending = (m: ChatMessage) => m.direction === "out" && ["queued", "submitting", "awaiting_receipt"].includes(m.state);

const shown = computed(() => {
  const q = props.filter?.trim().toLowerCase();
  return q ? chat.messages.filter((m) => m.body.toLowerCase().includes(q)) : chat.messages;
});

const at = (m: ChatMessage) => m.receivedUtc ?? m.createdUtc;
const utf8 = (s: string) => new TextEncoder().encode(s).length;

/** "3 min 5 s" / "42 s" between two UTC times. */
function duration(from: string, to: string): string {
  const s = Math.max(0, Math.round((Date.parse(to) - Date.parse(from)) / 1000));
  return s < 60 ? t("transcript.sys.seconds", { n: s }) : t("transcript.sys.minutes", { m: Math.floor(s / 60), s: s % 60 });
}

/** The session's summary: frequency with its source, how long, and the message bytes both ways. */
function summary(q: Qso): string {
  const end = q.endUtc ?? q.startUtc;
  const bytes = chat.messages
    .filter((m) => ["delivered", "received"].includes(m.state) && at(m) >= q.startUtc && at(m) <= end)
    .reduce((n, m) => n + utf8(m.body), 0);
  const freq = q.freq
    ? t("transcript.sys.freq", { mhz: (q.freq.value / 1e6).toFixed(3), source: q.freq.source })
    : t("transcript.sys.freqNone");
  return t("transcript.sys.sessionEnd", { freq, duration: duration(q.startUtc, end), bytes: t("transcript.sys.bytes", bytes) });
}

type Sys = { kind: "session-end" | "cq" | "beacon" | "qsy" | "id"; utc: string; key: string; text: string };
/** System rows for the open conversation, oldest first; none while filtering. */
const sysRows = computed<Sys[]>(() => {
  if (!chat.open || props.filter?.trim()) return [];
  const records = new Map(logbook.qsos.map((q) => [q.id, q]));
  const current = snapshot.value?.currentQso;
  if (current) records.set(current.id, current);
  const rows: Sys[] = [];
  for (const q of records.values()) {
    if (q.peer === chat.open && q.endUtc) rows.push({ kind: "session-end", utc: q.endUtc, key: `q${q.id}`, text: summary(q) });
  }
  transmitted.value.forEach((b, i) => {
    rows.push({ kind: b.kind, utc: b.utc, key: `b${i}`, text: t(`transcript.sys.${b.kind}`, { time: b.utc.slice(11, 16) }) });
  });
  // Older history is not loaded yet: its rows wait until it is.
  const first = chat.messages[0];
  const shownRows = chat.hasOlder && first ? rows.filter((r) => r.utc >= at(first)) : rows;
  return shownRows.sort((a, b) => a.utc.localeCompare(b.utc));
});

type Item =
  | { sys: Sys; m?: undefined; tr?: undefined; day?: string }
  | { m: ChatMessage; sys?: undefined; tr?: undefined; day?: string }
  | { tr: TransferView; m?: undefined; sys?: undefined; day?: string };

/** The open peer's file transfers (M4), oldest first; none while filtering. */
const transferRows = computed<TransferView[]>(() => {
  if (!chat.open || props.filter?.trim()) return [];
  const first = chat.messages[0];
  return files.t.order
    .map((id) => files.t.byId[id])
    .filter((v) => v.peer === chat.open && (!chat.hasOlder || !first || v.createdUtc >= at(first)))
    .sort((a, b) => a.createdUtc.localeCompare(b.createdUtc));
});
/** Messages in their order with the system rows placed by time; `day` marks a new date. */
const items = computed<Item[]>(() => {
  const out: Item[] = [];
  // System rows and transfer cards, merged by time, then placed among the messages.
  const rows: { item: Item; utc: string }[] = [
    ...sysRows.value.map((sys) => ({ item: { sys } as Item, utc: sys.utc })),
    ...transferRows.value.map((tr) => ({ item: { tr } as Item, utc: tr.createdUtc })),
  ].sort((a, b) => a.utc.localeCompare(b.utc));
  let last = "";
  const push = (item: Item, utc: string) => {
    const d = utc.slice(0, 10);
    out.push(d !== last ? { ...item, day: d } : item);
    last = d;
  };
  for (const m of shown.value) {
    while (rows.length && rows[0].utc < at(m)) {
      const r = rows.shift()!;
      push(r.item, r.utc);
    }
    push({ m }, at(m));
  }
  for (const r of rows) push(r.item, r.utc);
  return out;
});

// Reactions (chat extras): the React button opens the five on its message row.
const picking = ref("");
const rowKey = (m: ChatMessage) => m.direction + m.id;
function togglePick(m: ChatMessage) {
  picking.value = picking.value === rowKey(m) ? "" : rowKey(m);
}
async function pick(m: ChatMessage, emoji: string) {
  picking.value = "";
  await react(m, emoji);
}
watch(reactRefusal, (r) => {
  if (r) picking.value = "";
});

// Follow new messages only when the reader is already at the bottom.
const list = ref<HTMLElement | null>(null);
let atBottom = true;
function onScroll() {
  const el = list.value;
  if (el) atBottom = el.scrollHeight - el.scrollTop - el.clientHeight < 80;
}
watch(
  () => chat.messages.length,
  async (n, old) => {
    const el = list.value;
    if (!el) return;
    const prepended = old !== undefined && n > old && chat.messages[0] !== undefined && el.scrollTop < 10 && !atBottom;
    await nextTick();
    if (atBottom && !prepended) el.scrollTop = el.scrollHeight;
  },
  { flush: "post" },
);
watch(
  () => chat.open,
  async () => {
    atBottom = true;
    await nextTick();
    if (list.value) list.value.scrollTop = list.value.scrollHeight;
  },
);
</script>

<template>
  <div ref="list" class="scroller" @scroll="onScroll">
    <p v-if="chat.open && extrasUi.peerAway[chat.open]" class="peer-away small" role="status">
      {{ t("extras.peerAway", { peer: chat.open, text: extrasUi.peerAway[chat.open] }) }}
    </p>
    <div v-if="chat.hasOlder && !filter" class="older">
      <button class="quiet" @click="loadOlder">{{ t("transcript.loadOlder") }}</button>
    </div>
    <p v-if="!chat.open" class="empty muted">{{ t("transcript.noneOpen") }}</p>
    <p v-else-if="!shown.length && !transferRows.length" class="empty muted">{{ filter ? t("transcript.nothingMatches") : t("transcript.noMessages", { peer: chat.open }) }}</p>
    <ol class="transcript" :aria-label="t('transcript.messagesAria')" aria-live="polite" aria-relevant="additions">
      <template v-for="it in items" :key="it.sys ? it.sys.key : it.tr ? `t${it.tr.id}` : it.m.direction + it.m.id">
        <li v-if="it.tr" class="file-row">
          <div v-if="it.day" class="day label">{{ it.day }}</div>
          <TransferCard :v="it.tr" />
        </li>
        <li v-else-if="it.sys" class="sys small muted" :data-kind="it.sys.kind">
          <div v-if="it.day" class="day label">{{ it.day }}</div>
          <span class="sys-line">{{ it.sys.text }}</span>
        </li>
        <li
          v-else
          :data-id="it.m.id"
          :data-state="it.m.state"
          :data-direction="it.m.direction"
          :class="['msg', it.m.direction, { arrived: chat.arrived[it.m.direction + it.m.id] }]"
        >
          <div v-if="it.day" class="day label">{{ it.day }}</div>
          <div class="who mono small">{{ it.m.direction === "out" ? t("transcript.you") : it.m.peer }}</div>
          <div :class="['bubble', { sending: sending(it.m) }]">
            <div class="body">{{ it.m.body }}</div>
            <div class="meta">
              <span class="when mono">{{ when(it.m) }}</span>
              <span v-if="it.m.direction === 'out'" :class="['status', status(it.m).tone]">
                <span aria-hidden="true">{{ status(it.m).icon }}</span> {{ status(it.m).text }}
                <button v-if="it.m.state === 'uncertain' || it.m.state === 'failed'" class="quiet retry" @click="retry(it.m)">{{ t("transcript.retry") }}</button>
              </span>
            </div>
            <div v-if="sending(it.m)" class="progress-bar" role="presentation"><span></span></div>
          </div>
          <div class="reactions small">
            <span v-if="it.m.reactions.theirs" class="reaction theirs" :title="t('extras.react.theirs', { peer: chat.open })">{{ it.m.reactions.theirs }}</span>
            <span v-if="it.m.reactions.mine" class="reaction mine" :title="t('extras.react.mine')">{{ it.m.reactions.mine }}</span>
            <span :class="['react', { open: picking === rowKey(it.m) }]">
              <button
                type="button"
                class="quiet react-btn"
                :disabled="!!reactRefusal"
                :aria-expanded="picking === rowKey(it.m)"
                :aria-label="t('extras.react.button')"
                :title="reactRefusal ? t(reactRefusal) : t('extras.react.button')"
                @click="togglePick(it.m)"
              ><span aria-hidden="true">☺+</span></button>
              <span v-if="picking === rowKey(it.m)" class="react-picker" role="group" :aria-label="t('extras.react.pick')">
                <button v-for="e in REACTIONS" :key="e" type="button" class="quiet" :aria-pressed="it.m.reactions.mine === e" @click="pick(it.m, e)">{{ e }}</button>
              </span>
            </span>
          </div>
          <details v-if="it.m.state === 'uncertain'" class="why small muted">
            <summary>{{ t("transcript.whyUncertain") }}</summary>
            {{ t("transcript.whyBody") }}
          </details>
        </li>
      </template>
    </ol>
    <p v-if="peerTyping" class="typing small muted" role="status">{{ t("extras.typing", { peer: chat.open }) }}</p>
  </div>
</template>

<style scoped>
.scroller { overflow-y: auto; min-height: 0; padding: calc(var(--space) * 2) calc(var(--space) * 1.5); }
.older { text-align: center; margin-bottom: var(--space); }
.empty { text-align: center; margin-top: calc(var(--space) * 4); }
/* A messenger column (design canvas): at most 760 px wide, centred. */
.transcript { list-style: none; margin: 0; padding: 0; display: grid; gap: calc(var(--space) * 1.5); max-width: none; }
.msg { max-width: 78%; }
/* A message that arrives while the conversation is open rises into view (owner, 1 Dec). */
.msg.arrived { animation: mc-rise 220ms ease-out; }
.msg.out { margin-left: auto; text-align: right; }
.day { text-align: center; margin: var(--space) 0; }
.msg.out .day { margin-right: 0; }
.who { color: var(--text-2); margin-bottom: 4px; }
.bubble {
  display: inline-block; text-align: left; max-width: 100%; box-sizing: border-box;
  background: var(--bubble-in); padding: 10px 14px 6px; border-radius: 18px 18px 18px 6px; border: 1px solid transparent;
}
.msg.out .bubble { background: var(--bubble-out); border-radius: 18px 18px 6px 18px; }
/* A message not yet on the air: dashed, with a slow bar. */
.bubble.sending { border-style: dashed; border-color: var(--text-2); }
.body { white-space: pre-wrap; overflow-wrap: anywhere; line-height: 1.6; }
.meta { display: flex; flex-wrap: wrap; gap: 4px 10px; justify-content: flex-end; align-items: center; margin-top: 2px; color: var(--text-2); font-size: calc(11px * var(--font-scale)); }
.status { font-size: calc(11px * var(--font-scale)); display: inline-flex; flex-wrap: wrap; gap: 6px; align-items: center; }
.progress-bar { height: 3px; margin: 6px -4px 2px; border-radius: 3px; background: color-mix(in srgb, var(--text-2) 25%, transparent); overflow: hidden; }
.progress-bar span { display: block; height: 100%; width: 35%; border-radius: 3px; background: var(--accent); animation: sending-bar 1.4s ease-in-out infinite; }
@keyframes sending-bar { from { transform: translateX(-100%); } to { transform: translateX(300%); } }
.retry { padding: 2px 10px; font-size: calc(12px * var(--font-scale)); }
.why { margin-top: 4px; text-align: left; max-width: 46ch; margin-left: auto; }
.why summary { cursor: pointer; }
.sys { text-align: center; }
/* The chat extras: a peer's away note on top, reactions under a message, the typing line at the end. */
.peer-away { position: sticky; top: 0; z-index: 1; margin: 0 0 var(--space); padding: 6px 12px; border: 1px solid var(--border); border-radius: var(--radius); background: var(--surface); }
.reactions { display: flex; gap: 4px; align-items: center; margin-top: 2px; min-height: 22px; }
.msg.out .reactions { justify-content: flex-end; }
.reaction { padding: 0 6px; border: 1px solid var(--border); border-radius: 999px; background: var(--surface); }
.reaction.mine { border-color: var(--accent); }
.react { display: inline-flex; gap: 2px; align-items: center; }
/* The React button shows on hover and on keyboard focus, and while its picker is open. */
.react-btn { padding: 0 6px; opacity: 0; }
.msg:hover .react-btn, .msg:focus-within .react-btn, .react.open .react-btn { opacity: 1; }
.react-picker { display: inline-flex; gap: 2px; padding: 2px; border: 1px solid var(--border); border-radius: 999px; background: var(--surface); }
.react-picker button { padding: 0 4px; }
.react-picker button[aria-pressed="true"] { outline: 2px solid var(--accent); }
.typing { margin: var(--space) 0 0; font-style: italic; }
.sys-line { display: inline-block; padding: 2px 12px; border: 1px solid var(--border); border-radius: 999px; background: var(--surface); }
</style>
