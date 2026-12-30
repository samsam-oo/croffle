import type { ChatEvent } from "../connection";
import type { BotWait } from "./botWaits";
import type { Item, Reply } from "./timeline";

/** What belongs below one message, not below every segment of its turn. */
export interface BotWaitNotes {
  readonly waiting: readonly BotWait[];
  readonly replies: readonly BotWait[];
}

const NO_NOTES: ReadonlyMap<string, BotWaitNotes> = new Map();

/**
 * Places each snapshot at the last words of its source/report turn. Only
 * wordless turns need their events inspected: a tool or status-only start
 * anchors those, never a fabricated assistant message.
 */
export function botWaitRows(
  items: readonly Item[],
  events: readonly ChatEvent[],
  waits: readonly BotWait[],
): {
  readonly items: readonly Item[];
  readonly notes: ReadonlyMap<string, BotWaitNotes>;
} {
  if (waits.length === 0) return { items, notes: NO_NOTES };
  const turns = new Map<bigint, { waiting: BotWait[]; replies: BotWait[] }>();
  for (const wait of waits) {
    if (wait.source_rewound || wait.handoff_state === "cancelled") continue;
    const waiting = wait.state === "waiting";
    const reporting =
      wait.state === "done" &&
      wait.reply_truncated &&
      wait.report_turn !== null;
    if (!waiting && !reporting) continue;
    const turn = BigInt(waiting ? wait.source_turn : (wait.report_turn ?? 0));
    const notes = turns.get(turn) ?? { waiting: [], replies: [] };
    if (waiting) notes.waiting.push(wait);
    else notes.replies.push(wait);
    turns.set(turn, notes);
  }
  if (turns.size === 0) return { items, notes: NO_NOTES };

  const anchors = new Map<bigint, Item>();
  const blank = new Map<bigint, Reply>();
  for (const item of items) {
    if (item.type !== "reply" || !turns.has(item.turn)) continue;
    if (item.text.trim() !== "") anchors.set(item.turn, item);
    else blank.set(item.turn, item);
  }
  // Failures and account fallback lines are real entries even without words.
  for (const [turn, reply] of blank) {
    if (
      !anchors.has(turn) &&
      (reply.fallbacks.length > 0 ||
        reply.state === "failed" ||
        reply.state === "stopped")
    ) {
      anchors.set(turn, reply);
    }
  }
  const pending = new Set(
    [...turns.keys()].filter((turn) => !anchors.has(turn)),
  );
  const empty: { readonly turn: bigint; readonly item: Item }[] = [];
  const removed = new Set<string>();
  if (pending.size > 0) {
    const tools = new Map<string, Item>();
    for (const item of items) {
      if (item.type === "tool") tools.set(item.key, item);
    }
    const starts = new Set<bigint>();
    const active = new Map<bigint, bigint>();
    for (const event of events) {
      if (event.kind === "ai_started") {
        if (pending.has(event.cursor)) {
          starts.add(event.cursor);
          active.set(event.botId, event.cursor);
        } else active.delete(event.botId);
      }
      const turn = active.get(event.botId);
      if (turn !== undefined && event.kind === "ai_tool") {
        const tool = tools.get(event.cursor.toString());
        if (tool !== undefined) anchors.set(turn, tool);
      }
      if (
        event.kind === "assistant" ||
        event.kind === "ai_cancelled" ||
        event.kind === "ai_failed"
      ) {
        active.delete(event.botId);
      }
    }
    for (const turn of pending) {
      const reply = blank.get(turn);
      if (!anchors.has(turn) && (starts.has(turn) || reply !== undefined)) {
        const item: Item = {
          type: "bot_wait",
          key: reply?.key ?? turn.toString(),
        };
        anchors.set(turn, item);
        empty.push({ turn: BigInt(item.key), item });
      }
      if (reply !== undefined && anchors.has(turn)) removed.add(reply.key);
    }
  }
  const notes = new Map<string, BotWaitNotes>();
  for (const [turn, own] of turns) {
    const anchor = anchors.get(turn);
    if (anchor !== undefined) notes.set(anchor.key, own);
  }
  if (empty.length === 0 && removed.size === 0) return { items, notes };

  empty.sort((a, b) => (a.turn < b.turn ? -1 : a.turn > b.turn ? 1 : 0));
  const shown: Item[] = [];
  let at = 0;
  for (const item of items) {
    while (at < empty.length && (empty[at]?.turn ?? 0n) <= BigInt(item.key)) {
      const status = empty[at];
      if (status !== undefined) shown.push(status.item);
      at += 1;
    }
    if (!removed.has(item.key)) shown.push(item);
  }
  while (at < empty.length) {
    const status = empty[at];
    if (status !== undefined) shown.push(status.item);
    at += 1;
  }
  return { items: shown, notes };
}
