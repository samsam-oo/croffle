import type { Bot, ChatRoom, ChatTree } from "../connection";
import { directLabel } from "../labels";
import { archiveIndex } from "../roster/explorer";
import { navigate } from "../shell/navigation";

/** The fork just made, until its chat shows. */
let fresh: bigint | null = null;

/** Opens the chat `sessionId`, just forked, to go on in it. */
export function openFork(sessionId: bigint): void {
  fresh = sessionId;
  navigate("chat", String(sessionId));
}

/** Whether the chat `sessionId` was just forked. */
export function isFresh(sessionId: bigint): boolean {
  return fresh === sessionId;
}

/** The chat `sessionId` shows; opened again, it is one like any other. */
export function settleFork(sessionId: bigint): void {
  if (fresh === sessionId) fresh = null;
}

/** Another chat, as far as a link to it goes. */
export interface ForkLink {
  readonly id: number;
  /** As the chat list calls it. */
  readonly title: string;
  /** It can be opened: neither it nor a folder around it is archived. */
  readonly open: boolean;
}

function titleOf(chat: ChatRoom, bots: readonly Bot[]): string {
  if (chat.members.length > 0) return chat.title;
  const bot = bots.find(({ id }) => id === chat.botId);
  return directLabel(bot?.name ?? chat.title, chat.title).heading;
}

/** Where a chat was forked from. */
export interface ForkSource {
  /** Null when that chat is gone. */
  readonly chat: ForkLink | null;
  /** The message there after which it goes its own way. */
  readonly cursor: bigint;
  /** The last copied event. */
  readonly end: bigint;
}

/** Where `room` was forked from; null when it was not. */
export function sourceOf(
  room: ChatRoom | undefined,
  tree: ChatTree | undefined,
  bots: readonly Bot[],
): ForkSource | null {
  const fork = room?.fork;
  if (fork === undefined) return null;
  const { cursor, end } = fork;
  const chat = tree?.chats.find(({ id }) => id === fork.chatId);
  if (tree === undefined || chat === undefined) {
    return { chat: null, cursor, end };
  }
  const { archivedChat } = archiveIndex(tree.folders);
  return {
    chat: {
      id: chat.id,
      title: titleOf(chat, bots),
      open: !archivedChat(chat),
    },
    cursor,
    end,
  };
}

/** The open chats forked from the chat `id`, with the message of each. */
export function forksOf(
  id: number,
  tree: ChatTree | undefined,
  bots: readonly Bot[],
): readonly (ForkLink & { readonly cursor: bigint })[] {
  const forks = tree?.chats.filter(({ fork }) => fork?.chatId === id) ?? [];
  if (tree === undefined || forks.length === 0) return [];
  const { archivedChat } = archiveIndex(tree.folders);
  return forks.flatMap((chat) =>
    chat.fork === undefined || archivedChat(chat)
      ? []
      : [
          {
            id: chat.id,
            title: titleOf(chat, bots),
            open: true,
            cursor: chat.fork.cursor,
          },
        ],
  );
}
