<script setup lang="ts">
// Spectrum and waterfall (OBS-02, M3a Task 12), side by side in the station
// strip: the spectrum is dB against audio frequency (0 to 3 kHz, centred on
// Mercury's 1.5 kHz, with the bandwidth in use marked), the waterfall the same
// feed over time. Both are drawn at the screen's own pixels (spectrumView.ts).
// Collapsed by default. While it is open and Mercury's telemetry is Up, the
// shell forwards spectra at most 5 a second (set_waterfall_visible); closing
// it, hiding the window or losing telemetry stops forwarding and drawing. With
// no telemetry it shows the link's state and draws nothing: there is never
// synthetic data. Under reduced motion it redraws at most once a second.
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { computed, nextTick, onMounted, onUnmounted, ref, useId, watch } from "vue";
import { useI18n } from "vue-i18n";
import { claimSpectrum } from "../spectrumDemand";
import { session, snapshot } from "../store";
import { bandEdges, bandwidthHz, CENTRE_HZ, resample, ticks, windowBins, xOf } from "../spectrumView";
import { adjust, BRIGHTNESS, CONTRAST, type Look, PALETTES, paletteLut, readLook, rowEvery, SPEEDS } from "../waterfallLook";

/** `large`: the station home's full-width form (owner, 24 Nov: bigger), open unless closed there. */
const props = defineProps<{ shown: boolean; large?: boolean }>();
const { t } = useI18n();

type Frame = { fftSize: number; sampleRate: number; bins: number[] };
const DB_MIN = -120;
const DB_MAX = -20;
/** Waterfall rows kept (and drawn): one per forwarded frame. */
const ROWS = 120;

const KEY = props.large ? "mc.waterfallOpenHome" : "mc.waterfallOpen";
const open = ref((() => {
  try {
    const v = localStorage.getItem(KEY);
    return props.large ? v !== "0" : v === "1";
  } catch {
    return !!props.large;
  }
})());
watch(open, (v) => {
  try {
    localStorage.setItem(KEY, v ? "1" : "0");
  } catch {
    // Storage may be unavailable: the choice then lasts for this run only.
  }
});

// Speed, colours, brightness and contrast (owner, 30 Nov), per computer.
const LOOK_KEY = "mc.waterfallLook";
const look = ref<Look>((() => {
  try {
    return readLook(localStorage.getItem(LOOK_KEY));
  } catch {
    return readLook(null);
  }
})());
watch(look, (v) => {
  try {
    localStorage.setItem(LOOK_KEY, JSON.stringify(v));
  } catch {
    // Storage may be unavailable: the choice then lasts for this run only.
  }
}, { deep: true });
/** The look's controls, in a small panel that slides down from the settings
 *  button beside Hide (owner, 1 Dec); closed at first, and on Escape. */
const lookOpen = ref(false);
const lookId = useId();
function onLookKey(e: KeyboardEvent) {
  if (e.key === "Escape" && lookOpen.value) {
    lookOpen.value = false;
    e.stopPropagation();
  }
}
/** Frames since the panel opened: a slower speed keeps one in every few as a row. */
let frames = 0;

const link = computed(() => snapshot.value?.telemetry.link.type ?? "unconfigured");
const up = computed(() => link.value === "up");
// After `up`: the watch reads it at once (declared later, it threw on mount).
const lookShown = computed(() => props.large && open.value && up.value);
watch(lookShown, (v) => {
  if (!v) lookOpen.value = false;
});
const pageVisible = ref(document.visibilityState === "visible");
const reduced = window.matchMedia("(prefers-reduced-motion: reduce)");
const reduceMotion = ref(reduced.matches);
/** Forward and draw only while all of these hold. */
const active = computed(() => props.shown && open.value && up.value && pageVisible.value);

const spectrumCanvas = ref<HTMLCanvasElement | null>(null);
const waterfallCanvas = ref<HTMLCanvasElement | null>(null);
const rows: Float32Array[] = [];
/** A frame has been drawn since the panel opened. */
const drawing = ref(false);
let lastDraw = 0;
let unlisten: UnlistenFn | null = null;
const error = ref("");
/** Unique per spectrum: the strip and the station home can both show one. */
const bodyId = useId();

/** A theme token's value, as CSS gives it. */
const token = (name: string) => getComputedStyle(document.documentElement).getPropertyValue(`--${name}`).trim();
/** A theme token's red, green and blue, read through a canvas so any CSS form works. */
function channels(name: string): [number, number, number] {
  const value = token(name);
  const c = document.createElement("canvas").getContext("2d");
  if (!c || !value) return [0, 0, 0];
  c.fillStyle = value;
  const hex = c.fillStyle.replace("#", "");
  return [0, 2, 4].map((i) => parseInt(hex.slice(i, i + 2), 16) || 0) as [number, number, number];
}
const level = (db: number) => Math.min(1, Math.max(0, (db - DB_MIN) / (DB_MAX - DB_MIN)));

function fit(canvas: HTMLCanvasElement) {
  const w = Math.max(1, Math.round(canvas.clientWidth * devicePixelRatio));
  const h = Math.max(1, Math.round(canvas.clientHeight * devicePixelRatio));
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
}

/** The bandwidth in use: the session's, else the BW2300 set at attach. */
const bandHz = computed(() => bandwidthHz(session.value?.bandwidth));

/** The bandwidth's edges and the 1.5 kHz centre, over whatever is drawn. */
function drawBand(ctx: CanvasRenderingContext2D, w: number, h: number, shade: boolean) {
  const [lo, hi] = bandEdges(bandHz.value).map((hz) => Math.round(xOf(hz, w)));
  ctx.save();
  if (shade) {
    ctx.fillStyle = token("accent");
    ctx.globalAlpha = 0.08;
    ctx.fillRect(lo, 0, hi - lo, h);
    ctx.globalAlpha = 1;
  }
  ctx.strokeStyle = token("accent");
  ctx.lineWidth = Math.max(1, devicePixelRatio);
  ctx.setLineDash([4 * devicePixelRatio, 3 * devicePixelRatio]);
  for (const x of [lo, hi]) {
    ctx.beginPath();
    ctx.moveTo(x + 0.5, 0);
    ctx.lineTo(x + 0.5, h);
    ctx.stroke();
  }
  ctx.globalAlpha = 0.5;
  ctx.setLineDash([1 * devicePixelRatio, 3 * devicePixelRatio]);
  const c = Math.round(xOf(CENTRE_HZ, w)) + 0.5;
  ctx.beginPath();
  ctx.moveTo(c, 0);
  ctx.lineTo(c, h);
  ctx.stroke();
  ctx.restore();
}

function drawSpectrum(f: Frame) {
  const canvas = spectrumCanvas.value;
  const ctx = canvas?.getContext("2d");
  if (!canvas || !ctx) return;
  fit(canvas);
  const { width: w, height: h } = canvas;
  ctx.clearRect(0, 0, w, h);
  ctx.strokeStyle = token("border");
  ctx.lineWidth = 1;
  for (let db = DB_MIN; db <= DB_MAX; db += 20) {
    const y = Math.round(h - level(db) * h) + 0.5;
    ctx.beginPath();
    ctx.moveTo(0, y);
    ctx.lineTo(w, y);
    ctx.stroke();
  }
  drawBand(ctx, w, h, true);
  // One point per canvas pixel, between Mercury's bins (owner, 1 Dec: too blocky).
  const line = resample(windowBins(f.bins, f.sampleRate), w);
  ctx.strokeStyle = token("accent");
  ctx.lineWidth = Math.max(1, devicePixelRatio);
  ctx.lineJoin = "round";
  ctx.beginPath();
  line.forEach((db, x) => {
    const y = h - level(db) * h;
    if (x === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  });
  ctx.stroke();
}

/** The rows at the canvas's own width, before they are stretched to its height. */
const rowCanvas = document.createElement("canvas");

function drawWaterfall() {
  const canvas = waterfallCanvas.value;
  const ctx = canvas?.getContext("2d");
  if (!canvas || !ctx || !rows.length) return;
  fit(canvas);
  const { width: w, height: h } = canvas;
  if (rowCanvas.width !== w || rowCanvas.height !== ROWS) {
    rowCanvas.width = w;
    rowCanvas.height = ROWS;
  }
  const rctx = rowCanvas.getContext("2d");
  if (!rctx) return;
  const width = w;
  const { palette, brightness, contrast } = look.value;
  const lut = paletteLut(palette, channels("waterfall-low"), channels("waterfall-high"));
  const img = rctx.createImageData(width, ROWS);
  rows.forEach((bins, y) => {
    const row = resample(bins, width);
    for (let x = 0; x < width; x++) {
      const i = Math.round(adjust(level(row[x] ?? DB_MIN), brightness, contrast) * 255) * 3;
      const o = (y * width + x) * 4;
      img.data[o] = lut[i];
      img.data[o + 1] = lut[i + 1];
      img.data[o + 2] = lut[i + 2];
      img.data[o + 3] = 255;
    }
  });
  rctx.putImageData(img, 0, 0);
  // Rows are stretched to the canvas's height, smoothly, not as blocks.
  ctx.imageSmoothingEnabled = true;
  ctx.clearRect(0, 0, w, h);
  ctx.drawImage(rowCanvas, 0, 0, w, ROWS, 0, 0, w, h);
  drawBand(ctx, w, h, false);
}

function onFrame(f: Frame | null) {
  if (!active.value) return;
  if (!f) {
    drawing.value = false;
    rows.length = 0;
    clear();
    return;
  }
  drawing.value = true;
  if (frames++ % rowEvery(look.value.speed) === 0) {
    rows.unshift(Float32Array.from(windowBins(f.bins, f.sampleRate)));
    if (rows.length > ROWS) rows.length = ROWS;
  }
  const now = performance.now();
  if (reduceMotion.value && now - lastDraw < 1000) return;
  lastDraw = now;
  drawSpectrum(f);
  drawWaterfall();
}

function clear() {
  for (const c of [spectrumCanvas.value, waterfallCanvas.value]) c?.getContext("2d")?.clearRect(0, 0, c.width, c.height);
}

/** This spectrum's claim on the core's forwarding (spectrumDemand.ts). */
const me = Symbol("spectrum");
async function setForwarding(on: boolean) {
  error.value = await claimSpectrum(me, on);
}

watch(active, async (on) => {
  void setForwarding(on);
  frames = 0;
  if (!on) {
    rows.length = 0;
    drawing.value = false;
    clear();
  } else {
    await nextTick();
  }
});

const onVisibility = () => (pageVisible.value = document.visibilityState === "visible");
const onReduced = (e: MediaQueryListEvent) => (reduceMotion.value = e.matches);
let gone = false;
onMounted(async () => {
  document.addEventListener("visibilitychange", onVisibility);
  reduced.addEventListener("change", onReduced);
  const off = await listen<Frame | null>("mc://spectrum", (e) => onFrame(e.payload));
  // Unmounted while the listener was being set up: take it straight down.
  if (gone) return off();
  unlisten = off;
  if (active.value) void setForwarding(true);
});
onUnmounted(() => {
  gone = true;
  document.removeEventListener("visibilitychange", onVisibility);
  reduced.removeEventListener("change", onReduced);
  unlisten?.();
  void setForwarding(false);
});

/** Axis labels, drawn inside the canvases: kHz along the bottom (0 to 3 kHz,
 *  centred on 1.5 kHz), dB up the side. */
const AXIS_KHZ = ticks().map((t) => t.label);
const AXIS_DB = [-20, -70, -120];
</script>

<template>
  <div :class="['waterfall', { open, large }]">
    <div class="head">
      <span class="label">{{ t("strip.spectrum") }}</span>
      <span class="head-buttons">
        <button
          v-if="lookShown"
          :class="['quiet', 'small', 'wf-settings', { on: lookOpen }]"
          type="button"
          :aria-expanded="lookOpen"
          :aria-controls="lookId"
          :title="t('waterfall.settings')"
          @click="lookOpen = !lookOpen"
        >
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 6h5m4 0h7M4 12h9m4 0h3M4 18h3m4 0h9M9 4h4v4H9zM13 10h4v4h-4zM7 16h4v4H7z" /></svg>
          <span class="sr-only">{{ t("waterfall.settings") }}</span>
        </button>
        <button class="quiet wf-toggle small" :aria-expanded="open" :aria-controls="bodyId" @click="open = !open">
          {{ t(open ? "waterfall.hide" : "waterfall.show") }}
        </button>
      </span>
    </div>
    <Transition name="look-slide">
      <div v-if="lookShown && lookOpen" :id="lookId" class="look small" role="group" :aria-label="t('waterfall.settings')" @keydown="onLookKey">
        <label>
          {{ t("waterfall.speed") }}
          <select v-model="look.speed" class="wf-speed">
            <option v-for="s in SPEEDS" :key="s" :value="s">{{ t(`waterfall.speedOpt.${s}`) }}</option>
          </select>
        </label>
        <label>
          {{ t("waterfall.colours") }}
          <select v-model="look.palette" class="wf-palette">
            <option v-for="p in PALETTES" :key="p" :value="p">{{ t(`waterfall.palette.${p}`) }}</option>
          </select>
        </label>
        <label>
          {{ t("waterfall.brightness") }}
          <input v-model.number="look.brightness" class="wf-brightness" type="range" :min="BRIGHTNESS.min" :max="BRIGHTNESS.max" step="0.05" />
        </label>
        <label>
          {{ t("waterfall.contrast") }}
          <input v-model.number="look.contrast" class="wf-contrast" type="range" :min="CONTRAST.min" :max="CONTRAST.max" step="0.1" />
        </label>
        <button class="quiet small wf-reset" type="button" @click="look = readLook(null)">{{ t("waterfall.reset") }}</button>
      </div>
    </Transition>
    <div v-if="open" :id="bodyId" class="body">
      <!-- Not connected: the same panels, empty, with the reason over them (nothing is drawn that was not heard). -->
      <div :class="['panels', { idle: !up }]" :data-drawing="String(drawing)">
        <figure class="panel" :title="t('waterfall.spectrumAxis')">
          <canvas ref="spectrumCanvas" class="spectrum-canvas" role="img" :aria-label="t('waterfall.spectrumAria')"></canvas>
          <span v-if="!up" class="idle-note muted small wf-status" role="status">{{ t("waterfall.unavailable", { link: t(`telemetry.link.${link}`) }) }}</span>
          <span class="y mono" aria-hidden="true"><span v-for="d in AXIS_DB" :key="d">{{ d }}</span></span>
          <span class="x mono" aria-hidden="true"><span v-for="hz in AXIS_KHZ" :key="hz">{{ hz }}</span></span>
        </figure>
        <figure class="panel" :title="t('waterfall.waterfallAxis')">
          <canvas ref="waterfallCanvas" class="waterfall-canvas" role="img" :aria-label="t('waterfall.waterfallAria')"></canvas>
          <span class="x mono" aria-hidden="true"><span v-for="hz in AXIS_KHZ" :key="hz">{{ hz }}</span></span>
        </figure>
      </div>
      <p v-if="!up" class="muted small wf-how">{{ t(link === "unconfigured" ? "waterfall.howUnconfigured" : "waterfall.howLost") }}</p>
      <p v-if="error" class="err small" role="alert">{{ error }}</p>
    </div>
    <p v-else class="muted small closed-note" :title="up ? undefined : t(link === 'unconfigured' ? 'waterfall.howUnconfigured' : 'waterfall.howLost')">{{ up ? t("waterfall.closed") : t("strip.telemetryUnavailable") }}</p>
  </div>
</template>

<style scoped>
/* Compact, for the 60 px station strip: the label and Show/Hide on the left,
   then the spectrum and the waterfall, 40 px tall, axis labels drawn inside. */
.waterfall { display: flex; align-items: center; gap: var(--space); min-width: 0; height: 100%; }
.head { display: flex; flex-direction: column; align-items: flex-start; gap: 2px; }
.waterfall:not(.open) { flex-direction: row; }
.closed-note, .wf-status { margin: 0; white-space: nowrap; }
.panels { display: flex; gap: 6px; }
.panels.idle canvas { opacity: 0.55; }
.idle-note { position: absolute; inset: 0; display: grid; place-items: center; text-align: center; pointer-events: none; padding: 0 8px; }
.panel { position: relative; margin: 0; width: 200px; height: 44px; }
canvas { width: 100%; height: 100%; display: block; background: var(--canvas); border: 1px solid var(--border); border-radius: 4px; box-sizing: border-box; }
/* The station home's form: the panels stacked, the full width of the card. */
.waterfall.large { flex-direction: column; align-items: stretch; height: auto; }
.waterfall.large .head { flex-direction: row; align-items: center; justify-content: space-between; }
/* Spectrum and waterfall side by side, each half the card (owner, 2 Dec); stacked when narrow. */
.waterfall.large .panels { flex-direction: row; gap: 8px; }
.waterfall.large .panel { flex: 1 1 0; min-width: 0; width: auto; height: 150px; }
@media (max-width: 700px) {
  .waterfall.large .panels { flex-direction: column; }
  .waterfall.large .panel { flex: none; width: 100%; }
}
.waterfall.large .x, .waterfall.large .y { font-size: 10px; }
.head-buttons { display: inline-flex; align-items: center; gap: 4px; }
.wf-settings { padding: 0 6px; }
.wf-settings svg { width: 16px; height: 16px; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; }
.wf-settings.on { color: var(--accent); }
/* The look's small slide-down, under the header (owner, 1 Dec). */
.look {
  display: flex; flex-wrap: wrap; align-items: end; gap: 6px 16px; margin: 6px 0 8px; padding: 8px 10px;
  color: var(--text-2); background: var(--raised); border: 1px solid var(--border); border-radius: 8px; overflow: hidden;
}
.look-slide-enter-active, .look-slide-leave-active { transition: max-height 160ms ease-out, opacity 160ms ease-out; max-height: 160px; }
.look-slide-enter-from, .look-slide-leave-to { max-height: 0; opacity: 0; }
@media (prefers-reduced-motion: reduce) {
  .look-slide-enter-active, .look-slide-leave-active { transition: none; }
}
.look label { display: grid; gap: 2px; }
.look input[type="range"] { width: 120px; }
.x, .y { position: absolute; pointer-events: none; font-size: 9px; line-height: 1; color: var(--text-2); opacity: 0.85; }
.x { left: 3px; right: 3px; bottom: 2px; display: flex; justify-content: space-between; }
.y { top: 2px; bottom: 12px; left: 3px; display: flex; flex-direction: column; justify-content: space-between; }
</style>
