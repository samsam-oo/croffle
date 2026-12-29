import {
  createContext,
  type ReactNode,
  type RefObject,
  useCallback,
  useContext,
  useLayoutEffect,
  useMemo,
  useSyncExternalStore,
} from "react";

import type { Engine } from "../connection/types";
import { loadPicture, type Picture } from "../profile/api";

type Listener = () => void;
interface Entry {
  readonly listeners: Set<Listener>;
  /** Replaced only when it differs, so that its identity tells a change. */
  picture: Picture;
  pending?: Promise<Picture>;
  stale: boolean;
}

const PLAIN: Picture = { photo: "", look: "" };

interface PictureStore {
  readonly saved: (id: number, picture: Picture) => void;
  read(id: number): Picture;
  observe(id: number, target: Element, notify: Listener): () => void;
  sync(
    ids: ReadonlySet<number>,
    connected: boolean,
    events: Engine["events"],
  ): void;
}

/** One pairing, at most one entry per roster member. Plain is a cached result. */
function pictureStore(key: string): PictureStore {
  const entries = new Map<number, Entry>();
  let owned: ReadonlySet<number> = new Set();
  let online = false;
  let cursor = 0n;
  let observer: IntersectionObserver | undefined;
  const targets = new Map<Element, (visible: boolean) => void>();

  function entry(id: number): Entry {
    let current = entries.get(id);
    if (!current) {
      current = { listeners: new Set(), picture: PLAIN, stale: true };
      entries.set(id, current);
    }
    return current;
  }

  function saved(id: number, { photo, look }: Picture) {
    if (!owned.has(id)) return;
    const current = entry(id);
    delete current.pending;
    current.stale = false;
    if (photo === current.picture.photo && look === current.picture.look)
      return;
    current.picture = { photo, look };
    for (const notify of current.listeners) notify();
  }

  function refresh(id: number, current: Entry) {
    // A save or later invalidation supersedes even an unfinished read.
    delete current.pending;
    current.stale = true;
    if (!online || !current.listeners.size) return;
    const request = loadPicture(key, id);
    current.pending = request;
    void request.then(
      (picture) => {
        if (entries.get(id)?.pending === request) saved(id, picture);
      },
      () => {
        // Keep the last picture. Retry on the next mount or refresh.
        if (current.pending === request) delete current.pending;
      },
    );
  }

  return {
    saved,
    read: (id: number) => entries.get(id)?.picture ?? PLAIN,
    observe(id, target, notify) {
      // Reading a cached picture never depends on intersection. Only visible
      // copies subscribe to updates and start reads, including after reconnect.
      const visible = (shown: boolean) => {
        if (!shown) {
          entries.get(id)?.listeners.delete(notify);
          return;
        }
        if (!owned.has(id)) return;
        const current = entry(id);
        current.listeners.add(notify);
        if (current.stale && !current.pending) refresh(id, current);
        notify();
      };
      if (typeof IntersectionObserver === "undefined") {
        visible(true);
        return () => {
          visible(false);
        };
      }
      observer ??= new IntersectionObserver((changes) => {
        for (const change of changes) {
          targets.get(change.target)?.(change.isIntersecting);
        }
      });
      targets.set(target, visible);
      observer.observe(target);
      return () => {
        visible(false);
        targets.delete(target);
        observer?.unobserve(target);
        if (targets.size === 0) {
          observer?.disconnect();
          observer = undefined;
        }
      };
    },
    sync(
      ids: ReadonlySet<number>,
      connected: boolean,
      events: Engine["events"],
    ) {
      if (owned !== ids) {
        owned = ids;
        for (const id of entries.keys()) {
          if (!owned.has(id)) entries.delete(id);
        }
      }
      const latest = events.at(-1)?.cursor ?? 0n;
      if (online !== connected) {
        online = connected;
        for (const [id, current] of entries) refresh(id, current);
      } else if (online) {
        // Only inspect newly appended events, not the whole log per avatar.
        let refreshed: Set<number> | undefined;
        for (let i = events.length - 1; i >= 0; i--) {
          const event = events[i];
          if (!event || event.cursor <= cursor) break;
          if (event.kind !== "bot_profile_changed") continue;
          const id = Number(event.botId);
          const current = entries.get(id);
          if (!current || refreshed?.has(id)) continue;
          refresh(id, current);
          (refreshed ??= new Set()).add(id);
        }
      }
      cursor = latest;
    },
  };
}

const Pictures = createContext<{
  store: PictureStore;
  ids: ReadonlySet<number>;
} | null>(null);

/** The photo or drawn look of each of the user's own bots, for avatars. */
export function BotPictures({
  engine: { key, bots, events, status },
  children,
}: {
  readonly engine: Pick<Engine, "key" | "bots" | "events" | "status">;
  readonly children: ReactNode;
}) {
  const store = useMemo(() => pictureStore(key), [key]);
  const value = useMemo(() => {
    const ids = new Set<number>();
    for (const { id } of bots) {
      if (Number.isSafeInteger(id) && id > 0) ids.add(id);
    }
    return { store, ids };
  }, [store, bots]);
  const online = status === "online" && key !== "";
  useLayoutEffect(() => {
    store.sync(value.ids, online, events);
  }, [store, value, online, events]);
  return <Pictures.Provider value={value}>{children}</Pictures.Provider>;
}

export function useBotPicture(
  id: number | undefined,
  target: RefObject<Element | null>,
): Picture {
  const pictures = useContext(Pictures);
  const store =
    id !== undefined && pictures?.ids.has(id) ? pictures.store : null;
  const subscribe = useCallback(
    (notify: Listener) =>
      store && id !== undefined && target.current
        ? store.observe(id, target.current, notify)
        : () => undefined,
    [store, id, target],
  );
  return useSyncExternalStore(
    subscribe,
    () => (store && id !== undefined ? store.read(id) : PLAIN),
    () => PLAIN,
  );
}

export function useBotPictureSaved() {
  return useContext(Pictures)?.store.saved;
}
