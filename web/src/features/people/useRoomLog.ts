import { useCallback, useEffect, useMemo, useState } from "react";

import {
  MAX_QUOTES,
  withChanges,
  type ChatEvent,
  type Engine,
  type PostChanges,
} from "../connection";
import type { ChatHistories } from "../chat/histories";
import { Kept } from "../chat/kept";
import { useChatHistory, type ChatHistoryWindow } from "../chat/useChatHistory";
import type { LiveRooms } from "./live";
import { postOf, withPosts } from "./roomLog";
import { missingPosts, unplaced, type KnownPosts } from "./roomRows";
import type { Local, Message } from "./types";

/** What a room in the log needs of the app around it. */
export interface RoomStream {
  readonly engine: Engine;
  readonly histories: ChatHistories;
  readonly live: LiveRooms;
  /** The message the address names in it. */
  readonly cursor: bigint | null;
  /** How often that was asked for again while the address named it. */
  readonly visits: number;
  /** Tells the others that the user here is typing. */
  readonly onTyping: () => void;
  /** Has the engine ask again for images and files that have not come. */
  readonly onFetch: () => void;
  /** Gives a post a reaction of the user's or takes it back. */
  readonly onReact: (post: string, emoji: string, on: boolean) => Promise<void>;
  /** The address lets go of the message it names. */
  readonly onLatest: () => void;
}

const CURSOR = "cursor:";

/** What the message at `cursor` goes by where a post goes by its ID. */
export function cursorKey(cursor: bigint): string {
  return `${CURSOR}${String(cursor)}`;
}

/** Whether `post` is the one that `key` names, by its ID or its cursor. */
export function isAsked(post: Message, key: string): boolean {
  return (
    post.id === key ||
    (post.cursor !== undefined && cursorKey(post.cursor) === key)
  );
}

/** The post a link or a pressed quote asks for, by its ID or its cursor. */
export interface Jump {
  readonly asked: string | null;
  /** Another one each time it is asked for. */
  readonly goal: string | null;
  readonly onOpen: (post: string) => void;
}

/**
 * A quote pressed goes to its post as a link does, until another link does.
 * Each press is a goal of its own, so the same post is gone to again.
 */
export function useJump(target: string | null, visits = 0): Jump {
  const [jump, setJump] = useState({
    post: null as string | null,
    turn: 0,
    under: target,
    visits,
  });
  if (jump.under !== target || jump.visits !== visits)
    setJump({ ...jump, post: null, under: target, visits });
  const onOpen = useCallback((post: string) => {
    setJump((last) => ({ ...last, post, turn: last.turn + 1 }));
  }, []);
  return {
    asked: jump.post ?? target,
    goal:
      jump.post !== null
        ? `${jump.post}:${String(jump.turn)}`
        : target !== null && visits > 0
          ? `${target}:again:${String(visits)}`
          : target,
    onOpen,
  };
}

const NO_CHANGES: PostChanges = new Map();
const NO_POSTS: ReadonlyMap<string, ChatEvent | null> = new Map();

/**
 * The posts of chat `session` that this page asked for by their IDs, null for
 * one that is not there. One that could not be read is asked for again once
 * the engine is back or something else is missing.
 */
function useKnownPosts(engine: Engine, session: bigint) {
  const { key, log = 0, posts, status } = engine;
  const online = status === "online";
  // IDs of another log, or another account's, mean nothing here.
  const scope = `${key}:${String(log)}:${String(session)}`;
  const [held, setHeld] = useState({ scope, posts: NO_POSTS });
  if (held.scope !== scope) setHeld({ scope, posts: NO_POSTS });
  const [wanted, setWanted] = useState<readonly string[]>([]);
  useEffect(() => {
    if (!online || posts === undefined || wanted.length === 0) return;
    let active = true;
    const batch = wanted.slice(0, MAX_QUOTES);
    posts(session, batch).then(
      (found) => {
        if (!active) return;
        setHeld((now) => {
          if (now.scope !== scope) return now;
          const next = new Map(now.posts);
          for (const id of batch) next.set(id, null);
          for (const event of found) next.set(event.post?.id ?? "", event);
          return { scope, posts: next };
        });
      },
      () => undefined,
    );
    return () => {
      active = false;
    };
  }, [online, posts, session, scope, wanted]);
  return { found: held.posts, wanted, setWanted };
}

const NO_PLACES: ReadonlyMap<string, boolean> = new Map();

/**
 * Whether the answer `wanted` of chat `session` stands right below its
 * question, and those asked about before it. One that could not be read is
 * asked about again once the engine is back.
 */
function usePlaces(engine: Engine, session: bigint, wanted: string | null) {
  const { key, log = 0, adjacent, status } = engine;
  const online = status === "online";
  const scope = `${key}:${String(log)}:${String(session)}`;
  const [held, setHeld] = useState({ scope, places: NO_PLACES });
  if (held.scope !== scope) setHeld({ scope, places: NO_PLACES });
  const known = wanted === null || held.places.has(wanted);
  useEffect(() => {
    if (!online || adjacent === undefined || known) return;
    let active = true;
    adjacent(session, [wanted]).then(
      (below) => {
        if (!active) return;
        setHeld((now) =>
          now.scope === scope
            ? {
                scope,
                places: new Map(now.places).set(wanted, below.has(wanted)),
              }
            : now,
        );
      },
      () => undefined,
    );
    return () => {
      active = false;
    };
  }, [online, adjacent, session, scope, wanted, known]);
  return held.places;
}

/** The part of a room's log that is loaded, as `local` with its posts. */
export interface RoomLogWindow {
  readonly local: Local;
  readonly history: ChatHistoryWindow;
  readonly known: KnownPosts;
  /** Whether an answer whose question is not loaded stands right below it. */
  readonly places: ReadonlyMap<string, boolean>;
  /** The newest posts there are, whatever part shows. */
  readonly latest: readonly Message[];
}

/**
 * Reads the posts of the room `head` from the log, as a bot chat does its
 * messages: a window at its end, or around the post that `jump` asks for.
 */
export function useRoomLog(
  head: Local,
  session: bigint,
  { engine, histories, visits }: RoomStream,
  { asked, onOpen }: Jump,
  /** The post the draft answers. */
  draft: string | undefined,
): RoomLogWindow & Pick<Jump, "onOpen"> {
  const { members } = head.room;
  const { postChanges: changes = NO_CHANGES } = engine;
  const { found, wanted, setWanted } = useKnownPosts(engine, session);
  const known = useMemo<KnownPosts>(
    () =>
      new Map(
        Array.from(found, ([id, event]) => [
          id,
          event === null
            ? null
            : (withChanges([event], changes).map((now) =>
                postOf(now, members),
              )[0] ?? null),
        ]),
      ),
    [found, members, changes],
  );
  const cursor =
    asked === null
      ? null
      : asked.startsWith(CURSOR)
        ? BigInt(asked.slice(CURSOR.length))
        : (known.get(asked)?.cursor ?? null);
  const { history: before = 0n } =
    engine.tree?.chats.find(({ id }) => BigInt(id) === session) ?? {};
  const history = useChatHistory(engine, session, histories, cursor, before);
  // Events of other chats make them another list with the same content.
  const [kept] = useState(() => ({
    events: new Kept<readonly ChatEvent[]>(),
    latest: new Kept<readonly ChatEvent[]>(),
    missing: new Kept<readonly string[]>(),
  }));
  const events = kept.events.of(history.events);
  const local = useMemo(
    () => withPosts(head, withChanges(events, changes)),
    [head, events, changes],
  );
  const recent = kept.latest.of(
    useMemo(
      () => engine.events.filter(({ sessionId }) => sessionId === session),
      [engine.events, session],
    ),
  );
  const latest = useMemo(
    () =>
      withChanges(recent, changes).flatMap(
        (event) => postOf(event, members) ?? [],
      ),
    [recent, members, changes],
  );
  const missing = useMemo(() => {
    const posts = missingPosts(local, known, draft);
    // Where the post asked for is, unless it shows.
    return asked === null ||
      known.has(asked) ||
      local.room.messages.some((post) => isAsked(post, asked)) ||
      asked.startsWith(CURSOR)
      ? posts
      : [asked, ...posts.filter((id) => id !== asked)];
  }, [local, known, draft, asked]);
  const next = kept.missing.of(missing);
  if (next !== wanted) setWanted(next);
  const places = usePlaces(
    engine,
    session,
    unplaced(local.room.messages, history.older),
  );
  const { seekAgain } = history;
  // The window may have moved on since.
  useEffect(() => {
    if (visits > 0) seekAgain?.();
  }, [visits, seekAgain]);
  const open = useCallback(
    (post: string) => {
      onOpen(post);
      // The window may have moved on since it was last gone to.
      seekAgain?.();
    },
    [onOpen, seekAgain],
  );
  return { local, history, known, places, latest, onOpen: open };
}
