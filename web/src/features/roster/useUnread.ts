/**
 * How many new messages wait unread in each chat. Counted on this page only,
 * from what arrives after the first replay, until read here or, as the log
 * tells, on another of the account's devices. Only the total goes to the app.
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
import {
  type ChatEvent,
  type Engine,
  isShownPost,
  readMark,
} from "../connection";
import type { SharedThread } from "../people/threads";
import type { Explorer } from "./explorer";

type Counts = ReadonlyMap<number, number>;

const NONE: Counts = new Map();

/** Who the user is in a room, and the number of the last post before that. */
interface RoomSeat {
  readonly me: string;
  readonly joinedAfter: number;
}

/** By the chat of each room. */
export type RoomSeats = ReadonlyMap<number, RoomSeat>;

const NO_SEATS: RoomSeats = new Map();

/** The seats of those `threads` whose posts are in the log. */
export function roomSeats(threads: readonly SharedThread[]): RoomSeats {
  return new Map(
    threads.flatMap(({ log: local }) => {
      if (local?.log === undefined) return [];
      const own = local.room.members.find(({ id }) => id === local.me);
      return [
        [
          local.log.session,
          { me: local.me, joinedAfter: own?.joined_after ?? 0 },
        ],
      ];
    }),
  );
}

/** A message not read yet; a post in a room counts once its room is known. */
interface Waiting {
  readonly cursor: bigint;
  readonly post?: {
    readonly id: string;
    readonly author: string;
    readonly byBot: boolean;
    readonly seq: number;
  };
}

/** Whether it is by someone else, and no history from before the user came. */
function counts({ post }: Waiting, seat: RoomSeat | undefined): boolean {
  return (
    post === undefined ||
    (seat !== undefined &&
      post.seq > seat.joinedAfter &&
      (post.byBot || post.author !== seat.me))
  );
}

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
    case "post": {
      const batch = event.post?.batch ?? "";
      // One post to several bots is an entry for each.
      return (
        isShownPost(event) && (batch === "" || before?.post?.batch !== batch)
      );
    }
    default:
      return false;
  }
}

/**
 * Whether `event` is one that other devices, or the engine for them, count
 * as something to read: any device's message or what a bot answered.
 */
function isMessage({ kind }: ChatEvent): boolean {
  return (
    kind === "user" ||
    kind === "assistant" ||
    kind === "assistant_images" ||
    kind === "post"
  );
}

/**
 * Counts from the shared log, as an external store for useSyncExternalStore:
 * only a changed count renders, not every piece of a streaming reply.
 */
class UnreadCounts {
  /** What `#unread` counts to, replaced when it changes. */
  #counts = NONE;
  /** The unread messages per chat, oldest first, never empty. */
  readonly #unread = new Map<number, Waiting[]>();
  #seats = NO_SEATS;
  /** The generation of the log counted, or null before the first. */
  #log: number | null = null;
  /** Newest event looked at, or null until the first replay is complete. */
  #cursor: bigint | null = null;
  #readingId: number | null = null;
  /** The chat read here as last told through `#markRead`, or null. */
  #shownId: number | null = null;
  #markRead: Engine["markRead"];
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
    markRead: Engine["markRead"],
    seats: RoomSeats,
  ): void {
    this.#readingId = readingId;
    this.#markRead = markRead;
    let changed = seats !== this.#seats && this.#unread.size > 0;
    this.#seats = seats;
    if (log !== this.#log) {
      this.#log = log;
      this.#cursor = null;
      this.#shownId = null;
      changed = this.#unread.size > 0;
      this.#unread.clear();
    }
    const seen = this.#cursor;
    if (tail !== null) {
      this.#cursor = events.at(-1)?.cursor ?? seen ?? 0n;
    }
    const reading = this.#reading();
    let arrived = false;
    if (seen !== null) {
      let index = events.length;
      while (index > 0 && (events[index - 1]?.cursor ?? 0n) > seen) {
        index -= 1;
      }
      for (; index < events.length; index += 1) {
        const event = events[index];
        if (event === undefined) break;
        const mark = readMark(event);
        if (mark !== null) {
          if ("chat" in mark && this.#clear(mark.chat, mark.cursor)) {
            changed = true;
          }
          continue;
        }
        const id = Number(event.sessionId);
        // What still waited unread there may be gone, and whoever took
        // messages back had them on screen.
        if (event.kind === "chat_rewound") {
          if (this.#clear(id, event.cursor)) changed = true;
          continue;
        }
        if (event.kind === "post_delete") {
          if (this.#drop(id, event.post?.of ?? "")) changed = true;
          continue;
        }
        // A message read as it arrives changes nothing to show.
        if (id === reading) {
          arrived ||= isMessage(event);
        } else if (isIncoming(event, events[index - 1], deviceId)) {
          const { cursor, post } = event;
          const message: Waiting =
            post === undefined
              ? { cursor }
              : {
                  cursor,
                  post: {
                    id: post.id,
                    author: post.author,
                    byBot: post.authorBot !== 0n,
                    seq: Number(post.roomSeq),
                  },
                };
          const messages = this.#unread.get(id);
          if (messages === undefined) this.#unread.set(id, [message]);
          else messages.push(message);
          changed = true;
        }
      }
    }
    this.#show(reading, changed, arrived);
  }

  readonly #look = (): void => {
    this.#show(this.#reading(), false, false);
  };

  /** The chat whose messages the user sees now, if any. */
  #reading(): number | null {
    return document.visibilityState === "hidden" ? null : this.#readingId;
  }

  /** The post `post` of chat `id` was deleted; false when it was read. */
  #drop(id: number, post: string): boolean {
    const messages = this.#unread.get(id);
    const left = messages?.filter((unread) => unread.post?.id !== post) ?? [];
    if (messages === undefined || left.length === messages.length) return false;
    if (left.length === 0) this.#unread.delete(id);
    else this.#unread.set(id, left);
    return true;
  }

  /** Clears chat `id` up to `cursor`; false when that held nothing unread. */
  #clear(id: number, cursor: bigint): boolean {
    const messages = this.#unread.get(id);
    if (messages === undefined) return false;
    const later = messages.filter((unread) => unread.cursor > cursor);
    if (later.length === messages.length) return false;
    if (later.length === 0) this.#unread.delete(id);
    else this.#unread.set(id, later);
    return true;
  }

  /**
   * Shows the counts if they `changed`, without chat `reading`, and tells the
   * other devices when that one just showed or a message `arrived` in it.
   */
  #show(reading: number | null, changed: boolean, arrived: boolean): void {
    const cleared = reading !== null && this.#unread.delete(reading);
    const cursor = this.#cursor;
    // Before the first replay is complete, what the chat shows is unknown.
    if (cursor !== null) {
      if (
        reading !== null &&
        cursor > 0n &&
        (arrived || reading !== this.#shownId)
      ) {
        this.#markRead?.({ chat: reading, cursor });
      }
      this.#shownId = reading;
    }
    if (
      !(changed || cleared) ||
      (this.#unread.size === 0 && this.#counts.size === 0)
    ) {
      return;
    }
    const unread = new Map<number, number>();
    for (const [id, messages] of this.#unread) {
      const seat = this.#seats.get(id);
      const count = messages.filter((message) => counts(message, seat)).length;
      if (count > 0) unread.set(id, count);
    }
    this.#counts = unread;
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
 * page is visible, which `markRead` tells the account's other devices.
 */
export function useUnread(
  {
    events,
    deviceId,
    log = 0,
    tail = 0n,
    markRead,
  }: Pick<Engine, "events" | "deviceId" | "log" | "tail" | "markRead">,
  readingId: number | null,
  /** The same map while it reads the same. */
  seats = NO_SEATS,
): ReadonlyMap<number, number> {
  const [unread] = useState(() => new UnreadCounts());
  // Before the browser paints, so an opened chat never shows its old count.
  useLayoutEffect(() => {
    unread.follow(events, deviceId, log, tail, readingId, markRead, seats);
  }, [unread, events, deviceId, log, tail, readingId, markRead, seats]);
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
