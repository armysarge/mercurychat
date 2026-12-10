// Updates in the window (U1, 9 Dec 2026): the shell checks GitHub and, on
// Windows, installs only when the core says the station is idle; this is
// what the window says about it. Pure, so node can test it
// (scripts/updates.test.mjs).

/** The shell's states (src-tauri/src/updates.rs `State`), in its order. */
export const UPDATE_STATES = ["idle", "checking", "upToDate", "available", "downloading", "ready", "failed"] as const;
export type UpdateState = (typeof UPDATE_STATES)[number];

/** Why the core says an install must wait (`updates.blocked.*`), in its order. */
export const BLOCKERS = ["link", "waiting", "tuning", "transmitting", "beaconSoon"] as const;
export type Blocker = (typeof BLOCKERS)[number];

/** What the shell's `update_status` and `update-status` event carry. */
export interface UpdateStatus {
  current: string;
  state: UpdateState;
  version: string | null;
  lastCheckUtc: string | null;
  /** This build installs updates itself (Windows); elsewhere it is a notice. */
  canInstall: boolean;
  enabled: boolean;
  error: string | null;
}

/** The words for the state, or null before any check. */
export function statusKey(s: UpdateStatus): string | null {
  return s.state === "idle" ? null : `updates.state.${s.state}`;
}

/** The notice shows a downloaded update (Windows) or a new version (Linux),
 *  unless Later was chosen for that version. */
export function noticeShown(s: UpdateStatus, dismissed: string | null): boolean {
  if (!s.version || s.version === dismissed) return false;
  return s.canInstall ? s.state === "ready" : s.state === "available";
}

/** An install refusal the window has words for; null: show it as it is. */
export function blockerOf(err: string): Blocker | "nothingToInstall" | null {
  if (err === "updates.nothingToInstall") return "nothingToInstall";
  const m = /^updates\.blocked\.(\w+)$/.exec(err);
  return m && (BLOCKERS as readonly string[]).includes(m[1]) ? (m[1] as Blocker) : null;
}

/** Install now's error when the installer did not start after radio control
 *  was stopped for it (src-tauri updates.rs `STOPPED_PREFIX`): the reason,
 *  or null for any other error. */
export function coreStoppedReason(err: string): string | null {
  const prefix = "updates.coreStopped:";
  return err.startsWith(prefix) ? err.slice(prefix.length) : null;
}
