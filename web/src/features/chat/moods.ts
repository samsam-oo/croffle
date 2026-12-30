import { createContext } from "react";

import type { Mood } from "../bots/mood";
import type { ChatEvent } from "../connection";
import type { RowGroup, RowView } from "./rows";
import { openReplies, underWay, type Item } from "./timeline";

/** What the avatar beside a bot's messages shows. */
export interface Face {
  readonly mood: Mood;
  readonly alive: boolean;
}

/** What most of them show. */
export const RESTING: Face = { mood: "idle", alive: false };

/** The face of the avatar in one row of a log. */
export const FaceContext = createContext(RESTING);

/** How many avatars of a log move at once; the others hold still. */
const MOST_ALIVE = 3;

/** Whether a bot in this mood still has something to do or to wait for. */
export function busy(mood: Mood | undefined): boolean {
  return (
    mood === "thinking" ||
    mood === "working" ||
    mood === "asking" ||
    mood === "waiting"
  );
}

/**
 * The mood of each bot by what `items`, one chat's, say of it: what it does
 * now, or else how its part in the latest message ended, which is `done` also
 * long after. A bot not in it is idle. Like `activityOf`, but by bot, so that
 * none shows what another one does.
 *
 * Approvals and outcomes do not name their bot: their event in `events` does.
 * One without goes by the only bot of a direct chat, `own`, or else by the
 * only one whose turn it is.
 */
export function moodsIn(
  items: readonly Item[],
  events: readonly ChatEvent[],
  own: number | null,
): ReadonlyMap<number, Mood> {
  const moods = new Map<number, Mood>();
  let nameless = own ?? 0;
  const idOf = (botId: bigint) => Number(botId) || nameless;
  const open = new Set(openReplies(items).map(({ botId }) => idOf(botId)));
  if (own === null && open.size === 1) {
    [nameless = 0] = open;
  }
  const logged = (key: string) => {
    const cursor = BigInt(key);
    return idOf(
      events.findLast((event) => event.cursor === cursor)?.botId ?? 0n,
    );
  };
  // The bots whose latest item is known.
  const seen = new Set<number>();
  /** Still after the latest message, or whatever else started a turn. */
  let latest = true;

  const now = (id: number, mood: "thinking" | "working") => {
    const known = moods.get(id);
    if (known === undefined || (known === "thinking" && mood === "working")) {
      moods.set(id, mood);
    }
  };
  const ended = (id: number, mood: "done" | "blocked" | "stopped") => {
    if (latest && !open.has(id) && !moods.has(id)) {
      moods.set(id, mood);
    }
    seen.add(id);
  };

  for (let at = items.length - 1; at >= 0; at -= 1) {
    const item = items[at];
    switch (item?.type) {
      case "reply": {
        const id = idOf(item.botId);
        if (item.state !== "streaming") {
          ended(id, item.state === "failed" ? "blocked" : item.state);
          break;
        }
        now(id, "thinking");
        // One with nothing yet waits on what came before it.
        if (item.text !== "") {
          seen.add(id);
        }
        break;
      }
      case "tool": {
        const id = idOf(item.botId);
        if (!underWay(item)) {
          ended(id, item.outcome?.kind === "error" ? "blocked" : "done");
          break;
        }
        if (open.has(id) || (latest && !seen.has(id))) {
          now(id, "working");
        }
        seen.add(id);
        break;
      }
      case "approval": {
        if (item.decision === null) {
          moods.set(logged(item.key), "waiting");
        } else if (underWay(item)) {
          const id = logged(item.key);
          if ((latest || open.has(id)) && !seen.has(id)) {
            now(id, "working");
          }
          seen.add(id);
        } else if (latest && item.outcome !== null) {
          ended(
            logged(item.key),
            item.outcome.kind === "error" ? "blocked" : "done",
          );
        }
        break;
      }
      case "outcome":
        if (latest) {
          ended(logged(item.key), item.kind === "error" ? "blocked" : "done");
        }
        break;
      case "images":
        ended(idOf(item.botId), "done");
        break;
      case "user": {
        const id = idOf(item.botId);
        if (latest && item.command && !seen.has(id)) {
          now(id, "working");
        }
        latest = false;
        break;
      }
      case "automation":
        latest = false;
        break;
      case "notice":
      case "job":
        latest &&= !item.woke;
        break;
      default:
        break;
    }
  }
  return moods;
}

function* fromEnd(groups: readonly RowGroup[]): Iterable<RowView> {
  for (let group = groups.length - 1; group >= 0; group -= 1) {
    const rows = groups[group]?.rows ?? [];
    for (let at = rows.length - 1; at >= 0; at -= 1) {
      const row = rows[at];
      if (row !== undefined) {
        yield row;
      }
    }
  }
}

/**
 * What the avatars of a log's rows show, by row key, where that is not a still
 * and idle picture. Each bot of `turns` shows it where the latest messages in
 * a row that it sent begin, since only there is an avatar. One whose turn is
 * over has none if it said nothing since the latest message.
 */
export function facesOf(
  groups: readonly RowGroup[],
  turns: ReadonlyMap<number, Face>,
): ReadonlyMap<string, Face> {
  const faces = new Map<string, Face>();
  const left = new Map(turns);
  let alive = 0;
  let latest = true;
  // Of the messages whose first row is still to come.
  let face: Face | undefined;
  for (const { key, item, notices, start } of fromEnd(groups)) {
    if (face === undefined) {
      if (left.size === 0) {
        break;
      }
      if (
        item.type === "reply" ||
        item.type === "tool" ||
        item.type === "images"
      ) {
        const id = Number(item.botId);
        // A message that waits in line stands below the reply still open.
        if (latest || (item.type === "reply" && item.state === "streaming")) {
          face = left.get(id);
          left.delete(id);
        }
      } else if (
        item.type === "user" ||
        item.type === "automation" ||
        (item.type === "job" && item.woke) ||
        notices.some(({ woke }) => woke)
      ) {
        latest = false;
      }
    }
    if (face !== undefined && start) {
      alive += face.alive ? 1 : 0;
      faces.set(
        key,
        face.alive && alive > MOST_ALIVE ? { ...face, alive: false } : face,
      );
      face = undefined;
    }
  }
  return faces;
}
