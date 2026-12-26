import type { ChatEvent } from "./types";

import { sameSpeaker } from "./compact";

/**
 * The first piece with text of the reply that `terminal`, an `assistant`
 * event, ends, uncut: a long reply starts in the `assistant_part` events its
 * bot logged just before it. `terminal`'s own text when no such part before
 * the index `end` of `events` has any. Events of other sessions and bots in
 * between are skipped.
 */
export function replyHead(
  events: readonly ChatEvent[],
  end: number,
  terminal: ChatEvent,
): string {
  let head = terminal.text;
  for (let index = end - 1; index >= 0; index -= 1) {
    const part = events[index];
    if (part === undefined || !sameSpeaker(part, terminal)) {
      continue;
    }
    if (part.kind !== "assistant_part") {
      break;
    }
    if (part.text.trim() !== "") {
      head = part.text;
    }
  }
  return head;
}
