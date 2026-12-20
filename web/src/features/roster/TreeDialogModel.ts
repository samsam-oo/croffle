import {
  MAX_TITLE_CHARS,
  type Bot,
  type ChatRoom,
  type ChatTree,
} from "../connection";
import { RequestError } from "../connection/http";

/** Folders nest at most this many levels deep. */
export const MAX_FOLDER_DEPTH = 8;

/** Control characters are refused by the engine; refuse them here first. */
const CONTROL = /\p{Cc}/u;

/** Why a trimmed title cannot be saved, or null when it can. */
export function titleProblem(title: string): string | null {
  if (title.length === 0) return "Enter a name.";
  if (Array.from(title).length > MAX_TITLE_CHARS)
    return `Use at most ${String(MAX_TITLE_CHARS)} characters.`;
  if (CONTROL.test(title)) return "Use letters, digits, and punctuation only.";
  return null;
}

/** Cuts a title to the engine limit, marking the cut with an ellipsis. */
export function clipTitle(title: string): string {
  const chars = Array.from(title);
  return chars.length <= MAX_TITLE_CHARS
    ? title
    : `${chars
        .slice(0, MAX_TITLE_CHARS - 1)
        .join("")
        .trimEnd()}…`;
}

/**
 * Each bot's name as people pick it: the bare name, or the name with its
 * ID where another bot shares the name.
 */
export function botLabels(bots: readonly Bot[]): ReadonlyMap<number, string> {
  const counts = new Map<string, number>();
  for (const bot of bots) counts.set(bot.name, (counts.get(bot.name) ?? 0) + 1);
  return new Map(
    bots.map((bot) => [
      bot.id,
      (counts.get(bot.name) ?? 0) > 1
        ? `${bot.name} (#${String(bot.id)})`
        : bot.name,
    ]),
  );
}

/** The folder scope a chat lives in: its bot, or null for a group chat. */
export function chatScope(chat: ChatRoom): number | null {
  return chat.members.length === 0 ? chat.botId : null;
}

/** How deep a folder lies: 1 for a top-level folder. */
export function folderDepth(tree: ChatTree, id: number): number {
  const parents = new Map(
    tree.folders.map((folder) => [folder.id, folder.parentId]),
  );
  let depth = 0;
  for (let at: number | null = id; at !== null; at = parents.get(at) ?? null)
    depth += 1;
  return depth;
}

/** A short reason for a refused or failed tree change. */
export function changeProblem(error: unknown): string {
  if (error instanceof RequestError) {
    switch (error.status) {
      case 400:
        return "The engine refused this change. Check the name (it must not contain secrets such as keys or passwords) and try again.";
      case 401:
      case 403:
        return "This device may not change chats. Pair it again and retry.";
      case 404:
        return "This item no longer exists. It may have been changed on another device.";
      case 409:
        return "This no longer fits where it was going. The list may have changed on another device; check it and try again.";
      case 429:
        return "Too many changes at once. Wait a moment and try again.";
    }
  }
  return "Could not save the change. Check the connection and try again.";
}
