// Small chat preferences kept on this computer (not in the station's database):
// spell check as you type. On by default; the webview's own dictionary does the
// work, so nothing is sent anywhere.
import { ref, watch } from "vue";

const KEY = "mc.spellcheck";

export const spellcheck = ref(
  (() => {
    try {
      return localStorage.getItem(KEY) !== "0";
    } catch {
      return true;
    }
  })(),
);
watch(spellcheck, (v) => {
  try {
    localStorage.setItem(KEY, v ? "1" : "0");
  } catch {
    // Storage may be unavailable: the choice then lasts for this run only.
  }
});
