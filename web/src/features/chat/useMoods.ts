import { useEffect, useMemo, useState } from "react";

import type { Mood } from "../bots/mood";
import type { ChatEvent } from "../connection";
import type { AskRequest } from "./asking/types";
import { Kept } from "./kept";
import { busy, moodsIn, type Face } from "./moods";
import type { Item } from "./timeline";

/** How long a bot shows that its turn just ended. */
export const SETTLED_MS = 4000;

const NO_BOTS: ReadonlySet<number> = new Set();
const NO_MOODS: ReadonlyMap<number, Mood> = new Map();

/** One chat as last rendered. */
interface Seen {
  /** Its session. */
  readonly chat: bigint | number;
  /** What its log says of its bots; see `moodsIn`. */
  readonly log: ReadonlyMap<number, Mood>;
  readonly offline: boolean;
}

/**
 * The bots whose turn ended while this page watched: from the state before to
 * the one now, or already before and unchanged since. None across a change of
 * chat or a gap in the connection, where a turn may have ended long ago.
 */
function settling(
  before: Seen & { readonly settled: ReadonlySet<number> },
  after: Seen,
): ReadonlySet<number> {
  if (before.chat !== after.chat || before.offline || after.offline) {
    return NO_BOTS;
  }
  const settled = new Set<number>();
  for (const [id, mood] of after.log) {
    const last = before.log.get(id);
    if (
      !busy(mood) &&
      (busy(last) || (last === mood && before.settled.has(id)))
    ) {
      settled.add(id);
    }
  }
  return settled;
}

/**
 * The bots of a chat whose turn ended a moment ago, and only if this page saw
 * it run. `log` stays the same map while it reads the same.
 */
export function useSettled({ chat, log, offline }: Seen): ReadonlySet<number> {
  const [kept] = useState(() => new Kept<ReadonlySet<number>>());
  const [seen, setSeen] = useState(() => ({
    chat,
    log,
    offline,
    settled: NO_BOTS,
  }));
  if (seen.chat !== chat || seen.log !== log || seen.offline !== offline) {
    const now = { chat, log, offline };
    setSeen({ ...now, settled: kept.of(settling(seen, now)) });
  }
  const { settled } = seen;
  useEffect(() => {
    if (settled.size === 0) {
      return undefined;
    }
    const timer = setTimeout(() => {
      setSeen((now) =>
        now.settled === settled ? { ...now, settled: NO_BOTS } : now,
      );
    }, SETTLED_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [settled]);
  return settled;
}

export interface ChatMoods {
  /** By bot ID, for the header; any other bot shows `rest`. */
  readonly moods: ReadonlyMap<number, Mood>;
  readonly rest: Mood;
  /** By bot ID, for the avatar beside the bot's latest messages. */
  readonly turns: ReadonlyMap<number, Face>;
}

/**
 * How each bot of the chat feels, from its log and its open questions. The
 * maps stay the same while none of it changes, however fast a reply streams.
 * A turn that ends well shows as `done` for a moment, and only if this page
 * saw it run; a failed or stopped one shows until something new happens.
 */
export function useMoods({
  chat,
  items,
  events,
  own,
  asks,
  offline,
}: {
  /** The chat's session. */
  readonly chat: bigint;
  /** Its latest items, those under way included. */
  readonly items: readonly Item[];
  readonly events: readonly ChatEvent[];
  /** The bot of a direct chat; null in a group. */
  readonly own: number | null;
  /** The questions open in this chat. */
  readonly asks: readonly AskRequest[];
  /** The engine is out of reach, also while the page tries again. */
  readonly offline: boolean;
}): ChatMoods {
  const [kept] = useState(() => new Kept<ReadonlyMap<number, Mood>>());
  const log = useMemo(
    () => kept.of(moodsIn(items, events, own)),
    [kept, items, events, own],
  );
  const settled = useSettled({ chat, log, offline });

  return useMemo(() => {
    const moods = new Map(log);
    for (const [id, mood] of log) {
      if (mood === "done" && !settled.has(id)) {
        moods.delete(id);
      }
    }
    // As the status beside it, which names the approval first.
    for (const { bot_id: botId } of asks) {
      const id = Number(botId);
      if (moods.get(id) !== "waiting") {
        moods.set(id, "asking");
      }
    }
    const turns = new Map<number, Face>();
    for (const [id, mood] of moods) {
      turns.set(id, {
        mood: offline && busy(mood) ? "offline" : mood,
        alive: busy(mood) || settled.has(id),
      });
    }
    return offline
      ? { moods: NO_MOODS, rest: "offline", turns }
      : { moods, rest: "idle", turns };
  }, [log, settled, asks, offline]);
}
