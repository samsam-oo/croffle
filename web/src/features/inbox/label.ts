import { t } from "../../i18n";
import type { ChatRoom } from "../connection";
import { directLabel, ownTitle, shownTitle, type ChatLabel } from "../labels";
import type { SharedThread } from "../people/threads";
import type { Item } from "./api";

/** Who an item is from, or what the engine calls it. */
export function senderName(
  { kind, sender, title }: Item,
  bots: ReadonlyMap<number, string>,
): string {
  if (kind === "vault") return t("inbox.vault");
  // An older engine names nobody but in the title.
  if (sender === null) return title;
  const own =
    sender.kind === "bot" && sender.id !== null
      ? bots.get(Number(sender.id))
      : undefined;
  return own ?? sender.name;
}

/**
 * The label of an item in the one-to-one chat with a bot it was found in, as
 * in the chat list. Null in a group, in a chat that isn't known, and where
 * the engine names no sender.
 */
export function botChatLabel(
  { sender }: Item,
  name: string,
  chat: ChatRoom | undefined,
): ChatLabel | null {
  return sender !== null && chat?.members.length === 0
    ? directLabel(name, chat.title)
    : null;
}

/**
 * What an item's row says first and what stands dimmed beside it. In a
 * one-to-one chat that is what the chat list calls the chat, then `name`, who
 * wrote. Anywhere else, also in a chat that isn't known, it is who wrote,
 * then where.
 */
export function itemLabel(
  item: Item,
  name: string,
  chat: ChatRoom | undefined,
  thread: SharedThread | undefined,
): ChatLabel {
  const known = botChatLabel(item, name, chat);
  if (known !== null) return known;
  if (item.sender !== null && thread?.oneToOne) {
    const { title: heading, aside, peers = [], bots = [] } = thread;
    // Without a title, a room where only one other can write is their name.
    return aside === undefined && peers.length + bots.length === 1
      ? { heading }
      : { heading, aside: name };
  }
  // Only a chat with bots has the default title, never a shared room.
  const where = item.session === null ? item.chat : ownTitle(item.chat);
  return {
    heading: name,
    aside: where === null ? undefined : shownTitle(where),
  };
}
