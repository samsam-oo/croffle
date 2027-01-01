import { createContext, useContext, useLayoutEffect, useMemo } from "react";

import { useT, type t } from "../../i18n";
import type { Bot, ChatRoom, ChatTree, Engine } from "../connection";
import {
  archiveIndex,
  chatTitle,
  isUnusedPrimary,
  recipients,
} from "../roster/explorer";
import { chosenChats, isNameable } from "./chatReferences";
import { namedBy } from "./mention";

/** A chat that `#` offers. */
export interface LinkedChat {
  /** Its ID, in decimal. */
  readonly chat: string;
  readonly title: string;
  /** Its bots, the lead first; none for a chat with friends. */
  readonly names: readonly string[];
  readonly botIds: readonly number[];
}

/** The chats a text here can refer to, and how one opens. */
export interface ChatLinks {
  /** Those that can be chosen, the latest first. */
  readonly offered: () => readonly LinkedChat[];
  /** Whether a message of chat `id` can refer to others. */
  readonly takes: (id: string) => boolean;
  /** Whether the user has the chat `id`, so that it can be opened. */
  readonly has: (id: string) => boolean;
  readonly open: (id: string) => void;
}

export const ChatLinksContext = createContext<ChatLinks | null>(null);

/** How many `#` lists at most. */
const MOST = 30;

/** Every chat to choose: those the chat list shows that someone used. */
function offeredOf(
  { chats, folders }: ChatTree,
  bots: readonly Bot[],
  say: typeof t,
): readonly LinkedChat[] {
  const { hiddenChat } = archiveIndex(folders);
  const byId = new Map(bots.map(({ id, name }) => [id, name]));
  return chats
    .filter(
      (chat) =>
        chat.connected !== true &&
        !hiddenChat(chat) &&
        !isUnusedPrimary(chat, bots),
    )
    .sort((a, b) => b.activity - a.activity || b.id - a.id)
    .flatMap((chat: ChatRoom) => {
      const title = chatTitle(chat, byId, say);
      return isNameable(title)
        ? [{ chat: String(chat.id), title, ...recipients(chat, byId, say) }]
        : [];
    });
}

/** What `ChatLinksContext` gives the fields and messages of an account. */
export function useChatLinksOf(
  { key, tree, bots }: Pick<Engine, "key" | "tree" | "bots">,
  open: (id: string) => void,
): ChatLinks {
  const say = useT();
  useLayoutEffect(() => {
    chosenChats.use(key);
  }, [key]);
  return useMemo(() => {
    const ids = new Map(tree?.chats.map((chat) => [String(chat.id), chat]));
    let offered: readonly LinkedChat[] | undefined;
    return {
      offered: () =>
        (offered ??= tree === undefined ? [] : offeredOf(tree, bots, say)),
      takes: (id) => ids.get(id)?.connected !== true,
      has: (id) => ids.has(id),
      open,
    };
  }, [tree, bots, say, open]);
}

/** What may stand before a `#` that names a chat: not "C#" or a link's. */
const WORD = /[\p{Script=Latin}\p{N}_/&@#]/u;

/** Where the name of a chat being typed at the caret starts, or null. */
function typing(
  text: string,
  caret: number,
): {
  readonly at: number;
  readonly end: number;
  readonly query: string;
} | null {
  if (caret === 0) return null;
  const named = chosenChats.in(text);
  const whole = named.find(({ start, end }) => start < caret && caret <= end);
  const at = whole?.start ?? text.lastIndexOf("#", caret - 1);
  const query = text.slice(at + 1, caret);
  // "# " starts a heading.
  if (at === -1 || WORD.test(text.charAt(at - 1)) || /^\s|[\n\r]/u.test(query))
    return null;
  const done = named.find(({ start }) => start === at);
  return done !== undefined &&
    done.end < caret &&
    text.slice(done.end, caret).trim() === ""
    ? null
    : {
        at,
        end: done === undefined ? caret : Math.max(done.end, caret),
        query,
      };
}

/**
 * The chats to offer while one is being named at the caret, the latest first,
 * or null where none is, or no title goes on that way. Not in a command, whose
 * `#` is its own.
 */
export function chatSuggestions(
  text: string,
  caret: number,
  links: ChatLinks | null,
  /** The chat the text is for, which cannot name itself. */
  current: string,
): readonly LinkedChat[] | null {
  if (links?.takes(current) !== true || /^\s*\//u.test(text)) return null;
  const typed = typing(text, caret);
  if (typed === null) return null;
  const found: LinkedChat[] = [];
  for (const chat of links.offered()) {
    if (chat.chat !== current && namedBy(chat.title, typed.query)) {
      found.push(chat);
      if (found.length === MOST) break;
    }
  }
  return found.length === 0 ? null : found;
}

/** `text` with the chat being named at the caret put in, and a space after. */
export function completeChat(
  text: string,
  caret: number,
  { chat, title }: LinkedChat,
): { readonly text: string; readonly caret: number } {
  const { at = caret, end = caret } = typing(text, caret) ?? {};
  const form = chosenChats.formOf({ id: chat, title });
  const rest = text.slice(end);
  const separator = /^\s/u.test(rest) ? "" : " ";
  return {
    text: text.slice(0, at) + form + separator + rest,
    caret: at + form.length + 1,
  };
}

export function isLinkedChat(option: unknown): option is LinkedChat {
  return typeof option === "object" && option !== null && "chat" in option;
}

/** The suggestions for a field of the chat `current`; see `chatSuggestions`. */
export function useChatSuggestions(
  current: bigint | string,
): (text: string, caret: number) => readonly LinkedChat[] | null {
  const links = useContext(ChatLinksContext);
  return (text, caret) => chatSuggestions(text, caret, links, String(current));
}
