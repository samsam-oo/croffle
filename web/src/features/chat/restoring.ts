import { useSyncExternalStore } from "react";

import type { ChatTree, Engine, TreeChange } from "../connection";
import { archiveIndex, folderChain } from "../roster/explorer";
import { keepArchivePlace } from "../settings/archivePlace";

/** Where a chat is that is brought back from the archive. */
export interface StoredChat {
  /** The chat's ID; 0 for a room that is not among the chats. */
  readonly id: number;
  readonly archived: boolean;
  readonly folderId: number | null;
}

/** An archived chat on its way back, or one that did not come back. */
export interface Restoring {
  readonly state: "busy" | "failed";
  /** The archived folder that comes back with it. */
  readonly folder: string | undefined;
}

/** By `keyOf`. */
let chats: ReadonlyMap<string, Restoring> = new Map();
const listeners = new Set<() => void>();

const keyOf = (engineKey: string, id: number) => `${engineKey}:${String(id)}`;

function set(key: string, restoring: Restoring | null) {
  const next = new Map(chats);
  if (restoring === null) next.delete(key);
  else next.set(key, restoring);
  chats = next;
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/**
 * What became of bringing the chat back. The tree has it back from the press
 * on, unless the engine refuses: until the engine answered, it is still to be
 * shown as archived.
 */
export function useRestoring(
  engineKey: string,
  id: number | undefined,
): Restoring | undefined {
  return useSyncExternalStore(subscribe, () =>
    id === undefined ? undefined : chats.get(keyOf(engineKey, id)),
  );
}

/** The title of the archived folder nearest to `chat`. */
export function archivedFolder(
  tree: ChatTree | undefined,
  { folderId }: StoredChat,
): string | undefined {
  const folders = tree?.folders ?? [];
  const id = archiveIndex(folders).archivedBy(folderId);
  return folders.find((folder) => folder.id === id)?.title;
}

/** Brings `chat` back, with every archived folder it is in. */
export function restoreChat(
  { key, tree, changeTree }: Pick<Engine, "key" | "tree" | "changeTree">,
  chat: StoredChat,
): void {
  const folders = new Map(tree?.folders.map((folder) => [folder.id, folder]));
  const steps: TreeChange[] = [];
  for (const { id, archived } of folderChain(folders, chat.folderId)) {
    if (archived) {
      steps.push({ op: "archive", kind: "folder", id, archived: false });
    }
  }
  if (chat.archived) {
    steps.push({ op: "archive", kind: "chat", id: chat.id, archived: false });
  }
  const [first, ...then] = steps;
  if (first === undefined || changeTree === undefined) return;
  const at = keyOf(key, chat.id);
  const folder = archivedFolder(tree, chat);
  set(at, { state: "busy", folder });
  changeTree(first, ...then).then(
    () => {
      // The list has one chat less, so its place is another.
      keepArchivePlace(null);
      set(at, null);
    },
    () => {
      set(at, { state: "failed", folder });
    },
  );
}

/** Forgets that `id` did not come back, once the user saw that. */
export function forgetFailure(engineKey: string, id: number): void {
  const key = keyOf(engineKey, id);
  if (chats.get(key)?.state === "failed") set(key, null);
}
