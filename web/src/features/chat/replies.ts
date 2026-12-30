/**
 * The message each unsent draft answers, by its cursor, in the memory of this
 * page only. A draft without text may answer one too.
 */
class Replies {
  readonly #chats = new Map<bigint, bigint>();
  readonly #listeners = new Set<() => void>();

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  /** What the draft of `chat` answers, 0 for none. */
  get(chat: bigint): bigint {
    return this.#chats.get(chat) ?? 0n;
  }

  /** Has the draft of `chat` answer the message at `cursor`, 0 for none. */
  set(chat: bigint, cursor: bigint): void {
    if (cursor === this.get(chat)) {
      return;
    }
    if (cursor === 0n) {
      this.#chats.delete(chat);
    } else {
      this.#chats.set(chat, cursor);
    }
    for (const listener of this.#listeners) {
      listener();
    }
  }
}

const stores = new WeakMap<Map<bigint, string>, Replies>();

/**
 * What the unsent `texts` answer, by the same chats; it lasts as long as that
 * map.
 */
export function repliesOf(texts: Map<bigint, string>): Replies {
  let store = stores.get(texts);
  if (store === undefined) {
    store = new Replies();
    stores.set(texts, store);
  }
  return store;
}
