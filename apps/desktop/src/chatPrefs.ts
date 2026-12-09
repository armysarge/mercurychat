// Small chat preferences kept on this computer (not in the station's database):
// spell check as you type (the webview's own dictionary does the work, so
// nothing is sent anywhere), whether "is typing" goes out, and whether Call
// and Ping ask first. All on by default.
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

const ASK_KEY = "mc.askBeforeCall";

/** Ask before Call and Ping go on the air (owner, 9 Dec 2026): on by default. */
export const askBeforeCall = ref(
  (() => {
    try {
      return localStorage.getItem(ASK_KEY) !== "0";
    } catch {
      return true;
    }
  })(),
);
watch(askBeforeCall, (v) => {
  try {
    localStorage.setItem(ASK_KEY, v ? "1" : "0");
  } catch {
    // As above: for this run only.
  }
});
