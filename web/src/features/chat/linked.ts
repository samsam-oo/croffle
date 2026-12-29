import type { ChatEvent } from "../connection";
import type { Item, Reply } from "./timeline";

/** Messages and the specific logged reminders and approvals Inbox opens. */
type Message = Extract<
  Item,
  {
    readonly type:
      | "user"
      | "reply"
      | "images"
      | "import_user"
      | "import_assistant"
      | "automation"
      | "approval";
  }
>;

/** Event kinds after a turn's start that a reply cut at the front can go by. */
const REPLY: Readonly<Record<string, true>> = {
  ai_delta: true,
  ai_boundary: true,
  ai_steered: true,
  ai_fallback: true,
  assistant_part: true,
  assistant: true,
  ai_cancelled: true,
  ai_failed: true,
};

/**
 * The message a link's `cursor` names among `items`, the timeline of
 * `events`; null when it names none of them, such as a tool call. Two parts
 * of a reply cut at the front may read as the same cursor (see
 * `buildTimeline`): it names the later one, as it does with the whole turn
 * loaded. A link copied from such a cut reply may name an event inside a
 * part: that part of the same turn is the message then.
 */
export function messageAt(
  items: readonly Item[],
  events: readonly ChatEvent[],
  cursor: bigint,
): Message | null {
  const key = cursor.toString();
  const named = items.findLast(
    (item): item is Message =>
      (item.type === "user" ||
        item.type === "import_user" ||
        item.type === "import_assistant" ||
        item.type === "reply" ||
        item.type === "images" ||
        item.type === "approval" ||
        (item.type === "automation" && item.kind === "reminder")) &&
      (item.key === key || item.key === `0${key}`),
  );
  if (named !== undefined) {
    return named;
  }
  const event = events.find((entry) => entry.cursor === cursor);
  if (event === undefined || REPLY[event.kind] !== true) {
    return null;
  }
  const turn =
    events.findLast(
      (entry) =>
        entry.kind === "ai_started" &&
        entry.botId === event.botId &&
        entry.cursor < cursor,
    )?.cursor ?? 0n;
  return (
    items.findLast(
      (item): item is Reply =>
        item.type === "reply" &&
        item.botId === event.botId &&
        item.turn === turn &&
        BigInt(item.key) < cursor,
    ) ?? null
  );
}

/** How long the message a link opened stays marked once in sight, in milliseconds. */
const MARKED = 4000;

/**
 * Calls `done` once the message a link opened was marked for a while, from
 * when the page is in sight: a link may open in a background tab. Returns
 * what gives up on it.
 */
export function whileMarked(done: () => void): () => void {
  let timer: number | undefined;
  const start = () => {
    if (timer === undefined && document.visibilityState !== "hidden") {
      timer = window.setTimeout(done, MARKED);
    }
  };
  start();
  document.addEventListener("visibilitychange", start);
  return () => {
    document.removeEventListener("visibilitychange", start);
    window.clearTimeout(timer);
  };
}
