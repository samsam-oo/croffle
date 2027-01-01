import type { t as Translate } from "../../i18n";
import type { Bot, ChatRoom, ChatTree, TreeChange } from "../connection";
import { botLabels, shownTitle } from "../labels";
import { isSilent } from "../people/roomRows";
import type { SharedThread } from "../people/threads";
import {
  archiveIndex,
  folderChain,
  isUnusedPrimary,
  recipients,
} from "../roster/explorer";
import { messagePage } from "../shell/navigation";
import type { ArchivedChat, ArchiveMessageMatch } from "./archive";
import { chatDetail, inFolder } from "./PutAwayChats";

export type ClosedArchive = Pick<SharedThread, "id" | "title"> &
  Partial<Pick<SharedThread, "bots" | "botIds" | "peers" | "history">>;

export interface ArchiveItem {
  readonly key: string;
  readonly kind: "chat" | "folder" | "closed";
  readonly title: string;
  readonly detail: string;
  readonly location: string;
  readonly bots: readonly {
    readonly id: number | undefined;
    readonly name: string;
  }[];
  readonly people: readonly string[];
  readonly messageCount: number | undefined;
  readonly created: number | undefined;
  readonly active: number | undefined;
  readonly archived: number | undefined;
  readonly change: TreeChange | undefined;
  /** What it opens, as a page of the workspace: nothing for a folder. */
  readonly page: string | undefined;
  /** A closed chat with friends. */
  readonly roomId: string | undefined;
  readonly match: Pick<ArchiveMessageMatch, "snippet"> | undefined;
}

/** The tree, rather than search results, decides which outer archives exist. */
export function archiveItems(
  tree: ChatTree | undefined,
  bots: readonly Bot[],
  closed: readonly ClosedArchive[],
  metadata: readonly ArchivedChat[] | undefined,
  matches: readonly ArchivedChat[] | undefined,
  bodyTerm: string | undefined,
  t: typeof Translate,
): ArchiveItem[] {
  const names = botLabels(bots);
  const folders = new Map(tree?.folders.map((folder) => [folder.id, folder]));
  const index = archiveIndex(tree?.folders ?? []);
  const byId = new Map(metadata?.map((chat) => [chat.id, chat]));
  const hitById = new Map(
    matches?.map((chat) => [chat.id, chat.message_match]),
  );
  const location = (id: number | null | undefined) => {
    const path = Array.from(
      folderChain(folders, id),
      ({ title }) => title,
    ).reverse();
    return [t("roster.chats"), ...path].join(" › ");
  };
  const closedIds = new Set(closed.map(({ id }) => id));
  /** The closed rooms whose posts are in the log, by their IDs. */
  const logged = new Map<string, ChatRoom>();
  const eligible: ChatRoom[] = [];
  for (const chat of tree?.chats ?? []) {
    if (chat.room !== undefined && closedIds.has(chat.room))
      logged.set(chat.room, chat);
    else if (chat.hidden !== true && !isUnusedPrimary(chat, bots))
      eligible.push(chat);
  }
  const outerArchive = new Map<number, number>();
  for (const folder of folders.values()) {
    for (const ancestor of folderChain(folders, folder.id)) {
      if (ancestor.archived) outerArchive.set(folder.id, ancestor.id);
    }
  }
  const contentsByFolder = new Map<number, ChatRoom[]>();
  const returningByFolder = new Map<number, number>();
  const sharedFolders = new Set<number>();
  const placements = new Map(tree?.rooms?.map((room) => [room.roomId, room]));
  for (const chat of eligible) {
    const outer =
      chat.folderId === null ? undefined : outerArchive.get(chat.folderId);
    if (outer !== undefined) {
      const contents = contentsByFolder.get(outer);
      if (contents === undefined) contentsByFolder.set(outer, [chat]);
      else contents.push(chat);
    }
    const nearest = index.archivedBy(chat.folderId);
    if (!chat.archived && nearest !== undefined) {
      returningByFolder.set(nearest, (returningByFolder.get(nearest) ?? 0) + 1);
    }
  }
  for (const room of placements.values()) {
    const outer =
      room.folderId === undefined ? undefined : outerArchive.get(room.folderId);
    if (outer !== undefined) sharedFolders.add(outer);
    const nearest = index.archivedBy(room.folderId ?? null);
    if (nearest !== undefined && !closedIds.has(room.roomId)) {
      returningByFolder.set(nearest, (returningByFolder.get(nearest) ?? 0) + 1);
    }
  }
  const items: ArchiveItem[] = [];
  for (const folder of tree?.folders ?? []) {
    if (!folder.archived || index.hiddenFolder(folder.parentId ?? null))
      continue;
    const contents = contentsByFolder.get(folder.id) ?? [];
    const hasSharedRooms = sharedFolders.has(folder.id);
    const returning = returningByFolder.get(folder.id) ?? 0;
    const records = contents.flatMap((chat) => {
      const record = byId.get(chat.id);
      return record === undefined ? [] : [record];
    });
    const ids = new Set(
      contents.flatMap((chat) => recipients(chat, names, t).botIds),
    );
    const hits = contents.flatMap((chat) => {
      const match = hitById.get(chat.id);
      return match === null || match === undefined ? [] : [match];
    });
    const detail =
      returning === 0
        ? t("settings.chats.folder")
        : t("settings.chats.folderOf", { count: returning });
    items.push({
      key: `folder:${String(folder.id)}`,
      kind: "folder",
      title: folder.title,
      detail: inFolder(t, detail, folders, folder.parentId),
      location: `${location(folder.parentId)} › ${folder.title}`,
      bots: Array.from(ids, (id) => ({
        id,
        name: names.get(id) ?? t("roster.unknownBot"),
      })),
      people: [],
      messageCount:
        !hasSharedRooms &&
        records.length === contents.length &&
        metadata !== undefined
          ? records.reduce((sum, chat) => sum + chat.message_count, 0)
          : undefined,
      // The tree has no folder creation/archive timestamps. Never substitute a child's date.
      created: undefined,
      active: records.reduce<number | undefined>(
        (latest, chat) =>
          chat.last_message_at_ms === null
            ? latest
            : Math.max(latest ?? 0, chat.last_message_at_ms),
        undefined,
      ),
      archived: undefined,
      change: { op: "archive", kind: "folder", id: folder.id, archived: false },
      page: undefined,
      roomId: undefined,
      match: hits.reduce<ArchiveMessageMatch | undefined>(
        (latest, hit) =>
          latest === undefined || hit.cursor > latest.cursor ? hit : latest,
        undefined,
      ),
    });
  }
  for (const chat of eligible) {
    if (!chat.archived || index.hiddenFolder(chat.folderId)) continue;
    const record = byId.get(chat.id);
    const members = recipients(chat, names, t);
    const hit = hitById.get(chat.id) ?? undefined;
    items.push({
      key: `chat:${String(chat.id)}`,
      kind: "chat",
      title: shownTitle(chat.title, t),
      detail: chatDetail(t, chat, names, folders),
      location: location(chat.folderId),
      bots: members.botIds.map((id, at) => ({
        id,
        name: members.names[at] ?? t("roster.unknownBot"),
      })),
      people: [],
      messageCount: record?.message_count,
      created: record?.first_message_at_ms ?? record?.created_at_ms,
      active: record?.last_message_at_ms ?? undefined,
      archived: record?.archived_at_ms ?? undefined,
      change: { op: "archive", kind: "chat", id: chat.id, archived: false },
      page:
        hit === undefined
          ? String(chat.id)
          : messagePage(BigInt(chat.id), BigInt(hit.cursor)),
      roomId: undefined,
      match: hit,
    });
  }
  for (const room of closed) {
    const placement = placements.get(room.id);
    const chat = logged.get(room.id);
    const record = chat && byId.get(chat.id);
    let messageCount = room.history === undefined ? record?.message_count : 0;
    let created = record?.first_message_at_ms ?? undefined;
    let active = record?.last_message_at_ms ?? undefined;
    let match: ArchiveItem["match"] =
      (chat && hitById.get(chat.id)) ?? undefined;
    const words = bodyTerm?.split(/\s+/u);
    const messages = room.history?.room.messages ?? [];
    for (let at = 0; at < messages.length; at += 1) {
      const message = messages[at];
      if (
        message === undefined ||
        isSilent(message) ||
        (message.kind !== "message" && message.kind !== "reply")
      )
        continue;
      messageCount = (messageCount ?? 0) + 1;
      const time = room.history?.sent_at?.[at];
      if (time !== undefined && time > 0) {
        created = Math.min(created ?? time, time);
        active = Math.max(active ?? time, time);
      }
      if (words === undefined) continue;
      const folded = message.text.normalize("NFKC").toLocaleLowerCase();
      if (!words.every((word) => folded.includes(word))) continue;
      // Only the newest matching visible post contributes a short excerpt.
      const text = message.text.replace(/\s+/gu, " ").trim();
      const hit = text.toLocaleLowerCase().indexOf(words[0] ?? "");
      const start = Math.max(0, hit - 48);
      const end = Math.min(text.length, start + 180);
      match = {
        snippet: `${start > 0 ? "…" : ""}${text.slice(start, end)}${end < text.length ? "…" : ""}`,
      };
    }
    items.push({
      key: `closed:${room.id}`,
      kind: "closed",
      title: shownTitle(room.title, t),
      detail: t("roster.archiveUi.closed"),
      location:
        chat !== undefined
          ? location(chat.folderId)
          : placement === undefined
            ? t("roster.archiveUi.unknown")
            : location(placement.folderId),
      bots: (room.bots ?? []).map((name, at) => ({
        id: room.botIds?.[at],
        name,
      })),
      people: room.peers?.map(({ name }) => name) ?? [],
      messageCount,
      created,
      active,
      archived: undefined,
      change: undefined,
      page: `shared/${room.id}`,
      roomId: room.id,
      match,
    });
  }
  return items;
}
