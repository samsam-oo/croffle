import { leadFirst } from "../chat/recipients";
import type {
  Bot,
  ChatFolder,
  ChatRoom,
  ChatRoot,
  ChatTree,
  TreeChange,
} from "../connection";
import { canMoveFolder, PRIMARY_TITLE } from "../connection/tree";
import { directLabel, type ChatLabel } from "../labels";
import type { SharedThread } from "../people/threads";
import { searchKey } from "./TreeDialogModel";

/** Row keys distinguish chats, folders and rooms even when their IDs match. */
export type RowKey = string;

export const folderKey = (id: number): RowKey => `f:${String(id)}`;
export const chatKey = (id: number): RowKey => `c:${String(id)}`;
export const roomKey = (id: number): RowKey => `room:${String(id)}`;

export function itemKey(item: ChatRoot): RowKey {
  if (item.kind === "room") return roomKey(item.id);
  return item.kind === "folder" ? folderKey(item.id) : chatKey(item.id);
}

/** The item `itemKey` made `key` from, if one. */
export function keyItem(key: string | undefined): ChatRoot | null {
  const match = /^([cf]|room):(\d+)$/u.exec(key ?? "");
  if (match === null) return null;
  const id = Number(match[2]);
  if (match[1] === "room") return { kind: "room", id };
  return { kind: match[1] === "f" ? "folder" : "chat", id };
}

const sameItem = (a: ChatRoot, b: ChatRoot) =>
  a.kind === b.kind && a.id === b.id;

/** A local chat's bot IDs and names in the same order, its lead first. */
export function recipients(chat: ChatRoom, names: ReadonlyMap<number, string>) {
  const botIds = leadFirst(chat.botId, chat.members);
  return { botIds, names: botIds.map((id) => names.get(id) ?? "Unknown bot") };
}

/**
 * Every chat goes by its title, then its bots. Only a chat with one bot that
 * still has the default title goes by the bot alone.
 */
export function chatLabel(
  chat: ChatRoom,
  names: ReadonlyMap<number, string>,
): ChatLabel {
  const bots = recipients(chat, names).names.join(", ");
  return chat.members.length > 0
    ? { heading: chat.title, aside: bots }
    : directLabel(bots, chat.title);
}

/** What a chat is called where only one name fits. */
export function chatTitle(
  chat: ChatRoom,
  names: ReadonlyMap<number, string>,
): string {
  return chatLabel(chat, names).heading;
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

/** The folder at `id`, then its ancestors up to the root. */
export function* folderChain(
  folders: ReadonlyMap<number, ChatFolder>,
  id: number | null | undefined,
): Iterable<ChatFolder> {
  while (id !== null && id !== undefined) {
    const folder = folders.get(id);
    if (folder === undefined) return;
    yield folder;
    id = folder.parentId;
  }
}

/**
 * What the chat list leaves out. An archived folder takes its whole subtree
 * with it until restored in Settings, but for chats hidden by themselves:
 * those can still be opened and searched.
 */
export interface ArchiveIndex {
  /** The nearest archived folder at or above `id`, if any. */
  readonly archivedBy: (id: number | null) => number | undefined;
  /** Whether a folder is archived or lies below one that is. */
  readonly hiddenFolder: (id: number | null) => boolean;
  /**
   * Whether a chat is archived or lies in an archived folder, and so cannot
   * be opened. A hidden one can, wherever it lies.
   */
  readonly archivedChat: (chat: ChatRoom) => boolean;
  /** Whether the chat list leaves a chat out: hidden or archived. */
  readonly hiddenChat: (chat: ChatRoom) => boolean;
}

/** What the chat list leaves out among `folders` and the chats in them. */
export function archiveIndex(folders: readonly ChatFolder[]): ArchiveIndex {
  const hidden = new Map<number, number>();
  if (folders.some((folder) => folder.archived)) {
    const byId = new Map<number, ChatFolder>();
    for (const folder of folders) byId.set(folder.id, folder);
    for (const { id } of folders) {
      for (const folder of folderChain(byId, id)) {
        if (folder.archived) {
          hidden.set(id, folder.id);
          break;
        }
      }
    }
  }
  const archivedBy = (id: number | null) =>
    id === null ? undefined : hidden.get(id);
  const hiddenFolder = (id: number | null) => archivedBy(id) !== undefined;
  const archivedChat = (chat: ChatRoom) =>
    chat.archived || (chat.hidden !== true && hiddenFolder(chat.folderId));
  return {
    archivedBy,
    hiddenFolder,
    archivedChat,
    hiddenChat: (chat) => chat.hidden === true || archivedChat(chat),
  };
}

/**
 * Where a row shows: pinned, at the root, or in the folder of this ID.
 * Only bot chats may be pinned. They return to their folder once unpinned.
 */
export type Section = "pinned" | "loose" | number;

/** The explorer's view of one tree: what it shows, each item in one place. */
export interface Explorer {
  readonly folders: ReadonlyMap<number, ChatFolder>;
  readonly chats: ReadonlyMap<number, ChatRoom>;
  /** Chats that no section shows and only a search finds. */
  readonly hidden: ReadonlyMap<number, ChatRoom>;
  /** Visible shared threads by their private IDs in the tree. */
  readonly rooms: ReadonlyMap<number, SharedThread>;
  /** What an item shown here is called, else null. */
  readonly titleOf: (item: ChatRoot) => string | null;
  /** The items of a section in the shared order. */
  readonly items: (section: Section) => readonly ChatRoot[];
  /** Where an item shows; null when it does not. */
  readonly sectionOf: (item: ChatRoot) => Section | null;
  /** Checks depth and cycles against the full tree, including hidden children. */
  readonly canMoveFolder: (id: number, parentId: number | null) => boolean;
  /** The busy state of each folder with a busy chat, by folder ID. */
  readonly busy: ReadonlyMap<number, Busy>;
}

const NONE: readonly ChatRoot[] = [];

/**
 * Archived items and untouched primary chats are left out, and hidden chats
 * stand apart. Items follow the tree's order; those it misses come first,
 * newest first.
 */
export function explore(
  tree: ChatTree,
  bots: readonly Bot[],
  states: ReadonlyMap<number, ChatState | undefined>,
  threads?: readonly SharedThread[],
): Explorer {
  const { hiddenChat, hiddenFolder } = archiveIndex(tree.folders);
  const folders = new Map<number, ChatFolder>();
  const chats = new Map<number, ChatRoom>();
  const hidden = new Map<number, ChatRoom>();
  const place = new Map<RowKey, number>();
  tree.order?.forEach((item, at) => {
    place.set(itemKey(item), at);
  });
  const shown: { readonly item: ChatRoot; readonly at: number }[] = [];
  const add = (item: ChatRoot) => {
    shown.push({ item, at: place.get(itemKey(item)) ?? -1 });
  };
  for (const folder of tree.folders) {
    if (hiddenFolder(folder.id)) continue;
    folders.set(folder.id, folder);
    add({ kind: "folder", id: folder.id });
  }
  for (const chat of tree.chats) {
    if (isUnusedPrimary(chat, bots)) continue;
    if (hiddenChat(chat)) {
      if (chat.hidden === true) hidden.set(chat.id, chat);
      continue;
    }
    chats.set(chat.id, chat);
    add({ kind: "chat", id: chat.id });
  }
  // The tree and the people poll arrive separately. Only their intersection
  // has both a visible row and a private ID we can use for moving it.
  const rooms = new Map<number, SharedThread>();
  const roomFolders = new Map<number, number>();
  if (tree.rooms !== undefined && threads !== undefined) {
    const byRoom = new Map<string, number>();
    for (const { id, roomId, folderId } of tree.rooms) {
      if (folderId !== undefined) {
        if (hiddenFolder(folderId)) continue;
        if (folders.has(folderId)) roomFolders.set(id, folderId);
      }
      byRoom.set(roomId, id);
    }
    for (const thread of threads) {
      const id = byRoom.get(thread.id);
      if (id === undefined || thread.closed) continue;
      rooms.set(id, thread);
      add({ kind: "room", id });
    }
  }
  shown.sort((a, b) => a.at - b.at || b.item.id - a.item.id);

  const sectionOf = (item: ChatRoot): Section | null => {
    if (item.kind === "room") {
      return rooms.has(item.id) ? (roomFolders.get(item.id) ?? "loose") : null;
    }
    if (item.kind === "folder") {
      const folder = folders.get(item.id);
      return folder === undefined ? null : (folder.parentId ?? "loose");
    }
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
    if (item.kind !== "chat" || typeof section !== "number") continue;
    const state = states.get(item.id);
    if (
      state !== "thinking" &&
      state !== "working" &&
      state !== "asking" &&
      state !== "waiting"
    ) {
      continue;
    }
    for (const { id } of folderChain(folders, section)) {
      const known = busy.get(id);
      if (known !== undefined && busyRank[known] >= busyRank[state]) break;
      busy.set(id, state);
    }
  }
  const names = new Map(bots.map((bot) => [bot.id, bot.name]));
  return {
    folders,
    chats,
    hidden,
    rooms,
    titleOf: ({ kind, id }) => {
      if (kind !== "chat")
        return (kind === "room" ? rooms : folders).get(id)?.title ?? null;
      const chat = chats.get(id);
      return chat === undefined ? null : chatTitle(chat, names);
    },
    items: (section) => sections.get(section) ?? NONE,
    sectionOf,
    canMoveFolder: (id, parentId) => canMoveFolder(tree.folders, id, parentId),
    busy,
  };
}

/** Who is in a folder: a bot, or with `avatar` a person. */
export interface Face {
  readonly key: string;
  readonly name: string;
  /** Only the user's own bot, never one of another person. */
  readonly botId?: number | undefined;
  readonly avatar?: string | undefined;
}

/** How many faces a closed folder shows. */
const FACES = 3;

function* facesIn(
  explorer: Explorer,
  names: ReadonlyMap<number, string>,
  folderId: number,
): Iterable<Face> {
  const bot = (name: string, botId: number | undefined): Face => ({
    key: botId === undefined ? `n:${name}` : `b:${String(botId)}`,
    name,
    botId,
  });
  for (const item of explorer.items(folderId)) {
    if (item.kind === "folder") {
      yield* facesIn(explorer, names, item.id);
      continue;
    }
    if (item.kind === "chat") {
      const chat = explorer.chats.get(item.id);
      if (chat === undefined) continue;
      const to = recipients(chat, names);
      for (const [at, name] of to.names.entries())
        yield bot(name, to.botIds[at]);
      continue;
    }
    const thread = explorer.rooms.get(item.id);
    const bots = thread?.bots ?? [];
    for (const [at, name] of bots.entries())
      yield bot(name, thread?.botIds?.[at]);
    const person = bots.length === 0 ? thread?.peers?.[0] : undefined;
    if (person !== undefined) {
      const { id, name, avatar } = person;
      yield { key: `p:${id}`, name, avatar };
    }
  }
}

/**
 * The first few bots in a folder and those below it, each once, in the order
 * of its chats. A shared room without a bot shows its first person.
 */
export function folderFaces(
  explorer: Explorer,
  names: ReadonlyMap<number, string>,
  folderId: number,
): readonly Face[] {
  const found = new Map<string, Face>();
  for (const face of facesIn(explorer, names, folderId)) {
    found.set(face.key, face);
    if (found.size === FACES) break;
  }
  return Array.from(found.values());
}

/**
 * The chats and shared rooms among `items`, in the order their rows show,
 * those of a folder in its place, without what is in the `closed` folders.
 */
export function* chatsAmong(
  explorer: Explorer,
  items: readonly ChatRoot[],
  closed: ReadonlySet<number>,
): Iterable<ChatRoot> {
  for (const item of items) {
    if (item.kind !== "folder") yield item;
    else if (!closed.has(item.id)) {
      yield* chatsAmong(explorer, explorer.items(item.id), closed);
    }
  }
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
 * there. Only chats may be pinned. The engine checks again.
 */
export function landingChanges(
  explorer: Explorer,
  item: ChatRoot,
  { section, beside, after }: Landing,
): readonly TreeChange[] {
  const from = explorer.sectionOf(item);
  if (
    from === null ||
    (item.kind !== "chat" && section === "pinned") ||
    (typeof section === "number" && !explorer.folders.has(section)) ||
    (beside !== null &&
      (sameItem(beside, item) || explorer.sectionOf(beside) !== section))
  ) {
    return [];
  }
  const changes: TreeChange[] = [];
  if (from !== section) {
    const folder = typeof section === "number" ? section : null;
    if (item.kind !== "chat") {
      if (item.kind === "folder" && !explorer.canMoveFolder(item.id, folder)) {
        return [];
      }
      changes.push({
        op: "move",
        kind: item.kind,
        id: item.id,
        folder_id: folder,
      });
    } else {
      const chat = explorer.chats.get(item.id);
      if (chat === undefined) return [];
      const pinned = section === "pinned";
      if (chat.pinned !== pinned) {
        changes.push({ op: "pin", id: chat.id, pinned });
      }
      if (!pinned && folderOf(explorer.folders, chat) !== folder) {
        changes.push({
          op: "move",
          kind: item.kind,
          id: item.id,
          folder_id: folder,
        });
      }
    }
  }
  if (beside !== null) {
    if (from === section) {
      const items = explorer.items(section);
      const at = items.findIndex((each) => sameItem(each, item));
      const neighbor = items[at + (after ? -1 : 1)];
      if (neighbor !== undefined && sameItem(neighbor, beside)) return [];
    }
    changes.push({
      op: "reorder",
      kind: item.kind,
      id: item.id,
      target_kind: beside.kind,
      target_id: beside.id,
      after,
    });
  }
  return changes;
}

/**
 * Chats, hidden ones too, matching every word of `query`, by title, bot or
 * participant name, or folder; the most recent first. A null query lists all
 * shown chats, without hidden ones, for the workspace's suggestions before
 * the user starts typing.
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
  const candidates =
    words === null
      ? explorer.chats.values()
      : [...explorer.chats.values(), ...explorer.hidden.values()];
  for (const chat of candidates) {
    if (words !== null) {
      const fields = [chat.title, ...recipients(chat, names).names];
      if (chat.folderId !== null) {
        for (const folder of folderChain(explorer.folders, chat.folderId)) {
          fields.push(folder.title);
        }
      }
      const text = searchKey(fields.join("\n"));
      if (!words.every((word) => text.includes(word))) continue;
    }
    found.push(chat);
  }
  return found.sort((a, b) => b.activity - a.activity || b.id - a.id);
}
