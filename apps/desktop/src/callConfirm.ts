// Asking before a call goes on the air (owner, 9 Dec 2026: "Confirm every
// Call"). Every way a call starts (the chat header's Call, the station menu's
// Call and Ping) asks here first; picking a station only opens its chat.
// "Don't ask again" is kept only when the operator goes ahead.

export type CallKind = "call" | "ping";

export interface CallQuestion {
  kind: CallKind;
  peer: string;
}

export interface CallAnswer {
  go: boolean;
  dontAsk: boolean;
}

export interface ConfirmDeps {
  /** Whether to ask at all (the operator's setting). */
  ask: () => boolean;
  /** Shows the question and waits for its answer. */
  show: (q: CallQuestion) => Promise<CallAnswer>;
  /** "Don't ask again". */
  stopAsking: () => void;
}

/** Whether the call may go: true at once when asking is off. */
export async function confirmCall(kind: CallKind, peer: string, deps: ConfirmDeps): Promise<boolean> {
  if (!deps.ask()) return true;
  const a = await deps.show({ kind, peer });
  if (a.go && a.dontAsk) deps.stopAsking();
  return a.go;
}

/** The question's words, by kind. */
export function confirmKeys(kind: CallKind): { title: string; body: string; go: string } {
  return { title: `callConfirm.${kind}.title`, body: `callConfirm.${kind}.body`, go: `callConfirm.${kind}.go` };
}

/**
 * Whether a question still open should be answered Cancel: a link has
 * started (another station called us, say), so asking to call is moot.
 */
export function linkStarted(modemState: string): boolean {
  return modemState === "calling" || modemState === "negotiating" || modemState === "connected";
}
