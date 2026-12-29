import type { Item } from "./timeline";

const NONE: readonly number[] = [];

/** The IDs of the bots that answer, or have answered, among `items`. */
export function answering(items: readonly Item[]): ReadonlySet<number> {
  const ids = new Set<number>();
  for (const item of items) {
    // A turn shows its reply, or without a word only its steps or images.
    if (
      item.type === "reply" ||
      item.type === "tool" ||
      item.type === "images"
    ) {
      ids.add(Number(item.botId));
    } else if (item.type === "notice" && item.direction === "out") {
      ids.add(Number(item.by));
    }
  }
  return ids;
}

/**
 * The bots seen answering in chats they are not part of, by chat. Held above
 * the chats, for this page and one paired engine only, so a guest stays known
 * when the messages it wrote are no longer loaded.
 */
export class ChatGuests {
  readonly #chats = new Map<bigint, readonly number[]>();

  /** The IDs of the guests of `sessionId`: the same list until one is new. */
  get(sessionId: bigint): readonly number[] {
    return this.#chats.get(sessionId) ?? NONE;
  }

  /** Adds `ids` to the guests of `sessionId`, and returns them all. */
  add(sessionId: bigint, ids: Iterable<number>): readonly number[] {
    const known = this.get(sessionId);
    const added = [...new Set(ids)].filter((id) => !known.includes(id));
    if (added.length === 0) {
      return known;
    }
    const all = [...known, ...added];
    this.#chats.set(sessionId, all);
    return all;
  }
}
