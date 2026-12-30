import { MAX_QUOTES, type ChatEvent, type Quote } from "../connection";
import { messageAt } from "./linked";
import type { Item } from "./timeline";

/** A message that others answer; null once it no longer shows. */
export type Known = Omit<Quote, "cursor"> | null;

const NONE: ReadonlyMap<bigint, Known> = new Map();

/** The messages among `items`, the timeline of `events`, that `cursors` name. */
export function loadedQuotes(
  items: readonly Item[],
  events: readonly ChatEvent[],
  cursors: readonly bigint[],
): ReadonlyMap<bigint, Known> {
  if (cursors.length === 0) {
    return NONE;
  }
  const first = events[0]?.cursor ?? 0n;
  const found = new Map<bigint, Known>();
  for (const cursor of cursors) {
    const item = cursor < first ? null : messageAt(items, events, cursor);
    switch (item?.type) {
      case "user":
      case "import_user":
      case "import_assistant":
      case "images":
      case "reply":
        found.set(cursor, {
          role:
            item.type === "user" || item.type === "import_user"
              ? "user"
              : "assistant",
          botId: item.botId,
          text: item.text,
          imageCount: item.type === "reply" ? 0 : item.images,
          fileCount: item.type === "user" ? item.files : 0,
        });
    }
  }
  return found;
}

/**
 * The messages that others answer and that are not loaded, as the engine told
 * of them, per chat. Each is asked for once, unless that failed.
 */
export class Quotes {
  readonly #known = new Map<bigint, ReadonlyMap<bigint, Known>>();
  /** Those on their way. */
  readonly #asked = new Map<bigint, Set<bigint>>();
  readonly #listeners = new Set<() => void>();

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  /** What is known in that chat; another map once there is more. */
  of(sessionId: bigint): ReadonlyMap<bigint, Known> {
    return this.#known.get(sessionId) ?? NONE;
  }

  /**
   * Has `read` get the messages at `cursors`, but for those known or on their
   * way. One that fails is on its way no more, and can be asked for again.
   */
  load(
    sessionId: bigint,
    cursors: readonly bigint[],
    read: (
      sessionId: bigint,
      cursors: readonly bigint[],
    ) => Promise<readonly Quote[]>,
  ): void {
    const known = this.of(sessionId);
    const asked = this.#asked.get(sessionId) ?? new Set<bigint>();
    this.#asked.set(sessionId, asked);
    const wanted = cursors.filter(
      (cursor) => !known.has(cursor) && !asked.has(cursor),
    );
    for (let at = 0; at < wanted.length; at += MAX_QUOTES) {
      const batch = wanted.slice(at, at + MAX_QUOTES);
      for (const cursor of batch) asked.add(cursor);
      read(sessionId, batch).then(
        (quotes) => {
          for (const cursor of batch) asked.delete(cursor);
          // Forgotten meanwhile, what it says may be out of date.
          if (this.#asked.get(sessionId) !== asked) return;
          const next = new Map(this.of(sessionId));
          for (const cursor of batch) next.set(cursor, null);
          for (const quote of quotes) next.set(quote.cursor, quote);
          this.#known.set(sessionId, next);
          this.#tell();
        },
        () => {
          for (const cursor of batch) asked.delete(cursor);
        },
      );
    }
  }

  /** Lets go of a chat's messages, some of which may show no longer. */
  forget(sessionId: bigint): void {
    this.#known.delete(sessionId);
    this.#asked.delete(sessionId);
    this.#tell();
  }

  #tell(): void {
    for (const listener of this.#listeners) {
      listener();
    }
  }
}
