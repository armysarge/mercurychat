// Settings → This computer, and the tray's tooltip (A1, start with the computer
// and the tray, 9 Dec 2026). Pure, so node can test it (scripts/desktop.test.mjs).

/** What the shell's `desktop_prefs_load` / `desktop_prefs_save` say is true now. */
export interface DesktopView {
  startWithComputer: boolean;
  background: boolean;
  closeToTray: boolean;
}

/** A background start needs the sign-in start: without it, it is off. */
export function normalise(v: DesktopView): DesktopView {
  return { ...v, background: v.startWithComputer && v.background };
}

/** The longest tooltip the shell accepts, in characters. */
const MAX = 200;

/** "MercuryChat · <call> · <mode>", or just the app's name with no station. */
export function trayTooltip(call: string | null, mode: string): string {
  const text = call ? `MercuryChat · ${call} · ${mode}` : "MercuryChat";
  return [...text].slice(0, MAX).join("");
}
