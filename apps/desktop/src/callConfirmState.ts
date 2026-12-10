// The ask-before-calling question in the window (callConfirm.ts): one at a
// time; CallConfirm.vue shows it, and every Call and Ping waits on it.
import { reactive } from "vue";
import { confirmCall, type CallAnswer, type CallKind } from "./callConfirm";
import { askBeforeCall } from "./chatPrefs";

export const callAsk = reactive({ open: false, kind: "call" as CallKind, peer: "", dontAsk: false });
let answer: ((a: CallAnswer) => void) | null = null;

/** The operator's answer: Call (or Ping), or Cancel (also Escape and a click outside). */
export function answerCall(go: boolean) {
  const reply = answer;
  answer = null;
  callAsk.open = false;
  reply?.({ go, dontAsk: callAsk.dontAsk });
}

/** Whether a call (or a ping) to `peer` may go: asks first unless the operator said not to. */
export const askToCall = (kind: CallKind, peer: string) =>
  confirmCall(kind, peer, {
    ask: () => askBeforeCall.value,
    show: (q) =>
      new Promise<CallAnswer>((resolve) => {
        // A question still open is answered Cancel by a newer one.
        answerCall(false);
        Object.assign(callAsk, { open: true, kind: q.kind, peer: q.peer, dontAsk: false });
        answer = resolve;
      }),
    stopAsking: () => {
      askBeforeCall.value = false;
    },
  });
