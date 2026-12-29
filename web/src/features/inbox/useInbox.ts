import { useLayoutEffect, useMemo, useSyncExternalStore } from "react";

import { isWindowHidden, subscribeWindowHidden } from "../../desktop";
import {
  hasLiveInboxNotifications,
  notifyInboxItem,
} from "../../liveNotifications";
import type { ChatEvent, Engine } from "../connection";
import { load, READ_BATCH, save, type Change, type Item } from "./api";
import { focused, setInboxView } from "./visibility";

export interface InboxState {
  readonly items: readonly Item[];
  readonly loading: boolean;
  readonly error: boolean;
  readonly refresh: () => void;
  readonly markRead: (ids: readonly string[]) => void;
  readonly resolve: (id: string) => void;
}

type Snapshot = Pick<InboxState, "items" | "loading" | "error">;
const NONE: readonly string[] = [];

function visible(): boolean {
  return (
    !document.hidden &&
    document.visibilityState === "visible" &&
    !isWindowHidden()
  );
}

// A running Mac can depend entirely on live alerts while in the menu bar.
function watching(): boolean {
  return visible() || hasLiveInboxNotifications();
}

// A turn's text, images and tool calls can stream through many renders.
const CHANGES: Readonly<Record<string, true>> = {
  assistant: true,
  ai_failed: true,
  ai_cancelled: true,
  reminder: true,
  ask_requested: true,
  ask_resolved: true,
  approval_requested: true,
  approval_approved: true,
  approval_denied: true,
  bot: true,
  chat_tree: true,
};

function apply(items: readonly Item[], change: Change): readonly Item[] {
  const ids = "read" in change ? new Set(change.read) : null;
  return items.map((item) => {
    if (ids?.has(item.id)) return { ...item, read: true, unread: 0 };
    if ("resolve" in change && item.id === change.resolve)
      return { ...item, read: true, unread: 0, pending: false };
    return item;
  });
}

/** One pairing's snapshot, validator and ordered writes. No local history. */
class Feed {
  readonly #key: string;
  readonly #listeners = new Set<() => void>();
  #snapshot: Snapshot = { items: [], loading: true, error: false };
  #confirmed: readonly Item[] = [];
  #etag: string | null = null;
  #ids: ReadonlySet<string> = new Set();
  #view: string | null = null;
  #listed = false;
  #requests: ReadonlySet<string> | null = null;
  #online = false;
  #baseline = true;
  #cursor: bigint | null = null;
  #timer: number | undefined;
  #revision = 0;
  #reading = false;
  #again = false;
  readonly #queue: Change[] = [];

  constructor(key: string) {
    this.#key = key;
  }

  readonly subscribe = (listener: () => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  readonly snapshot = (): Snapshot => this.#snapshot;

  #show(items: readonly Item[], error = false): void {
    if (
      items === this.#snapshot.items &&
      error === this.#snapshot.error &&
      !this.#snapshot.loading
    )
      return;
    this.#snapshot = { items, loading: false, error };
    for (const listener of this.#listeners) listener();
  }

  connect(): () => void {
    this.#online = true;
    const unsubscribe = subscribeWindowHidden(this.#resume);
    document.addEventListener("visibilitychange", this.#resume);
    window.addEventListener("focus", this.#resume);
    window.addEventListener("pageshow", this.#resume);
    this.refresh();
    return () => {
      unsubscribe();
      document.removeEventListener("visibilitychange", this.#resume);
      window.removeEventListener("focus", this.#resume);
      window.removeEventListener("pageshow", this.#resume);
      window.clearTimeout(this.#timer);
      this.#timer = undefined;
      this.#online = false;
      this.#cursor = null;
      this.#baseline = true;
      this.#revision++;
      this.#again = this.#reading = false;
      if (this.#queue.length) {
        this.#queue.length = 0;
        this.#show(this.#confirmed, true);
      }
    };
  }

  follow(events: readonly ChatEvent[]): void {
    if (!this.#online) return;
    const cursor = this.#cursor;
    this.#cursor = events.at(-1)?.cursor ?? 0n;
    if (cursor === null || this.#timer !== undefined || !watching()) return;
    for (let index = events.length - 1; index >= 0; index--) {
      const event = events[index];
      if (event === undefined || event.cursor <= cursor) break;
      if (CHANGES[event.kind] !== true) continue;
      // Coalesce bursts without postponing the first refresh indefinitely.
      this.#timer = window.setTimeout(this.refresh, 200);
      break;
    }
  }

  look(
    view: string | null,
    requests: readonly string[],
    listed: boolean,
  ): void {
    const opening = listed && !this.#listed;
    this.#view = view;
    this.#listed = listed;
    this.#requests = requests.length ? new Set(requests) : null;
    if (opening) this.poll();
    else this.#readVisible();
  }

  readonly #resume = (): void => {
    if (!visible()) {
      if (hasLiveInboxNotifications()) return;
      this.#baseline = true;
      if (this.#reading) {
        this.#revision++;
        this.#reading = false;
      }
      return;
    }
    this.#readVisible();
    if (this.#queue.length) this.#again = true;
    else this.poll();
  };

  readonly poll = (): void => {
    if (!this.#reading && !this.#queue.length) this.refresh();
  };

  readonly refresh = (): void => {
    window.clearTimeout(this.#timer);
    this.#timer = undefined;
    if (!this.#online || !watching()) return;
    if (this.#reading || this.#queue.length) {
      this.#again = true;
      return;
    }
    this.#reading = true;
    this.#again = false;
    const revision = ++this.#revision;
    load(this.#key, this.#etag).then(
      (reply) => {
        if (revision !== this.#revision) return;
        this.#reading = false;
        const previous = this.#ids;
        const active = watching();
        const announce =
          !this.#baseline && active && !(this.#listed && focused());
        if (reply !== null) {
          this.#ids = reply.ids;
          this.#etag = reply.etag;
          this.#confirmed = reply.items;
        }
        this.#baseline = !active;
        this.#show(this.#confirmed);
        this.#readVisible();
        if (reply !== null && announce) {
          // Check after auto-read. Most recent last so it wins a burst.
          const items = this.#snapshot.items;
          for (let i = items.length - 1; i >= 0; i--) {
            const item = items[i];
            if (item && !item.read && !previous.has(item.id))
              notifyInboxItem(this.#key, item);
          }
        }
        if (this.#again) this.refresh();
      },
      () => {
        if (revision !== this.#revision) return;
        this.#reading = false;
        this.#show(this.#confirmed, true);
        if (this.#again) this.refresh();
      },
    );
  };

  #readVisible(): void {
    const view = this.#view;
    if (
      !this.#online ||
      this.#snapshot.error ||
      view === null ||
      !visible() ||
      !focused()
    )
      return;
    const ids: string[] = [];
    for (const item of this.#snapshot.items) {
      if (item.read) continue;
      const { room, session, target } = item;
      // The private review panel is separate from the public conversation.
      if (
        item.kind === "request"
          ? room !== null &&
            target !== null &&
            this.#requests?.has(`${room}:${target}`)
          : (session !== null && view === `chat:${session}`) ||
            (room !== null && view === `room:${room}`)
      )
        ids.push(item.id);
    }
    if (ids.length) this.#enqueue({ read: ids });
  }

  readonly markRead = (ids: readonly string[]): void => {
    if (!this.#online || !ids.length) return;
    const wanted = new Set(ids);
    const read: string[] = [];
    for (const item of this.#snapshot.items)
      if (!item.read && wanted.has(item.id)) read.push(item.id);
    if (read.length) this.#enqueue({ read });
  };

  readonly resolve = (id: string): void => {
    if (!this.#online) return;
    const item = this.#snapshot.items.find((item) => item.id === id);
    if (item?.kind !== "failure" || !item.pending) return;
    // An old failure may disappear entirely once handled.
    this.#again = true;
    this.#enqueue({ resolve: id });
  };

  #enqueue(change: Change): void {
    const start = !this.#queue.length;
    if ("read" in change && change.read.length > READ_BATCH) {
      for (let i = 0; i < change.read.length; i += READ_BATCH)
        this.#queue.push({ read: change.read.slice(i, i + READ_BATCH) });
    } else {
      this.#queue.push(change);
    }
    this.#show(apply(this.#snapshot.items, change));
    if (!start) return;
    // A concurrent GET can no longer overwrite the optimistic edit.
    this.#again ||= this.#reading;
    this.#reading = false;
    void this.#flush(++this.#revision);
  }

  async #flush(revision: number): Promise<void> {
    for (const [index, change] of this.#queue.entries()) {
      try {
        await save(this.#key, change);
      } catch {
        if (revision !== this.#revision) return;
        this.#queue.length = 0;
        this.#show(this.#confirmed, true);
        return;
      }
      if (revision !== this.#revision) return;
      // Keep successful batches even if a later one fails.
      this.#confirmed =
        index + 1 === this.#queue.length
          ? this.#snapshot.items
          : apply(this.#confirmed, change);
      this.#etag = null;
    }
    this.#queue.length = 0;
    if (this.#again) this.refresh();
  }
}

/**
 * `view` is the chat or room on screen, whose activity counts as read, and
 * `visibleRequests` names expanded private cards as `room:request`. While the
 * list itself is `listed`, also beside a chat, it tells of everything new.
 */
export function useInbox(
  {
    key,
    status,
    log,
    events,
  }: Pick<Engine, "key" | "status" | "log" | "events">,
  view: string | null,
  visibleRequests: readonly string[] = NONE,
  listed = false,
): InboxState {
  const feed = useMemo(() => new Feed(key), [key]);
  const current = useSyncExternalStore(feed.subscribe, feed.snapshot);
  const online = status === "online" && key !== "";
  // Of the two, the list keeps more alerts quiet.
  const shown = listed ? "inbox" : view;
  useLayoutEffect(() => {
    if (!online) return;
    return setInboxView(key, shown);
  }, [key, online, shown]);
  useLayoutEffect(() => {
    if (!online) return;
    return feed.connect();
  }, [feed, log, online]);
  useLayoutEffect(() => {
    feed.look(view, visibleRequests, listed);
  }, [feed, view, visibleRequests, listed]);
  useLayoutEffect(() => {
    feed.follow(events);
  }, [feed, events, online, log]);
  useLayoutEffect(() => {
    if (!online) return;
    const timer = window.setInterval(feed.poll, listed ? 3_000 : 15_000);
    return () => {
      window.clearInterval(timer);
    };
  }, [feed, online, listed]);
  return useMemo(
    () => ({
      ...current,
      refresh: feed.refresh,
      markRead: feed.markRead,
      resolve: feed.resolve,
    }),
    [current, feed],
  );
}
