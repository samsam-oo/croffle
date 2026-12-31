import type { Bot, ChatEvent, ChatTree } from "../connection";
import { archiveIndex } from "../roster/explorer";

const RECENT_USES = 32;

/**
 * Count messages, not turns or reply pieces. The live log can start halfway
 * through a conversation, so a used chat with no user message in the log
 * still gets one place in the same cursor order.
 */
export function rankSettingsBots(
  bots: readonly Bot[],
  tree: ChatTree | undefined,
  events: readonly ChatEvent[] | undefined,
): readonly Bot[] {
  if (bots.length < 2) return bots;
  const scores = new Map<number, number>();
  for (const bot of bots) scores.set(bot.id, 0);

  const chats = tree?.chats ?? [];
  const { hiddenChat } = archiveIndex(tree?.folders ?? []);
  const hidden = new Set<number>();
  for (const chat of chats) if (hiddenChat(chat)) hidden.add(chat.id);

  const uses = new Map<bigint, number>();
  const represented = new Set<number>();
  for (const event of events ?? []) {
    if (event.kind !== "user" || event.sessionId === 0n) continue;
    const session = Number(event.sessionId);
    const bot = Number(event.botId);
    if (hidden.has(session) || !scores.has(bot)) continue;
    uses.set(event.cursor, bot);
    represented.add(session);
  }
  for (const chat of chats) {
    if (
      chat.activity === 0 ||
      hidden.has(chat.id) ||
      represented.has(chat.id)
    ) {
      continue;
    }
    const bot = Number(chat.lastMessage?.botId ?? chat.botId);
    if (scores.has(bot)) uses.set(BigInt(chat.activity), bot);
  }
  if (uses.size === 0) return bots;

  // Weight by position, not cursor distance: a long stream of tool events
  // between two messages shouldn't make the first message worth less.
  let weight = RECENT_USES;
  for (const [, bot] of [...uses].sort(([a], [b]) => Number(b - a))) {
    scores.set(bot, (scores.get(bot) ?? 0) + weight);
    if (--weight === 0) break;
  }
  return bots.toSorted(
    (a, b) => (scores.get(b.id) ?? 0) - (scores.get(a.id) ?? 0),
  );
}
