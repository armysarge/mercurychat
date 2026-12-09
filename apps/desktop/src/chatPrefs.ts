// Small chat preferences kept on this computer (not in the station's database):
// spell check as you type (the webview's own dictionary does the work, so
// nothing is sent anywhere), and whether "is typing" goes out. Both on by default.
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

const TYPING_KEY = "mc.typing";

/** Send "is typing" to a linked station (chat extras): on by default, as in VarAC. */
export const sendTyping = ref(
  (() => {
    try {
      return localStorage.getItem(TYPING_KEY) !== "0";
    } catch {
      return true;
    }
  })(),
);
watch(sendTyping, (v) => {
  try {
    localStorage.setItem(TYPING_KEY, v ? "1" : "0");
  } catch {
    // As above: for this run only.
  }
});
