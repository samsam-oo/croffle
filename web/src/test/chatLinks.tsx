import type { ReactNode } from "react";
import { vi } from "vitest";

import { ChatLinksContext, useChatLinksOf } from "../features/chat/chatLinks";
import type { Bot, ChatRoom, ChatTree } from "../features/connection";

const chat = (id: number, title: string, more: Partial<ChatRoom> = {}) => ({
  id,
  title,
  botId: 1,
  members: [],
  folderId: null,
  pinned: false,
  archived: false,
  activity: id,
  ...more,
});

/** Chat 10 is the one shown; of the others 42 to 45 can be named. */
export const TREE: ChatTree = {
  folders: [
    { id: 1, title: "Old", archived: true },
    { id: 2, parentId: 1, title: "Older", archived: false },
  ],
  chats: [
    chat(10, "This one", { activity: 99 }),
    chat(42, "주말 여행", { activity: 90 }),
    chat(43, "Launch plan", { members: [1, 2] }),
    chat(44, "Launch plan", { activity: 1 }),
    chat(45, "Food @Ada [50%] #1", { room: "ab".repeat(16), botId: 0 }),
    chat(60, "Launch, hidden", { hidden: true }),
    chat(61, "Launch, archived", { archived: true }),
    chat(62, "Launch, in an archived folder", { folderId: 2 }),
    chat(63, "Launch of an app", { connected: true }),
  ],
};

const BOTS: readonly Bot[] = [
  { id: 1, name: "Scout", sessionId: 10n },
  { id: 2, name: "Ada", sessionId: 20n },
];

export const openChat = vi.fn<(id: string) => void>();

/** What the app gives every field and message of the account with `TREE`. */
export function WithChatLinks({ children }: { readonly children: ReactNode }) {
  const links = useChatLinksOf(
    { key: "test", tree: TREE, bots: BOTS },
    openChat,
  );
  return <ChatLinksContext value={links}>{children}</ChatLinksContext>;
}
