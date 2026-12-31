import { same, sameElements } from "../chat/kept";
import type { Bot, ChatFolder, ChatRoot, ChatTree, TreeChange } from "./types";

/** Title of each bot's primary direct chat. */
export const PRIMARY_TITLE = "General";
/**
 * Title of a new chat; the engine shows its first message instead until it
 * is named.
 */
export const NEW_CHAT_TITLE = "New chat";
/** Longest chat or folder title, in characters after trimming. */
export const MAX_TITLE_CHARS = 80;
/** Fewest and most participants of a group chat, lead included. */
export const MIN_MEMBERS = 2;
export const MAX_MEMBERS = 64;

/**
 * The tree of each bot's primary direct chat alone, as `GET /api/bots`
 * lists them: what stands in until the engine's tree loads.
 */
export function primaryTree(bots: readonly Bot[]): ChatTree {
  return {
    chats: bots.map((bot) => ({
      id: Number(bot.sessionId),
      botId: bot.id,
      members: [],
      title: PRIMARY_TITLE,
      folderId: null,
      pinned: false,
      archived: false,
      activity: 0,
    })),
    folders: [],
  };
}

/**
 * `next` with each item that reads as it did in `last` the same object, and
 * `last` itself when all of it does.
 */
export function keepById<T extends { readonly id: number }>(
  last: readonly T[],
  next: readonly T[],
): readonly T[] {
  // Only what moved has to be looked for.
  let known: Map<number, T> | undefined;
  const list = next.map((item, at) => {
    let before = last[at];
    if (before?.id !== item.id) {
      known ??= new Map(last.map((entry) => [entry.id, entry]));
      before = known.get(item.id);
    }
    return before !== undefined && same(before, item) ? before : item;
  });
  return sameElements(last, list) ? last : list;
}

/** As `keepById`, for a whole tree. */
export function keepTree(last: ChatTree | null, next: ChatTree): ChatTree {
  if (last === null) return next;
  const chats = keepById(last.chats, next.chats);
  const folders = keepById(last.folders, next.folders);
  const rooms = next.rooms && keepById(last.rooms ?? [], next.rooms);
  const order = same(last.order, next.order) ? last.order : next.order;
  return chats === last.chats &&
    folders === last.folders &&
    rooms === last.rooms &&
    order === last.order
    ? last
    : {
        chats,
        folders,
        ...(rooms === undefined ? {} : { rooms }),
        ...(order === undefined ? {} : { order }),
      };
}

/** Every parent chain must reach the root in at most eight steps. */
function validParents(parents: ReadonlyMap<number, number | null>): boolean {
  for (const id of parents.keys()) {
    let current: number | null = id;
    for (let depth = 0; current !== null; depth++) {
      if (depth === 8) return false;
      const parent = parents.get(current);
      if (parent === undefined) return false;
      current = parent;
    }
  }
  return true;
}

function parentMap(folders: readonly ChatFolder[]) {
  const parents = new Map<number, number | null>();
  for (const folder of folders) parents.set(folder.id, folder.parentId ?? null);
  return parents;
}

export function validFolders(folders: readonly ChatFolder[]): boolean {
  const parents = parentMap(folders);
  return parents.size === folders.length && validParents(parents);
}

/** Check the resulting depth of the whole subtree, not just the moved row. */
export function canMoveFolder(
  folders: readonly ChatFolder[],
  id: number,
  parentId: number | null,
): boolean {
  const parents = parentMap(folders);
  if (parents.size !== folders.length || !parents.has(id)) return false;
  parents.set(id, parentId);
  return validParents(parents);
}

/** Validate successive moves against the preceding steps of the same drop. */
export function validFolderMoves(
  folders: readonly ChatFolder[],
  steps: readonly TreeChange[],
): boolean {
  let parents: Map<number, number | null> | undefined;
  for (const step of steps) {
    if (step.op !== "move" || step.kind !== "folder") continue;
    parents ??= parentMap(folders);
    if (!parents.has(step.id)) return false;
    parents.set(step.id, step.folder_id);
    if (!validParents(parents)) return false;
  }
  return true;
}

/**
 * A change that only puts an item in another place, the archive included, or
 * opens or closes a folder. The tree shows it from the moment it is asked
 * for, and takes it back when the engine refuses it.
 */
export type Placement = Extract<
  TreeChange,
  { readonly op: "pin" | "move" | "reorder" | "archive" | "fold" }
>;

export function isPlacement(change: TreeChange): change is Placement {
  return (
    change.op === "pin" ||
    change.op === "move" ||
    change.op === "reorder" ||
    change.op === "archive" ||
    change.op === "fold"
  );
}

/**
 * `tree` as the engine arranges it after `change`; `tree` itself when it is
 * so already or lacks what the change names.
 */
export function place(tree: ChatTree, change: Placement): ChatTree {
  if (change.op === "reorder") {
    const { order } = tree;
    if (order === undefined) return tree;
    const find = (kind: ChatRoot["kind"], id: number) =>
      order.findIndex((each) => each.kind === kind && each.id === id);
    const from = find(change.kind, change.id);
    const beside = find(change.target_kind, change.target_id);
    const item = order[from];
    if (item === undefined || beside < 0) return tree;
    const to = beside - (from < beside ? 1 : 0) + (change.after ? 1 : 0);
    if (to === from) return tree;
    const arranged = order.slice();
    arranged.splice(from, 1);
    arranged.splice(to, 0, item);
    return { ...tree, order: arranged };
  }
  if (change.op === "move" && change.kind === "room") {
    const { id, folder_id: folderId } = change;
    if (!tree.rooms) return tree;
    const at = tree.rooms.findIndex((room) => room.id === id);
    const room = tree.rooms[at];
    if (!room || (room.folderId ?? null) === folderId) return tree;
    const rooms = tree.rooms.slice();
    rooms[at] =
      folderId === null ? { id, roomId: room.roomId } : { ...room, folderId };
    return { ...tree, rooms };
  }
  if (
    change.op === "fold" ||
    (change.op === "archive" && change.kind === "folder")
  ) {
    const { id } = change;
    const at = tree.folders.findIndex((folder) => folder.id === id);
    const folder = tree.folders[at];
    if (
      folder === undefined ||
      (change.op === "fold"
        ? folder.closed === change.closed
        : folder.archived === change.archived)
    ) {
      return tree;
    }
    const folders = tree.folders.slice();
    folders[at] = {
      ...folder,
      ...(change.op === "fold"
        ? { closed: change.closed }
        : { archived: change.archived }),
    };
    return { ...tree, folders };
  }
  if (change.op === "move" && change.kind === "folder") {
    const { id, folder_id: parentId } = change;
    const at = tree.folders.findIndex((folder) => folder.id === id);
    const folder = tree.folders[at];
    if (
      folder === undefined ||
      (folder.parentId ?? null) === parentId ||
      !canMoveFolder(tree.folders, id, parentId)
    ) {
      return tree;
    }
    const moved = { ...folder };
    if (parentId === null) delete moved.parentId;
    else moved.parentId = parentId;
    const folders = tree.folders.slice();
    folders[at] = moved;
    return { ...tree, folders };
  }
  const at = tree.chats.findIndex((chat) => chat.id === change.id);
  const chat = tree.chats[at];
  if (change.op === "archive") {
    const { archived } = change;
    // Archiving a hidden chat ends its hiding.
    const shown = archived && chat?.hidden === true;
    if (chat === undefined || (chat.archived === archived && !shown)) {
      return tree;
    }
    const chats = tree.chats.slice();
    chats[at] = { ...chat, archived, ...(shown ? { hidden: false } : {}) };
    return { ...tree, chats };
  }
  if (
    chat === undefined ||
    (change.op === "pin"
      ? chat.pinned === change.pinned
      : chat.folderId === change.folder_id)
  ) {
    return tree;
  }
  const chats = tree.chats.slice();
  chats[at] =
    change.op === "pin"
      ? { ...chat, pinned: change.pinned }
      : { ...chat, folderId: change.folder_id };
  return { ...tree, chats };
}

function isId(value: unknown): value is number {
  return Number.isSafeInteger(value) && (value as number) > 0;
}

function isPlace(value: unknown): value is number | null {
  return value === null || isId(value);
}

function isKind(value: unknown): value is "chat" | "folder" {
  return value === "chat" || value === "folder";
}

function isOrderKind(value: unknown): value is ChatRoot["kind"] {
  return value === "room" || isKind(value);
}

/** The trimmed title, or null when empty, too long, or holding controls. */
function title(value: unknown): string | null {
  if (typeof value !== "string") {
    return null;
  }
  const trimmed = value.trim();
  const chars = Array.from(trimmed).length;
  return chars === 0 || chars > MAX_TITLE_CHARS || /\p{Cc}/u.test(trimmed)
    ? null
    : trimmed;
}

/**
 * The change as sent: only its own fields, the title trimmed. Null when it
 * is malformed; the engine checks the rest, such as which IDs exist.
 */
export function checkChange(change: TreeChange): TreeChange | null {
  switch (change.op) {
    case "chat": {
      const name = title(change.title);
      const { bot_id: lead, members } = change;
      const group =
        members.length === 0 ||
        (members.length >= MIN_MEMBERS &&
          members.length <= MAX_MEMBERS &&
          members.every(isId) &&
          new Set(members).size === members.length &&
          members.includes(lead));
      return name === null ||
        !isId(lead) ||
        !group ||
        !isPlace(change.folder_id)
        ? null
        : {
            op: "chat",
            bot_id: lead,
            members: [...members],
            title: name,
            folder_id: change.folder_id,
          };
    }
    case "folder": {
      const name = title(change.title);
      return name === null ? null : { op: "folder", title: name };
    }
    case "rename": {
      const name = title(change.title);
      return name === null || !isKind(change.kind) || !isId(change.id)
        ? null
        : { op: "rename", kind: change.kind, id: change.id, title: name };
    }
    case "reorder":
      return !isOrderKind(change.kind) ||
        !isId(change.id) ||
        !isOrderKind(change.target_kind) ||
        !isId(change.target_id) ||
        (change.kind === change.target_kind &&
          change.id === change.target_id) ||
        typeof change.after !== "boolean"
        ? null
        : {
            op: "reorder",
            kind: change.kind,
            id: change.id,
            target_kind: change.target_kind,
            target_id: change.target_id,
            after: change.after,
          };
    case "move":
      return !isOrderKind(change.kind) ||
        !isId(change.id) ||
        !isPlace(change.folder_id) ||
        (change.kind === "folder" && change.id === change.folder_id)
        ? null
        : {
            op: "move",
            kind: change.kind,
            id: change.id,
            folder_id: change.folder_id,
          };
    case "pin":
      // Pin IDs always name chats, never same-numbered rooms or folders.
      return "kind" in change ||
        !isId(change.id) ||
        typeof change.pinned !== "boolean"
        ? null
        : { op: "pin", id: change.id, pinned: change.pinned };
    case "archive":
      return !isKind(change.kind) ||
        !isId(change.id) ||
        typeof change.archived !== "boolean"
        ? null
        : {
            op: "archive",
            kind: change.kind,
            id: change.id,
            archived: change.archived,
          };
    case "fold":
      // Its ID always names a folder.
      return "kind" in change ||
        !isId(change.id) ||
        typeof change.closed !== "boolean"
        ? null
        : { op: "fold", id: change.id, closed: change.closed };
    case "hide":
      // As with pins, its ID always names a chat.
      return "kind" in change ||
        !isId(change.id) ||
        typeof change.hidden !== "boolean"
        ? null
        : { op: "hide", id: change.id, hidden: change.hidden };
    case "organize":
      return { op: "organize" };
    case "undo_organize":
      return isId(change.id) ? { op: "undo_organize", id: change.id } : null;
    default:
      return null;
  }
}
