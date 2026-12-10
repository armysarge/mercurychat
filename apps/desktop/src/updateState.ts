// The updater's status in the window (U1): read from the shell at start, then
// kept up to date by its `update-status` event. Check now, the daily-check
// switch and Install now go to the shell's own commands (updates.rs).
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { ref } from "vue";
import { describeError } from "./api";
import { blockerOf, coreStoppedReason, type UpdateStatus } from "./updates";
import { t } from "./i18n";

export const update = ref<UpdateStatus | null>(null);

const DISMISS_KEY = "mc.updateDismissed";
/** The version Later was chosen for: its notice stays hidden. */
export const dismissed = ref<string | null>(
  (() => {
    try {
      return localStorage.getItem(DISMISS_KEY);
    } catch {
      return null;
    }
  })(),
);

let started = false;
export async function startUpdates() {
  if (started) return;
  started = true;
  await listen<UpdateStatus>("update-status", (e) => {
    update.value = e.payload;
  });
  try {
    update.value = await invoke<UpdateStatus>("update_status");
  } catch {
    // The shell starts the updater with the core: before that there is nothing to show.
  }
}

/** Check now; a failure is the status's own (state "failed"). */
export async function checkNow() {
  try {
    update.value = await invoke<UpdateStatus>("update_check");
  } catch (e) {
    console.warn("update check:", describeError(e));
  }
}

export async function setUpdateChecks(enabled: boolean): Promise<string> {
  try {
    update.value = await invoke<UpdateStatus>("update_set_enabled", { enabled });
    return "";
  } catch (e) {
    return describeError(e);
  }
}

/** Install now: on success MercuryChat closes into the installer. The
 *  refusal in words otherwise ("Not during a call or a link."). */
export async function installNow(): Promise<string> {
  try {
    await invoke("update_install");
    return "";
  } catch (e) {
    const raw = typeof e === "string" ? e : describeError(e);
    const stopped = coreStoppedReason(raw);
    if (stopped !== null) return t("updates.coreStopped", { reason: stopped });
    const why = blockerOf(raw);
    if (why === "nothingToInstall") return t("updates.nothingToInstall");
    if (why) return t(`updates.blocked.${why}`);
    return t("updates.installFailed", { reason: raw });
  }
}

export function later(version: string) {
  dismissed.value = version;
  try {
    localStorage.setItem(DISMISS_KEY, version);
  } catch {
    // For this run only.
  }
}
