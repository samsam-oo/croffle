/**
 * How many new messages wait unread in each chat. Counted on this page only,
 * from what arrives after the first replay. Only the total goes to the app.
 */
import {
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useMemo,
  useState,
  useSyncExternalStore,
} from "react";

import { setUnreadCount } from "../../nativeNotifications";
import type { ChatEvent, Engine } from "../connection";
import type { SharedThread } from "../people/threads";
import type { Explorer } from "./explorer";

type Counts = ReadonlyMap<number, number>;

const NONE: Counts = new Map();

/** Words to show, not white space alone. */
const WORDS = /\S/u;

/**
 * Whether `event` completes a message to read: a user's from another device,
 * images a bot sent, which stand on their own among its words, or a reply,
 * whose last piece alone is `assistant`. A reply that said
 * nothing shows nothing; one stored in several pieces, the one `before`
 * being such a piece, has words even if its last has none.
 */
function isIncoming(
  event: ChatEvent,
  before: ChatEvent | undefined,
  deviceId: bigint,
): boolean {
  switch (event.kind) {
    case "user":
      return event.actorId !== deviceId;
    case "assistant_images":
      return true;
    case "assistant":
      return WORDS.test(event.text) || before?.kind === "assistant_part";
    default:
      return false;
  }
}

/**
 * Counts from the shared log, as an external store for useSyncExternalStore:
 * only a changed count renders, not every piece of a streaming reply.
 */
class UnreadCounts {
  #counts = NONE;
  /** The generation of the log counted, or null before the first. */
  #log: number | null = null;
  /** Newest event looked at, or null until the first replay is complete. */
  #cursor: bigint | null = null;
  #readingId: number | null = null;
  readonly #listeners = new Set<() => void>();

  readonly subscribe = (listener: () => void): (() => void) => {
    if (this.#listeners.size === 0) {
      document.addEventListener("visibilitychange", this.#look);
    }
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
      if (this.#listeners.size === 0) {
        document.removeEventListener("visibilitychange", this.#look);
      }
    };
  };

  readonly getSnapshot = (): Counts => this.#counts;

  /**
   * Counts what is new in `events`, as `Engine` has them, while chat
   * `readingId` shows. Following the same ones again changes nothing.
   */
  follow(
    events: readonly ChatEvent[],
    deviceId: bigint,
    log: number,
    tail: bigint | null,
    readingId: number | null,
  ): void {
    this.#readingId = readingId;
    let counts = this.#counts;
    if (log !== this.#log) {
      this.#log = log;
      this.#cursor = null;
      counts = NONE;
    }
    const seen = this.#cursor;
    if (tail !== null) {
      this.#cursor = events.at(-1)?.cursor ?? seen ?? 0n;
    }
    if (seen !== null) {
      let next: Map<number, number> | null = null;
      for (let index = events.length - 1; index >= 0; index -= 1) {
        const event = events[index];
        if (event === undefined || event.cursor <= seen) {
          break;
        }
        if (isIncoming(event, events[index - 1], deviceId)) {
          next ??= new Map(counts);
          const id = Number(event.sessionId);
          next.set(id, (next.get(id) ?? 0) + 1);
        }
      }
      counts = next ?? counts;
    }
    this.#publish(counts);
  }

  readonly #look = (): void => {
    this.#publish(this.#counts);
  };

  /** Shows `counts`, without the chat being read unless the page is hidden. */
  #publish(counts: Counts): void {
    const id = this.#readingId;
    let next = counts;
    if (
      id !== null &&
      counts.has(id) &&
      document.visibilityState !== "hidden"
    ) {
      const rest = new Map(counts);
      rest.delete(id);
      next = rest;
    }
    // A message read as it arrives changes nothing to show.
    if (next === this.#counts || (next.size === 0 && this.#counts.size === 0)) {
      return;
    }
    this.#counts = next;
    for (const listener of this.#listeners) {
      listener();
    }
  }
}

/**
 * New messages per chat ID, without chats that have none. The first replay
 * after pairing or loading the page is history and counts as read; what a
 * reconnect brings is new. Counts start over with the log. Chat `readingId`,
 * the one whose conversation is on the screen, or null, is read while the
 * page is visible.
 */
export function useUnread(
  {
    events,
    deviceId,
    log = 0,
    tail = 0n,
  }: Pick<Engine, "events" | "deviceId" | "log" | "tail">,
  readingId: number | null,
): ReadonlyMap<number, number> {
  const [unread] = useState(() => new UnreadCounts());
  // Before the browser paints, so an opened chat never shows its old count.
  useLayoutEffect(() => {
    unread.follow(events, deviceId, log, tail, readingId);
  }, [unread, events, deviceId, log, tail, readingId]);
  return useSyncExternalStore(unread.subscribe, unread.getSnapshot);
}

/** Count each listed chat once, before search, folder disclosure or paging. */
export function useUnreadBadge(
  enabled: boolean | undefined,
  chats: Explorer["chats"],
  unread: Counts,
  shared: readonly SharedThread[] | undefined,
): void {
  const sharedTotal = useMemo(() => {
    if (!enabled || shared === undefined) return 0;
    let count = 0;
    for (const thread of shared) count += thread.unread;
    return count;
  }, [enabled, shared]);
  const total = useMemo(() => {
    if (!enabled) return 0;
    let count = sharedTotal;
    for (const [id, messages] of unread) {
      if (chats.has(id)) count += messages;
    }
    return count;
  }, [enabled, chats, unread, sharedTotal]);

  useEffect(() => {
    if (enabled !== undefined) setUnreadCount(total);
  }, [enabled, total]);

  // A push may have changed the icon without changing any of the rows.
  const native = enabled !== undefined;
  const sync = useEffectEvent(() => {
    setUnreadCount(total);
  });
  useEffect(() => {
    if (!native) return;
    const resume = () => {
      if (document.visibilityState === "visible") sync();
    };
    window.addEventListener("focus", resume);
    window.addEventListener("pageshow", resume);
    document.addEventListener("visibilitychange", resume);
    return () => {
      window.removeEventListener("focus", resume);
      window.removeEventListener("pageshow", resume);
      document.removeEventListener("visibilitychange", resume);
      setUnreadCount(0);
    };
  }, [native]);
}
