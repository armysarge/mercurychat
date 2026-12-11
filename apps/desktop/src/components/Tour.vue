<script setup lang="ts">
// The app tour (app-tour design, 8 Dec 2026): the window dims, a spotlight
// sits on one real control with a card beside it, and Next moves it on. Each
// step asks App.vue to open what it needs (the rail's own navigation), then
// finds its control and measures it. The overlay takes every click, so
// nothing behind it can be pressed: the tour never puts anything on the air.
// A link starting ends it at once and leaves the link on screen.
import { computed, nextTick, onUnmounted, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { chat, modemState, session } from "../store";
import { stripOpen } from "../stripState";
import { bodyKey, linkCutsTour, nextIndex, placeCard, spotlight, titleKey, tourSteps, type Rect, type TourStep, type TourView } from "../tour";
import { tour } from "../tourState";
import { askBeforeCall } from "../chatPrefs";

const props = defineProps<{ go: (view: TourView) => Promise<void> }>();
const emit = defineEmits<{ begin: []; end: [restore: boolean] }>();
const { t } = useI18n();

const MARGIN = 6;
const GAP = 12;
const FIND_MS = 500;
/** The spotlight's glide (.tour-spot's transition below). */
const GLIDE_MS = 280;

const steps = ref<TourStep[]>([]);
const index = ref(0);
const step = computed(() => steps.value[index.value] ?? null);
const spot = ref<Rect | null>(null);
const cardPos = ref<{ x: number; y: number } | null>(null);
/** The card shows only once the spotlight has reached its control: shown while
 *  it still glides from the last step, it read as the last step again (owner, 9 Dec 2026). */
const revealed = ref(false);
const card = ref<HTMLElement | null>(null);
const nextBtn = ref<HTMLButtonElement | null>(null);
const last = computed(() => index.value === steps.value.length - 1);

let target: HTMLElement | null = null;
let observer: ResizeObserver | null = null;
/** Each step's run; a newer one makes an older one stop where it is. */
let run = 0;
/** When the spotlight last moved from one place to another, so started a glide. */
let glideFrom = 0;

const win = () => ({ w: window.innerWidth, h: window.innerHeight });

function layout() {
  const c = card.value;
  const size = { w: c?.offsetWidth ?? 340, h: c?.offsetHeight ?? 180 };
  if (target?.isConnected) {
    const r = target.getBoundingClientRect();
    const was = spot.value;
    spot.value = spotlight({ x: r.left, y: r.top, w: r.width, h: r.height }, MARGIN, win());
    if (was && (was.x !== spot.value.x || was.y !== spot.value.y || was.w !== spot.value.w || was.h !== spot.value.h)) glideFrom = performance.now();
    const p = placeCard(spot.value, size, win(), GAP);
    cardPos.value = { x: p.x, y: p.y };
  } else {
    spot.value = null;
    cardPos.value = { x: Math.max(0, (window.innerWidth - size.w) / 2), y: Math.max(0, (window.innerHeight - size.h) / 2) };
  }
}

function unwatchTarget() {
  observer?.disconnect();
  observer = null;
  target = null;
}

/** The step's control, once it is on the page with a size and not hidden (a closed
 *  drawer keeps its size off-screen); null if it never comes. */
async function find(selector: string, mine: number): Promise<HTMLElement | null> {
  const until = Date.now() + FIND_MS;
  for (;;) {
    const el = document.querySelector<HTMLElement>(selector);
    if (el) {
      const r = el.getBoundingClientRect();
      if (r.width > 0 && r.height > 0 && getComputedStyle(el).visibility !== "hidden") return el;
    }
    if (Date.now() >= until || mine !== run) return null;
    await new Promise((r) => setTimeout(r, 50));
  }
}

async function show(n: number) {
  const mine = ++run;
  index.value = n;
  const s = steps.value[n];
  unwatchTarget();
  // The card waits out of sight until its step is measured and the spotlight has glided on from where it was.
  cardPos.value = null;
  revealed.value = false;
  await props.go(s.view);
  stripOpen.value = s.strip;
  await nextTick();
  if (mine !== run || !tour.open) return;
  let el: HTMLElement | null = null;
  if (s.target) {
    el = await find(s.target, mine);
    // A control that can be missing (the switch, the hidden panel) has another to point at.
    if (!el && s.fallback && mine === run) el = await find(s.fallback, mine);
    if (mine !== run || !tour.open) return;
    el?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }
  target = el;
  await nextTick();
  // The control's size and the card's own (its text settles after the first measure) both move the layout.
  observer = new ResizeObserver(layout);
  if (el) observer.observe(el);
  if (card.value) observer.observe(card.value);
  layout();
  settle(mine);
}

/** The card comes into sight once the spotlight is still and its glide over. */
async function reveal(mine: number) {
  const glide = matchMedia("(prefers-reduced-motion: reduce)").matches ? 0 : GLIDE_MS;
  const left = glideFrom + glide - performance.now();
  if (left > 0) await new Promise((r) => setTimeout(r, left));
  if (mine !== run || !tour.open) return;
  revealed.value = true;
  // Only once the card is shown: a hidden button takes no focus.
  await nextTick();
  if (mine === run) nextBtn.value?.focus();
}

/** A control can still be moving (the station panel slides open, a list
 *  scrolls into view), and a ResizeObserver sees sizes only: follow it frame
 *  by frame until it has held still for a few frames, for at most SETTLE_MS. */
const SETTLE_MS = 800;
function settle(mine: number) {
  const until = performance.now() + SETTLE_MS;
  let lastBox = "";
  let still = 0;
  const frame = () => {
    if (mine !== run) return;
    if (!target) {
      void reveal(mine);
      return;
    }
    const r = target.getBoundingClientRect();
    const box = `${r.left},${r.top},${r.width},${r.height}`;
    if (box === lastBox) still++;
    else {
      still = 0;
      lastBox = box;
      layout();
    }
    if (still < 3 && performance.now() < until) requestAnimationFrame(frame);
    else void reveal(mine);
  };
  requestAnimationFrame(frame);
}

function finish(restore: boolean) {
  run++;
  unwatchTarget();
  window.removeEventListener("resize", layout);
  window.removeEventListener("scroll", layout, true);
  document.removeEventListener("keydown", onKey, true);
  document.removeEventListener("focusin", keepFocus);
  steps.value = [];
  spot.value = null;
  cardPos.value = null;
  revealed.value = false;
  tour.open = false;
  emit("end", restore);
}

function move(to: number | "end" | null) {
  if (to === null) return;
  if (to === "end") finish(true);
  else if (to !== index.value) void show(to);
}

const FOCUSABLE = "button:not([disabled])";
/** While the tour is open every key is the tour's (listened for on the document, before
 *  anything behind the overlay): App.vue's Escape must not also act, and nothing typed
 *  may reach the composer underneath, wherever focus happens to be. */
function onKey(e: KeyboardEvent) {
  e.stopPropagation();
  if (e.key === "Tab") {
    const items = [...(card.value?.querySelectorAll<HTMLElement>(FOCUSABLE) ?? [])];
    if (!items.length) return;
    const first = items[0];
    const lastItem = items[items.length - 1];
    const here = document.activeElement;
    if (e.shiftKey ? here === first : here === lastItem) {
      e.preventDefault();
      (e.shiftKey ? lastItem : first).focus();
    }
    return;
  }
  // Enter on a button is that button's click.
  if (e.key === "Enter" && (e.target as HTMLElement).tagName === "BUTTON") return;
  const to = nextIndex(index.value, e.key, steps.value.length);
  if (to !== null) {
    e.preventDefault();
    move(to);
  } else if (!card.value?.contains(e.target as Node)) {
    // Any other key aimed at the window behind the overlay does nothing.
    e.preventDefault();
  }
}

/** Focus that lands behind the overlay (a view opening, a control focusing itself) comes back to the card. */
function keepFocus(e: FocusEvent) {
  if (card.value && !card.value.contains(e.target as Node)) nextBtn.value?.focus();
}

watch(
  () => tour.open,
  (open) => {
    if (!open || steps.value.length) return;
    // Never over a call or a link: it would cover Disconnect (About disables its button then too).
    if (linkCutsTour(modemState.value, !!session.value)) {
      tour.open = false;
      return;
    }
    emit("begin");
    steps.value = tourSteps(chat.conversations.length > 0);
    window.addEventListener("resize", layout);
    window.addEventListener("scroll", layout, true);
    document.addEventListener("keydown", onKey, true);
    document.addEventListener("focusin", keepFocus);
    void show(0);
  },
  { immediate: true },
);

// A call, an answer or a session: the link is what the operator must see.
watch(
  () => linkCutsTour(modemState.value, !!session.value),
  (cut) => {
    if (cut && tour.open) finish(false);
  },
);

onUnmounted(() => {
  if (tour.open) finish(false);
});

const spotStyle = computed(() => {
  const s = spot.value;
  return s ? { left: `${s.x}px`, top: `${s.y}px`, width: `${s.w}px`, height: `${s.h}px` } : undefined;
});
const cardStyle = computed(() => (cardPos.value && revealed.value ? { left: `${cardPos.value.x}px`, top: `${cardPos.value.y}px` } : { visibility: "hidden" as const }));
</script>

<template>
  <Teleport to="body">
    <div v-if="tour.open && step" class="tour">
      <div v-if="spot" class="tour-spot" :style="spotStyle" aria-hidden="true"></div>
      <div v-else class="tour-dim" aria-hidden="true"></div>
      <section
        ref="card"
        :key="step.id"
        :class="['tour-card', 'card', { shown: revealed }]"
        :data-step="step.id"
        :style="cardStyle"
        role="dialog"
        aria-modal="true"
        aria-labelledby="tour-title"
        aria-describedby="tour-body"
      >
        <p class="tour-count small muted">{{ t("tour.count", { n: index + 1, total: steps.length }) }}</p>
        <h2 id="tour-title">{{ t(titleKey(step.id)) }}</h2>
        <p id="tour-body">{{ t(bodyKey(step.id, askBeforeCall)) }}</p>
        <div class="tour-buttons">
          <button type="button" class="quiet tour-skip" @click="finish(true)">{{ t("tour.skip") }}</button>
          <span class="grow"></span>
          <button type="button" class="tour-back" :disabled="index === 0" @click="move(index - 1)">{{ t("tour.back") }}</button>
          <button ref="nextBtn" type="button" class="primary tour-next" @click="move(last ? 'end' : index + 1)">{{ t(last ? "tour.done" : "tour.next") }}</button>
        </div>
      </section>
    </div>
  </Teleport>
</template>

<style scoped>
/* Above every drawer, menu and modal; it takes every click. */
/* The window behind fades into the theme's own canvas, enough for the spotlit control to stand out in every theme
   (the drawers' scrim is too light for that on the dark themes). */
.tour { position: fixed; inset: 0; z-index: 200; --tour-dim: color-mix(in srgb, var(--canvas) 72%, transparent); }
.tour-dim { position: fixed; inset: 0; background: var(--tour-dim); }
/* The spotlight: the dimming is its shadow, so the control shows through the hole. */
.tour-spot {
  position: fixed; border-radius: 12px; pointer-events: none;
  box-shadow: 0 0 0 2px var(--accent), 0 0 0 200vmax var(--tour-dim);
  transition: left 280ms ease, top 280ms ease, width 280ms ease, height 280ms ease;
}
.tour-card {
  position: fixed; width: min(340px, calc(100vw - 32px)); display: grid; gap: var(--space);
  padding: calc(var(--space) * 2); border-radius: 12px; background: var(--raised);
  box-shadow: 0 12px 32px var(--shadow);
}
/* It fades in as it is revealed, not while it waits out of sight. */
.tour-card.shown { animation: tour-card-in 220ms ease-out; }
.tour-card h2 { font-size: calc(17px * var(--font-scale)); margin: 0; }
.tour-card p { margin: 0; }
.tour-count { letter-spacing: 0.4px; }
.tour-buttons { display: flex; flex-wrap: wrap; gap: var(--space); align-items: center; }
.tour-buttons .grow { flex: 1; }
@keyframes tour-card-in {
  from { opacity: 0; transform: translateY(6px); }
  to { opacity: 1; transform: none; }
}
@media (prefers-reduced-motion: reduce) {
  .tour-spot { transition: none; }
  .tour-card.shown { animation: none; }
}
</style>
