// Errors from the core can carry a log tail after their first line (a modem
// that would not start, say). The window shows the first line; the rest is
// behind "Details" (components/MoreDetails.vue).

/** The first line, without a closing full stop: what a banner says. */
export function summaryLine(s: string): string {
  const first = s.split("\n").map((l) => l.trim()).find(Boolean) ?? s.trim();
  return first.replace(/\.$/, "");
}

/** Whether the text says more than its summary line. */
export function hasMore(s: string): boolean {
  return s.trim() !== summaryLine(s) && s.trim() !== `${summaryLine(s)}.`;
}
