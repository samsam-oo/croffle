import type { Item } from "./api";

/** The chat page an item belongs to; null for one of no particular chat. */
export function chatOf({ kind, room, session }: Item): string | null {
  if (kind === "friend" || kind === "vault" || session === "0") return null;
  return room === null ? session : `shared/${room}`;
}

/**
 * The item that the open page is there for: `route` is its chat page, with
 * the message at `cursor`, and `opened` what the list opened it for. After a
 * reload only the address is left of that, and a newer reply takes the place
 * of the one opened, so the closest item of the same chat has to do.
 */
export function chosenItem(
  items: readonly Item[],
  route: string | null,
  cursor: bigint | null,
  opened: Pick<Item, "kind" | "target"> | null,
): Item | null {
  if (route === null) return null;
  let best: Item | null = null;
  let closest = 0;
  for (const item of items) {
    const same = item.kind === opened?.kind && item.target === opened.target;
    if (item.kind === "friend") {
      if (same && route === "people") return item;
      continue;
    }
    if (chatOf(item) !== route) continue;
    const close =
      1 +
      (item.pending ? 1 : 0) +
      (same ? 2 : 0) +
      (cursor !== null && item.cursor === String(cursor) ? 4 : 0);
    if (close > closest) {
      best = item;
      closest = close;
    }
  }
  return best;
}
