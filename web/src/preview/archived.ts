import type { Bot, ChatEvent, ChatTree } from "../features/connection";
import type {
  ArchiveCursor,
  ArchivedChat,
  ArchiveMessageMatch,
  ArchiveQuery,
  ArchiveSort,
} from "../features/settings/archive";

/** DEV only: reads the same mutable fixture tree as the chat list. */
interface Source {
  readonly tree: () => ChatTree;
  readonly events: () => readonly ChatEvent[];
  readonly bots: readonly Bot[];
}

let source: Source | null = null;
const LOADED = Date.now();
const DAY = 86_400_000;
const START = new URLSearchParams(window.location.search).get("archive");

export function connectArchived(
  tree: () => ChatTree,
  events: () => readonly ChatEvent[],
  bots: readonly Bot[],
): () => void {
  const shown = { tree, events, bots };
  source = shown;
  return () => {
    if (source === shown) source = null;
  };
}

function matchingMessage(
  events: readonly ChatEvent[],
  words: readonly string[],
): ArchiveMessageMatch | null {
  if (words.length === 0) return null;
  for (let index = events.length - 1; index >= 0; index--) {
    const event = events[index];
    if (
      event === undefined ||
      (event.kind !== "user" && event.kind !== "assistant")
    )
      continue;
    const lowered = event.text.toLowerCase();
    if (!words.every((word) => lowered.includes(word))) continue;
    const start = Math.max(0, lowered.indexOf(words[0] ?? "") - 48);
    const excerpt = event.text
      .slice(start, start + 160)
      .replace(/\s+/gu, " ")
      .trim();
    return {
      cursor: Number(event.cursor),
      bot_id: Number(event.botId),
      role: event.kind,
      created_at_ms: Number(event.createdAtMs),
      snippet: `${start === 0 ? "" : "…"}${excerpt}${start + 160 < event.text.length ? "…" : ""}`,
    };
  }
  return null;
}

function entries(shown: Source, query: ArchiveQuery): ArchivedChat[] {
  const tree = shown.tree();
  const folders = new Map(tree.folders.map((folder) => [folder.id, folder]));
  const bots = new Map(shown.bots.map((bot) => [bot.id, bot.name]));
  const events = new Map<number, ChatEvent[]>();
  for (const event of shown.events()) {
    const chatId = Number(event.sessionId);
    const kept = events.get(chatId);
    if (kept === undefined) events.set(chatId, [event]);
    else kept.push(event);
  }
  const words =
    query.q?.trim().toLowerCase().split(/\s+/u).filter(Boolean) ?? [];
  const found: ArchivedChat[] = [];
  for (const chat of tree.chats) {
    if (chat.hidden) continue;
    const path: ArchivedChat["folder_path"][number][] = [];
    let folderId = chat.folderId;
    while (folderId !== null && path.length < 8) {
      const folder = folders.get(folderId);
      if (folder === undefined) break;
      path.unshift({
        id: folder.id,
        title: folder.title,
        archived: folder.archived,
      });
      folderId = folder.parentId ?? null;
    }
    const byFolder = path.some((folder) => folder.archived);
    if (!chat.archived && !byFolder) continue;
    if (
      query.archived_by_folder !== undefined &&
      query.archived_by_folder !== byFolder
    )
      continue;
    const members = chat.members.length === 0 ? [chat.botId] : chat.members;
    if (query.bot_id !== undefined && !members.includes(query.bot_id)) continue;
    if (query.folder_id !== undefined && query.folder_id !== chat.folderId)
      continue;
    if (
      query.kind !== undefined &&
      query.kind !== (chat.members.length === 0 ? "direct" : "group")
    )
      continue;
    const names = members.map((id) => ({ id, name: bots.get(id) ?? "" }));
    const log = events.get(chat.id) ?? [];
    const messages = log.filter(
      (event) => event.kind === "user" || event.kind === "assistant",
    );
    const first = messages.at(0);
    const last = messages.at(-1);
    const firstAt = first === undefined ? null : Number(first.createdAtMs);
    const lastAt = last === undefined ? null : Number(last.createdAtMs);
    // Creation and archive instants are made-up preview metadata, not tree fields.
    const created = firstAt ?? LOADED - (chat.id + 30) * DAY;
    const archived = Math.min(LOADED, (lastAt ?? created) + DAY);
    if (query.created_from_ms !== undefined && created < query.created_from_ms)
      continue;
    if (query.created_to_ms !== undefined && created > query.created_to_ms)
      continue;
    if (
      query.archived_from_ms !== undefined &&
      archived < query.archived_from_ms
    )
      continue;
    if (query.archived_to_ms !== undefined && archived > query.archived_to_ms)
      continue;
    const match =
      query.search_messages === true ? matchingMessage(messages, words) : null;
    const metadata = [
      chat.title,
      ...names.map(({ name }) => name),
      ...path.map(({ title }) => title),
    ]
      .join(" ")
      .toLowerCase();
    if (
      words.length !== 0 &&
      !words.every((word) => metadata.includes(word)) &&
      match === null
    )
      continue;
    found.push({
      id: chat.id,
      bot_id: chat.botId,
      members: chat.members,
      bots: names,
      title: chat.title,
      folder_id: chat.folderId,
      folder_path: path,
      archived: chat.archived,
      archived_by_folder: byFolder,
      archived_at_ms: archived,
      created_at_ms: created,
      activity: chat.activity,
      message_count: messages.length,
      first_message_at_ms: firstAt,
      last_message_at_ms: lastAt,
      last_activity_at_ms:
        log.at(-1) === undefined ? null : Number(log.at(-1)?.createdAtMs),
      message_match: match,
    });
  }
  return found;
}

function position(
  chat: ArchivedChat,
  sort: ArchiveSort,
): Pick<ArchiveCursor, "id" | "number" | "title" | "unknown"> {
  const number =
    sort === "activity_desc"
      ? chat.activity
      : sort === "created_desc" || sort === "created_asc"
        ? chat.created_at_ms
        : (chat.archived_at_ms ?? 0);
  return {
    id: chat.id,
    number,
    title: chat.title,
    unknown:
      (sort === "archived_asc" || sort === "archived_desc") &&
      chat.archived_at_ms === null,
  };
}

function compare(
  a: Pick<ArchiveCursor, "id" | "number" | "title" | "unknown">,
  b: Pick<ArchiveCursor, "id" | "number" | "title" | "unknown">,
  sort: ArchiveSort,
): number {
  if (sort === "title_asc")
    return a.title.localeCompare(b.title) || b.id - a.id;
  if (a.unknown !== b.unknown) return a.unknown ? 1 : -1;
  const difference =
    sort === "created_asc" || sort === "archived_asc"
      ? a.number - b.number
      : b.number - a.number;
  return difference || b.id - a.id;
}

/** Handles only the preview's POST /api/chat/archived route. */
export function archived(body: BodyInit | null | undefined): Response {
  if (source === null || START === "failed") {
    return Response.json({ error: "unavailable" }, { status: 503 });
  }
  if (typeof body !== "string")
    return Response.json({ error: "invalid" }, { status: 400 });
  let query: ArchiveQuery;
  try {
    const parsed: unknown = JSON.parse(body);
    if (
      parsed === null ||
      typeof parsed !== "object" ||
      Array.isArray(parsed)
    ) {
      return Response.json({ error: "invalid" }, { status: 400 });
    }
    query = parsed;
  } catch {
    return Response.json({ error: "invalid" }, { status: 400 });
  }
  const sort = query.sort ?? "activity_desc";
  const all = START === "empty" ? [] : entries(source, query);
  const through =
    query.after?.through ?? Math.max(0, ...all.map((chat) => chat.activity));
  const maxId =
    query.after?.max_id ??
    Math.max(1, ...source.tree().chats.map((chat) => chat.id));
  const remaining = all
    .filter(
      (chat) =>
        chat.id <= maxId &&
        (query.after === undefined ||
          compare(position(chat, sort), query.after, sort) > 0),
    )
    .sort((a, b) => compare(position(a, sort), position(b, sort), sort));
  const chats = remaining.slice(0, query.limit ?? 40);
  const last = chats.at(-1);
  const next: ArchiveCursor | null =
    last !== undefined && remaining.length > chats.length
      ? { ...position(last, sort), sort, through, max_id: maxId }
      : null;
  return Response.json({ chats, next });
}
