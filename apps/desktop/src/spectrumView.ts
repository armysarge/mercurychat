// What part of Mercury's spectrum is shown, and how it is drawn (owner,
// 1 Dec): 0 to 3 kHz of audio, centred on 1.5 kHz where Mercury's signals
// sit, interpolated to the canvas's own pixels (Mercury sends a few hundred
// bins at most), with the bandwidth in use marked.

/** Mercury's signals are centred here, in audio Hz. */
export const CENTRE_HZ = 1500;
/** The audio shown: centred on CENTRE_HZ. */
export const SPAN_HZ: [number, number] = [0, 3000];

/** The x of `hz` across a canvas `width` wide. */
export function xOf(hz: number, width: number): number {
  return ((hz - SPAN_HZ[0]) / (SPAN_HZ[1] - SPAN_HZ[0])) * width;
}

/** The bins inside the window. `bins` span 0 to sampleRate / 2. */
export function windowBins(bins: ArrayLike<number>, sampleRate: number): number[] {
  const n = bins.length;
  if (n < 2 || !(sampleRate > 0)) return Array.from(bins);
  const hzPerBin = sampleRate / 2 / (n - 1);
  const lo = Math.max(0, Math.floor(SPAN_HZ[0] / hzPerBin));
  const hi = Math.min(n - 1, Math.ceil(SPAN_HZ[1] / hzPerBin));
  return Array.from(bins).slice(lo, hi + 1);
}

/** `values` stretched to `width` points, linearly between neighbours. */
export function resample(values: ArrayLike<number>, width: number): Float32Array {
  const out = new Float32Array(Math.max(0, width));
  const n = values.length;
  if (!n || !width) return out;
  if (n === 1 || width === 1) return out.fill(values[0]);
  for (let x = 0; x < width; x++) {
    const pos = (x / (width - 1)) * (n - 1);
    const i = Math.min(n - 2, Math.floor(pos));
    const f = pos - i;
    out[x] = values[i] + (values[i + 1] - values[i]) * f;
  }
  return out;
}

/** The bandwidth's low and high edges, in audio Hz, around CENTRE_HZ. */
export function bandEdges(bandwidthHz: number): [number, number] {
  return [CENTRE_HZ - bandwidthHz / 2, CENTRE_HZ + bandwidthHz / 2];
}

/** Axis labels every 500 Hz across the window. */
export function ticks(): { hz: number; label: string }[] {
  const out = [];
  for (let hz = SPAN_HZ[0]; hz <= SPAN_HZ[1]; hz += 500) out.push({ hz, label: hz === 0 ? "0" : `${hz / 1000}k` });
  return out;
}

/** The bandwidth in Hz from the session's token ("2300" or "BW2300"); Mercury's
 *  default BW2300 when there is none or it cannot be read. */
export function bandwidthHz(token: string | null | undefined): number {
  const hz = Number.parseInt((token ?? "").replace(/^BW/i, ""), 10);
  return hz > 0 && hz <= SPAN_HZ[1] ? hz : 2300;
}
