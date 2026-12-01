// The counters beside Heard, Broadcasts and Chats (owner, 1 Dec): what arrived
// while that item was not open. Opening it clears its counter; nothing is
// counted while it is open. Heard counts stations (heard again is still one),
// Broadcasts each broadcast once (not its later S/N), Chats each received
// message once (not one in the conversation on screen). No Vue here: the store
// wraps it, so these rules are tested on their own.

export type BadgeItem = "heard" | "broadcasts" | "chats";

/** What a counter keeps at most: shown as "99+" past 99. */
const MAX = 100;
/** Broadcasts and messages already counted or seen, remembered this long. */
const ONCE_MAX = 1000;

export class Badges {
  /** Callsigns, broadcast ids and message ids not yet seen, per item. */
  private unseen: Record<BadgeItem, string[]> = { heard: [], broadcasts: [], chats: [] };
  private open: Record<BadgeItem, boolean> = { heard: false, broadcasts: false, chats: false };
  /** Broadcasts and messages met before, counted or seen: a later update of
   *  one (its S/N, its state) is not news. Stations are news each time. */
  private met = new Set<string>();

  /** The item is on screen (`on`) or not; on screen clears its counter. */
  setOpen(item: BadgeItem, on: boolean) {
    this.open[item] = on;
    if (on) this.unseen[item] = [];
  }

  count(item: BadgeItem): number {
    return this.unseen[item].length;
  }

  stationHeard(callsign: string) {
    this.note("heard", callsign);
  }

  broadcastHeard(id: string) {
    if (this.firstTime(`b:${id}`)) this.note("broadcasts", id);
  }

  /** A message received; `onScreen`: its conversation is the one shown. */
  messageReceived(id: string, onScreen: boolean) {
    if (this.firstTime(`m:${id}`) && !onScreen) this.note("chats", id);
  }

  /** Another station: nothing it had counted is news to this one. */
  clearAll() {
    this.unseen = { heard: [], broadcasts: [], chats: [] };
  }

  private firstTime(key: string): boolean {
    if (this.met.has(key)) return false;
    if (this.met.size >= ONCE_MAX) this.met.delete(this.met.values().next().value as string);
    this.met.add(key);
    return true;
  }

  private note(item: BadgeItem, key: string) {
    const list = this.unseen[item];
    if (this.open[item] || list.includes(key) || list.length >= MAX) return;
    list.push(key);
  }
}

/** A counter's text: nothing at 0, "99+" past 99. */
export function badgeText(n: number): string {
  return n <= 0 ? "" : n > 99 ? "99+" : String(n);
}
