import type { ChatEvent } from "./types";

import { buildTimeline } from "../chat/timeline";
import { sameSpeaker, TURN_EDGE } from "./compact";

/** The last message of a finished reply, as far as the log holds its turn. */
export interface ReplyTail {
  /** Its text, uncut; empty when the reply has no words. */
  readonly text: string;
  /** Whether the log has the turn's `ai_started`, so nothing before is cut. */
  readonly whole: boolean;
}

/**
 * The last message with words of the reply that `terminal`, an `assistant`
 * event, ends: the chat shows a reply as several where a step or a steering
 * message splits it, and this reads it by the same rules. Only its own turn
 * among the events before the index `end` is read; those of other sessions
 * and bots in between are skipped.
 */
export function replyTail(
  events: readonly ChatEvent[],
  end: number,
  terminal: ChatEvent,
): ReplyTail {
  const turn = [terminal];
  let whole = false;
  for (let index = end - 1; index >= 0; index -= 1) {
    const event = events[index];
    if (event === undefined || !sameSpeaker(event, terminal)) {
      continue;
    }
    if (TURN_EDGE[event.kind] === true) {
      whole = event.kind === "ai_started";
      if (whole) turn.push(event);
      break;
    }
    if (event.kind === "user") {
      continue;
    }
    turn.push(event);
    const message = /^[1-9][0-9]*(?=:)/.exec(event.text)?.[0];
    if (event.kind === "ai_steered" && message !== undefined) {
      // The message splits the reply right here, wherever it was logged.
      turn.push({ ...event, kind: "user", cursor: BigInt(message), text: "" });
    }
  }
  const last = buildTimeline(turn.reverse(), terminal.sessionId).findLast(
    (item) => item.type === "reply" && item.text.trim() !== "",
  );
  return { text: last?.type === "reply" ? last.text : "", whole };
}
