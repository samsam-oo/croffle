import type { Bot, ChatFolder, ChatRoom, ChatTree } from "../connection";
import { chatScope, folderDepth, MAX_FOLDER_DEPTH } from "./TreeDialogModel";

/**
 * Row keys of the explorer, unique among its rows: `s:` a section, `b:` a
 * bot, `f:` a folder, `c:` a chat at its place in the tree, `p:` a chat's
 * pinned shortcut.
 */
export type RowKey = string;

export const SECTION = {
  pinned: "s:pinned",
  groups: "s:groups",
  bots: "s:bots",
  archive: "s:archive",
} as const;

export const botKey = (id: number): RowKey => `b:${String(id)}`;
export const folderKey = (id: number): RowKey => `f:${String(id)}`;
export const chatKey = (id: number): RowKey => `c:${String(id)}`;

/** The folder scope of a chat or folder: its bot, or null for group chats. */
export type Scope = number | null;

/**
 * A chat's state for the explorer: what its bot is doing now, or else
 * whether its last turn failed or its last node action completed.
 */
export type ChatState =
  "idle" | "thinking" | "working" | "waiting" | "blocked" | "done";

/** A busy state, the ones aggregated to every ancestor row. */
export type Busy = Extract<ChatState, "thinking" | "working" | "waiting">;

/** Which busy state an ancestor shows when several descendants are busy. */
const busyRank: Readonly<Record<Busy, number>> = {
  thinking: 1,
  working: 2,
  waiting: 3,
};

/** Where a chat or folder may be dropped: a folder, or a scope's top level. */
export interface Target {
  readonly scope: Scope;
  readonly folderId: number | null;
}

/** The chat or folder being dragged. */
export interface Dragged {
  readonly kind: "chat" | "folder";
  readonly id: number;
}

/**
 * The explorer's view of one tree: children by place, archive state, and
 * the busy state every ancestor shows.
 */
export interface Explorer {
  readonly folders: ReadonlyMap<number, ChatFolder>;
  /** Primary direct chats, one per bot: the bot's own session. */
  readonly primary: ReadonlySet<number>;
  /** Folders under a folder or a scope's top level, sorted by title. */
  readonly folderChildren: (target: Target) => readonly ChatFolder[];
  /** Chats in a folder or a scope's top level, primary first, then recent. */
  readonly chatChildren: (target: Target) => readonly ChatRoom[];
  /** Whether a folder or any folder above it is archived. */
  readonly hiddenFolder: (id: number | null) => boolean;
  /** Archived chats and folders not under another archived folder. */
  readonly archive: {
    readonly folders: readonly ChatFolder[];
    readonly chats: readonly ChatRoom[];
  };
  /** Pinned chats still in the tree, most recent first. */
  readonly pinned: readonly ChatRoom[];
  /** Ancestor rows of a chat's tree row, outermost first. */
  readonly ancestors: (chat: ChatRoom) => readonly RowKey[];
  /** The busy state each ancestor row shows, if any. */
  readonly busy: ReadonlyMap<RowKey, Busy>;
  /** Folder titles from the top level down to a chat's folder. */
  readonly path: (folderId: number | null) => readonly string[];
}

function placeKey(target: Target): string {
  if (target.folderId !== null) return folderKey(target.folderId);
  return target.scope === null ? "g" : botKey(target.scope);
}

/** Orders chats: each bot's primary chat first, then the most recent. */
function chatOrder(primary: ReadonlySet<number>) {
  return (a: ChatRoom, b: ChatRoom) =>
    Number(primary.has(b.id)) - Number(primary.has(a.id)) ||
    b.activity - a.activity ||
    b.id - a.id;
}

export function explore(
  tree: ChatTree,
  bots: readonly Bot[],
  states: ReadonlyMap<number, ChatState | undefined>,
): Explorer {
  const folders = new Map(tree.folders.map((folder) => [folder.id, folder]));
  const primary = new Set(bots.map((bot) => Number(bot.sessionId)));
  const folderLists = new Map<string, ChatFolder[]>();
  const chatLists = new Map<string, ChatRoom[]>();
  const push = <T>(lists: Map<string, T[]>, key: string, item: T) => {
    const list = lists.get(key);
    if (list === undefined) lists.set(key, [item]);
    else list.push(item);
  };
  /** A folder of another scope or a missing one counts as the top level. */
  const placeOf = (scope: Scope, folderId: number | null): Target => {
    const folder = folderId === null ? undefined : folders.get(folderId);
    return {
      scope,
      folderId: folder?.botId === scope ? folderId : null,
    };
  };
  for (const folder of tree.folders) {
    push(folderLists, placeKey(placeOf(folder.botId, folder.parentId)), folder);
  }
  for (const chat of tree.chats) {
    push(chatLists, placeKey(placeOf(chatScope(chat), chat.folderId)), chat);
  }
  for (const list of folderLists.values()) {
    list.sort((a, b) => a.title.localeCompare(b.title) || a.id - b.id);
  }
  const order = chatOrder(primary);
  for (const list of chatLists.values()) list.sort(order);

  /** Folder IDs from `id` up to the top level, cycles cut. */
  const chain = (id: number | null): number[] => {
    const ids: number[] = [];
    for (
      let at = id === null ? undefined : folders.get(id);
      at !== undefined && !ids.includes(at.id);
      at = at.parentId === null ? undefined : folders.get(at.parentId)
    ) {
      ids.push(at.id);
    }
    return ids;
  };
  const hiddenFolder = (id: number | null) =>
    chain(id).some((at) => folders.get(at)?.archived === true);
  const parentOf = (folder: ChatFolder) =>
    placeOf(folder.botId, folder.parentId).folderId;
  const chatFolder = (chat: ChatRoom) =>
    placeOf(chatScope(chat), chat.folderId).folderId;

  const archive = {
    folders: tree.folders
      .filter((folder) => folder.archived && !hiddenFolder(parentOf(folder)))
      .sort((a, b) => a.title.localeCompare(b.title) || a.id - b.id),
    chats: tree.chats
      .filter((chat) => chat.archived && !hiddenFolder(chatFolder(chat)))
      .sort(order),
  };
  const inTree = (chat: ChatRoom) =>
    !chat.archived && !hiddenFolder(chatFolder(chat));

  /** Rows above a chat's row, outermost first. */
  const ancestors = (chat: ChatRoom): RowKey[] => {
    const folderIds = chain(chatFolder(chat)).reverse();
    const scope = chatScope(chat);
    if (!inTree(chat)) {
      // Under Archive: from the outermost archived folder down.
      const first = folderIds.findIndex(
        (id) => folders.get(id)?.archived === true,
      );
      return [
        SECTION.archive,
        ...(first < 0 ? [] : folderIds.slice(first)).map(folderKey),
      ];
    }
    return [
      scope === null ? SECTION.groups : SECTION.bots,
      ...(scope === null ? [] : [botKey(scope)]),
      ...folderIds.map(folderKey),
    ];
  };

  const busy = new Map<RowKey, Busy>();
  for (const chat of tree.chats) {
    const state = states.get(chat.id);
    if (state !== "thinking" && state !== "working" && state !== "waiting") {
      continue;
    }
    const keys = ancestors(chat);
    if (chat.pinned && inTree(chat)) keys.push(SECTION.pinned);
    for (const key of keys) {
      const shown = busy.get(key);
      if (shown === undefined || busyRank[state] > busyRank[shown]) {
        busy.set(key, state);
      }
    }
  }

  return {
    folders,
    primary,
    folderChildren: (target) => folderLists.get(placeKey(target)) ?? [],
    chatChildren: (target) => chatLists.get(placeKey(target)) ?? [],
    hiddenFolder,
    archive,
    pinned: tree.chats
      .filter((chat) => chat.pinned && inTree(chat))
      .sort(order),
    ancestors,
    busy,
    path: (folderId) =>
      chain(folderId)
        .reverse()
        .map((id) => folders.get(id)?.title ?? ""),
  };
}

/** Levels a folder takes with everything under it: 1 for an empty folder. */
function height(explorer: Explorer, folder: ChatFolder): number {
  return (
    1 +
    Math.max(
      0,
      ...explorer
        .folderChildren({ scope: folder.botId, folderId: folder.id })
        .map((child) => height(explorer, child)),
    )
  );
}

/**
 * Whether `dragged` may be dropped on `target`: both still in the tree and
 * outside the archive, the same scope, a place it is not already in, never
 * a folder into itself or below itself, and no deeper than folders may
 * nest. The engine checks again.
 */
export function canDrop(
  explorer: Explorer,
  tree: ChatTree,
  dragged: Dragged,
  target: Target,
): boolean {
  if (target.folderId !== null) {
    const into = explorer.folders.get(target.folderId);
    if (into?.botId !== target.scope || explorer.hiddenFolder(into.id)) {
      return false;
    }
  }
  /** Where an item of the target's scope shows: a missing folder or one of another scope is the top level. */
  const shownIn = (folderId: number | null) =>
    folderId !== null && explorer.folders.get(folderId)?.botId === target.scope
      ? folderId
      : null;
  if (dragged.kind === "chat") {
    const chat = tree.chats.find((item) => item.id === dragged.id);
    return (
      chat !== undefined &&
      !chat.archived &&
      !explorer.hiddenFolder(chat.folderId) &&
      chatScope(chat) === target.scope &&
      shownIn(chat.folderId) !== target.folderId
    );
  }
  const folder = explorer.folders.get(dragged.id);
  if (
    folder?.botId !== target.scope ||
    explorer.hiddenFolder(folder.id) ||
    shownIn(folder.parentId) === target.folderId
  ) {
    return false;
  }
  for (
    let at =
      target.folderId === null
        ? undefined
        : explorer.folders.get(target.folderId);
    at !== undefined;
    at = at.parentId === null ? undefined : explorer.folders.get(at.parentId)
  ) {
    if (at.id === folder.id) return false;
  }
  const below =
    target.folderId === null ? 0 : folderDepth(tree, target.folderId);
  return below + height(explorer, folder) <= MAX_FOLDER_DEPTH;
}

/**
 * Chats matching every word of `query`, by title, bot or participant name,
 * or folder path; archived ones included. Most recent first.
 */
export function search(
  explorer: Explorer,
  tree: ChatTree,
  names: ReadonlyMap<number, string>,
  query: string,
): readonly ChatRoom[] {
  const words = query.toLocaleLowerCase().split(/\s+/u).filter(Boolean);
  if (words.length === 0) return [];
  return tree.chats
    .filter((chat) => {
      const owners = chat.members.length === 0 ? [chat.botId] : chat.members;
      const text = [
        chat.title,
        ...owners.map((id) => names.get(id) ?? ""),
        ...explorer.path(chat.folderId),
      ]
        .join("\n")
        .toLocaleLowerCase();
      return words.every((word) => text.includes(word));
    })
    .sort(chatOrder(explorer.primary));
}
