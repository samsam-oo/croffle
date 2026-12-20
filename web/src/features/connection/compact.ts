import type { Event } from "../../generated/croffle/v1/envelope_pb";

/** Events a bot's tool call starts with, inside its turn. */
const TOOL: Readonly<Record<string, true>> = {
  ai_tool: true,
  approval_requested: true,
};

/**
 * Compacts the events of session `sessionId`'s AI turn that just completed
 * with `assistant`: `events` follow the turn's start, its terminal event
 * excluded, and may hold other sessions' events, which stay as they are.
 * `whole` tells whether the turn's `ai_started` precedes them.
 *
 * The `ai_delta` pieces are dropped: `assistant_part` and `assistant` hold
 * the full text. What the pieces said about where that text breaks around
 * tool calls is kept in `ai_boundary` events, whose text is the decimal
 * UTF-16 offset into the full text just before a tool call. An engine that
 * emits them is trusted from its first one on. Each tool call before it
 * whose preceding pieces advanced the offset gets one made from those
 * pieces, at the cursor of the last of them. When that offset cannot be
 * known, the turn's start being cut off, the turn is kept as it is.
 */
export function compactReply(
  events: readonly Event[],
  sessionId: bigint,
  whole: boolean,
): Event[] {
  const kept: Event[] = [];
  let offset = 0;
  let marked = 0;
  // Index in `kept` of the session's newest piece, or -1.
  let last = -1;
  let trusted = false;
  for (const event of events) {
    if (event.sessionId === sessionId && !trusted) {
      if (event.kind === "ai_boundary") {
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
    (event) => event.sessionId !== sessionId || event.kind !== "ai_delta",
  );
}
