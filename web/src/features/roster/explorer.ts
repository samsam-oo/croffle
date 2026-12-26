import { leadFirst } from "../chat/recipients";
import type {
  Bot,
  ChatFolder,
  ChatRoom,
  ChatRoot,
  ChatTree,
  TreeChange,
} from "../connection";
import { PRIMARY_TITLE } from "../connection/tree";
import { searchKey } from "./TreeDialogModel";

/** Row keys of the explorer, unique among its rows: `c:` a chat, `f:` a folder. */
export type RowKey = string;

export const folderKey = (id: number): RowKey => `f:${String(id)}`;
export const chatKey = (id: number): RowKey => `c:${String(id)}`;
export const itemKey = (item: ChatRoot): RowKey =>
  item.kind === "folder" ? folderKey(item.id) : chatKey(item.id);

/** The chat or folder `itemKey` made `key` from, if one. */
export function keyItem(key: string | undefined): ChatRoot | null {
  const match = /^([cf]):(\d+)$/u.exec(key ?? "");
  return match === null
    ? null
    : { kind: match[1] === "f" ? "folder" : "chat", id: Number(match[2]) };
}

const sameItem = (a: ChatRoot, b: ChatRoot) =>
  a.kind === b.kind && a.id === b.id;

/** The names of the bots a chat talks to, its lead first. */
export function recipients(
  chat: ChatRoom,
  names: ReadonlyMap<number, string>,
): string[] {
  return leadFirst(chat.botId, chat.members).map(
    (id) => names.get(id) ?? "Unknown bot",
  );
}

/**
 * Whether `chat` is a bot's automatic primary chat that nobody used or
 * changed: still titled "General", loose, unpinned, and without any
 * activity, from people or other bots. The app leaves it out of its lists,
 * archived or not.
 */
export function isUnusedPrimary(chat: ChatRoom, bots: readonly Bot[]): boolean {
  return (
    chat.activity === 0 &&
    chat.title === PRIMARY_TITLE &&
    chat.members.length === 0 &&
    !chat.pinned &&
    chat.folderId === null &&
    bots.some((bot) => Number(bot.sessionId) === chat.id)
  );
}

/**
 * A chat's state for the explorer: what its bot is doing now, or else
 * whether its last turn failed or its last node action completed. `asking`
 * is a bot's question that waits for an answer, `waiting` an approval.
 */
export type ChatState =
  "idle" | "thinking" | "working" | "asking" | "waiting" | "blocked" | "done";

/** A busy state, the ones a collapsed folder shows for its chats. */
export type Busy = Extract<
  ChatState,
  "thinking" | "working" | "asking" | "waiting"
>;

/** Which busy state a folder shows when several of its chats are busy. */
const busyRank: Readonly<Record<Busy, number>> = {
  thinking: 1,
  working: 2,
  asking: 3,
  waiting: 4,
};

/**
 * What archiving hides: an archived folder hides itself and the chats in
 * it, an archived chat itself. Hidden items stay out of the explorer until
 * restored from Settings.
 */
export interface ArchiveIndex {
  /** Whether a folder is archived. */
  readonly hiddenFolder: (id: number | null) => boolean;
  /** Whether a chat is archived or lies in an archived folder. */
  readonly hiddenChat: (chat: ChatRoom) => boolean;
}

/** What archiving hides among `folders` and the chats in them. */
export function archiveIndex(folders: readonly ChatFolder[]): ArchiveIndex {
  const archived = new Set<number>();
  for (const folder of folders) if (folder.archived) archived.add(folder.id);
  const hiddenFolder = (id: number | null) => id !== null && archived.has(id);
  return {
    hiddenFolder,
    hiddenChat: (chat) => chat.archived || hiddenFolder(chat.folderId),
  };
}

/**
 * Where a row shows: among the pinned chats, among the loose chats and the
 * folders, or in the folder of this ID. A pinned chat shows only as pinned,
 * and returns to its folder once unpinned.
 */
export type Section = "pinned" | "loose" | number;

/** The explorer's view of one tree: what it shows, each item in one place. */
export interface Explorer {
  readonly folders: ReadonlyMap<number, ChatFolder>;
  readonly chats: ReadonlyMap<number, ChatRoom>;
  /** The items of a section in the shared order. */
  readonly items: (section: Section) => readonly ChatRoot[];
  /** Where an item shows; null when it does not. */
  readonly sectionOf: (item: ChatRoot) => Section | null;
  /** The busy state of each folder with a busy chat, by folder ID. */
  readonly busy: ReadonlyMap<number, Busy>;
}

const NONE: readonly ChatRoot[] = [];

/**
 * Archived items and untouched primary chats are left out. Items follow the
 * tree's order; those it misses come first, newest first.
 */
export function explore(
  tree: ChatTree,
  bots: readonly Bot[],
  states: ReadonlyMap<number, ChatState | undefined>,
): Explorer {
  const { hiddenChat } = archiveIndex(tree.folders);
  const folders = new Map<number, ChatFolder>();
  const chats = new Map<number, ChatRoom>();
  const place = new Map<RowKey, number>();
  tree.order?.forEach((item, at) => {
    place.set(itemKey(item), at);
  });
  const shown: { readonly item: ChatRoot; readonly at: number }[] = [];
  const add = (item: ChatRoot) => {
    shown.push({ item, at: place.get(itemKey(item)) ?? -1 });
  };
  for (const folder of tree.folders) {
    if (folder.archived) continue;
    folders.set(folder.id, folder);
    add({ kind: "folder", id: folder.id });
  }
  for (const chat of tree.chats) {
    if (hiddenChat(chat) || isUnusedPrimary(chat, bots)) continue;
    chats.set(chat.id, chat);
    add({ kind: "chat", id: chat.id });
  }
  shown.sort((a, b) => a.at - b.at || b.item.id - a.item.id);

  const sectionOf = (item: ChatRoot): Section | null => {
    if (item.kind === "folder") return folders.has(item.id) ? "loose" : null;
    const chat = chats.get(item.id);
    if (chat === undefined) return null;
    if (chat.pinned) return "pinned";
    return folderOf(folders, chat) ?? "loose";
  };
  const sections = new Map<Section, ChatRoot[]>();
  const busy = new Map<number, Busy>();
  for (const { item } of shown) {
    const section = sectionOf(item);
    if (section === null) continue;
    const list = sections.get(section);
    if (list === undefined) sections.set(section, [item]);
    else list.push(item);
    if (typeof section !== "number") continue;
    const state = states.get(item.id);
    if (
      state !== "thinking" &&
      state !== "working" &&
      state !== "asking" &&
      state !== "waiting"
    ) {
      continue;
    }
    const known = busy.get(section);
    if (known === undefined || busyRank[state] > busyRank[known]) {
      busy.set(section, state);
    }
  }
  return {
    folders,
    chats,
    items: (section) => sections.get(section) ?? NONE,
    sectionOf,
    busy,
  };
}

/** Whether `a` and `b` show the same items in the same places. */
export function sameArrangement(a: Explorer, b: Explorer): boolean {
  const same = (section: Section) => {
    const items = a.items(section);
    const others = b.items(section);
    return (
      items.length === others.length &&
      items.every((item, at) => {
        const other = others[at];
        return other !== undefined && sameItem(item, other);
      })
    );
  };
  if (a === b) return true;
  // The same loose items include the same folders.
  if (!same("pinned") || !same("loose")) return false;
  for (const id of a.folders.keys()) if (!same(id)) return false;
  return true;
}

/** The folder a chat lies in, pinned or not; one that is gone is none. */
function folderOf(
  folders: ReadonlyMap<number, ChatFolder>,
  chat: ChatRoom,
): number | null {
  return chat.folderId !== null && folders.has(chat.folderId)
    ? chat.folderId
    : null;
}

/** Where an item lands: in `section`, next to `beside` or anywhere in it. */
export interface Landing {
  readonly section: Section;
  readonly beside: ChatRoot | null;
  readonly after: boolean;
}

/**
 * The changes that land `item` as asked, to apply one after another: it is
 * pinned or unpinned and changes folder as its new section needs, then
 * takes its place there. Empty when it is there already or may not go
 * there: folders stay among the loose chats. The engine checks again.
 */
export function landingChanges(
  explorer: Explorer,
  item: ChatRoot,
  { section, beside, after }: Landing,
): readonly TreeChange[] {
  const from = explorer.sectionOf(item);
  if (
    from === null ||
    (item.kind === "folder" && section !== "loose") ||
    (typeof section === "number" && !explorer.folders.has(section)) ||
    (beside !== null &&
      (sameItem(beside, item) || explorer.sectionOf(beside) !== section))
  ) {
    return [];
  }
  const changes: TreeChange[] = [];
  const chat = item.kind === "chat" ? explorer.chats.get(item.id) : undefined;
  if (chat !== undefined && from !== section) {
    const pinned = section === "pinned";
    if (chat.pinned !== pinned) {
      changes.push({ op: "pin", id: chat.id, pinned });
    }
    const folder = typeof section === "number" ? section : null;
    if (!pinned && folderOf(explorer.folders, chat) !== folder) {
      changes.push({
        op: "move",
        kind: "chat",
        id: chat.id,
        folder_id: folder,
      });
    }
  }
  if (beside !== null) {
    const items = explorer.items(section);
    const at = items.findIndex((each) => sameItem(each, item));
    const to = items.findIndex((each) => sameItem(each, beside));
    if (at < 0 || to - (at < to ? 1 : 0) + (after ? 1 : 0) !== at) {
      changes.push({
        op: "reorder",
        kind: item.kind,
        id: item.id,
        target_kind: beside.kind,
        target_id: beside.id,
        after,
      });
    }
  }
  return changes;
}

/**
 * Shown chats matching every word of `query`, by title, bot or participant
 * name, or folder; the most recent first. A null query lists all shown
 * chats for the workspace's suggestions before the user starts typing.
 */
export function search(
  explorer: Explorer,
  names: ReadonlyMap<number, string>,
  query: string | null,
): readonly ChatRoom[] {
  const words =
    query === null ? null : searchKey(query).split(/\s+/u).filter(Boolean);
  if (words?.length === 0) return [];
  const found: ChatRoom[] = [];
  for (const chat of explorer.chats.values()) {
    if (words !== null) {
      const folder =
        chat.folderId === null
          ? undefined
          : explorer.folders.get(chat.folderId);
      const text = searchKey(
        [chat.title, ...recipients(chat, names), folder?.title ?? ""].join(
          "\n",
        ),
      );
      if (!words.every((word) => text.includes(word))) continue;
    }
    found.push(chat);
  }
  return found.sort((a, b) => b.activity - a.activity || b.id - a.id);
}
