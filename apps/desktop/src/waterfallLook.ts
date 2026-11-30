// How the waterfall looks (owner, 30 Nov): its scroll speed, its colours, and
// brightness and contrast to make weak signals stand out. The spectrum comes
// at most 5 frames a second (src-tauri spectrum.rs); slower speeds keep one
// frame in every few as a waterfall row. Kept per computer, in local storage.

export const SPEEDS = ["slow", "medium", "fast"] as const;
export type Speed = (typeof SPEEDS)[number];

/** "theme" runs between the theme's own two waterfall colours. */
export const PALETTES = ["theme", "classic", "heat", "greyscale", "viridis"] as const;
export type Palette = (typeof PALETTES)[number];

export type Look = { speed: Speed; palette: Palette; brightness: number; contrast: number };

export const DEFAULT_LOOK: Look = { speed: "fast", palette: "theme", brightness: 0, contrast: 1 };
export const BRIGHTNESS = { min: -0.5, max: 0.5 } as const;
export const CONTRAST = { min: 0.5, max: 3 } as const;

/** Keep one frame in this many as a waterfall row. */
export function rowEvery(speed: Speed): number {
  return speed === "slow" ? 5 : speed === "medium" ? 2 : 1;
}

const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

/** A level from 0 to 1 after contrast (around the middle) and brightness. */
export function adjust(v: number, brightness: number, contrast: number): number {
  return clamp((v - 0.5) * contrast + 0.5 + brightness, 0, 1);
}

type Rgb = [number, number, number];
const STOPS: Record<Exclude<Palette, "theme">, Rgb[]> = {
  classic: [[0, 0, 0], [0, 0, 160], [0, 180, 255], [255, 230, 0], [255, 40, 0]],
  heat: [[0, 0, 0], [160, 0, 0], [255, 120, 0], [255, 230, 80], [255, 255, 255]],
  greyscale: [[0, 0, 0], [255, 255, 255]],
  // Viridis, readable with the common forms of colour blindness.
  viridis: [[68, 1, 84], [59, 82, 139], [33, 145, 140], [94, 201, 98], [253, 231, 37]],
};

/** 256 colours (r, g, b each) for levels 0 to 255. */
export function paletteLut(palette: Palette, low: Rgb, high: Rgb): Uint8ClampedArray {
  const stops = palette === "theme" ? [low, high] : STOPS[palette];
  const out = new Uint8ClampedArray(256 * 3);
  for (let i = 0; i < 256; i++) {
    const pos = (i / 255) * (stops.length - 1);
    const k = Math.min(stops.length - 2, Math.floor(pos));
    const f = pos - k;
    for (let c = 0; c < 3; c++) out[i * 3 + c] = Math.round(stops[k][c] + (stops[k + 1][c] - stops[k][c]) * f);
  }
  return out;
}

/** A stored look, with anything unknown or out of range made good. */
export function readLook(text: string | null): Look {
  let v: Partial<Record<keyof Look, unknown>> = {};
  try {
    v = text ? JSON.parse(text) : {};
  } catch {
    v = {};
  }
  const num = (x: unknown, d: number, r: { min: number; max: number }) =>
    typeof x === "number" && Number.isFinite(x) ? clamp(x, r.min, r.max) : d;
  return {
    speed: SPEEDS.includes(v.speed as Speed) ? (v.speed as Speed) : DEFAULT_LOOK.speed,
    palette: PALETTES.includes(v.palette as Palette) ? (v.palette as Palette) : DEFAULT_LOOK.palette,
    brightness: num(v.brightness, DEFAULT_LOOK.brightness, BRIGHTNESS),
    contrast: num(v.contrast, DEFAULT_LOOK.contrast, CONTRAST),
  };
}
