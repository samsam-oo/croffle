import type { Event } from "../../generated/croffle/v1/envelope_pb";

/**
 * Events a bot's tool call starts with, inside its turn, and the gallery or
 * sent notice it shows there.
 */
const TOOL: Readonly<Record<string, true>> = {
  ai_tool: true,
  approval_requested: true,
  ask_requested: true,
  assistant_images: true,
  notice_sent: true,
};

/** Event kinds that start or end an AI turn. */
export const TURN_EDGE: Readonly<Record<string, true>> = {
  ai_started: true,
  assistant: true,
  ai_cancelled: true,
  ai_failed: true,
};

/** Who answers in an AI turn: a session's bot, at most one turn at a time. */
export type Speaker = Pick<Event, "sessionId" | "botId">;

/** Whether `event` belongs to the same session and bot as `speaker`. */
export function sameSpeaker(event: Speaker, speaker: Speaker): boolean {
  return event.sessionId === speaker.sessionId && event.botId === speaker.botId;
}

/**
 * Compacts the events of `speaker`'s AI turn that just completed with
 * `assistant`: `events` follow the turn's start, its terminal event
 * excluded, and may hold other sessions' events and other bots' turns
 * running alongside it in the same session, which stay as they are.
 * `whole` tells whether the turn's `ai_started` precedes them.
 *
 * The `ai_delta` pieces are dropped: `assistant_part` and `assistant` hold
 * the full text. What the pieces said about where that text breaks around
 * tool calls is kept in `ai_boundary` events, whose text is the decimal
 * UTF-16 offset into the full text just before a tool call. An engine that
 * emits them, or `ai_steered` events (which place a steered message's words
 * by the same offsets and are kept as they are), is trusted from its first
 * such event on. Each tool call before it
 * whose preceding pieces advanced the offset gets one made from those
 * pieces, at the cursor of the last of them. When that offset cannot be
 * known, the turn's start being cut off, the turn is kept as it is.
 */
export function compactReply(
  events: readonly Event[],
  speaker: Speaker,
  whole: boolean,
): Event[] {
  const kept: Event[] = [];
  let offset = 0;
  let marked = 0;
  // Index in `kept` of the session's newest piece, or -1.
  let last = -1;
  let trusted = false;
  for (const event of events) {
    if (sameSpeaker(event, speaker) && !trusted) {
      if (event.kind === "ai_boundary" || event.kind === "ai_steered") {
        trusted = true;
      } else if (event.kind === "ai_delta") {
        offset += event.text.length;
        last = kept.length;
      } else if (TOOL[event.kind] === true && offset > marked) {
        if (!whole) {
          return events.slice();
        }
        const piece = kept[last];
        if (piece !== undefined) {
          kept[last] = { ...piece, kind: "ai_boundary", text: String(offset) };
        }
        marked = offset;
      }
    }
    kept.push(event);
  }
  return kept.filter(
    (event) => event.kind !== "ai_delta" || !sameSpeaker(event, speaker),
  );
}

/**
 * Compacts, in place, the turn that `assistant`, about to be appended to
 * `events`, completes: the events after its bot's latest start or end in
 * its session, or all of them when none is there, the start then lying
 * before `events`.
 */
export function compactTurn(events: Event[], assistant: Event): void {
  const start = events.findLastIndex(
    (event) => TURN_EDGE[event.kind] === true && sameSpeaker(event, assistant),
  );
  const whole = events[start]?.kind === "ai_started";
  const rest = compactReply(events.splice(start + 1), assistant, whole);
  for (const event of rest) {
    events.push(event);
  }
}
