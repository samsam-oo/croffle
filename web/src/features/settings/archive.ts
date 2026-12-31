/** Archived private chats. Closed shared history stays in the people feature. */
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import {
  count,
  flag,
  id,
  invalid,
  list,
  record,
  request,
  text,
  type Body,
  type Json,
} from "../connection/http";

export type ArchiveSort =
  | "activity_desc"
  | "created_desc"
  | "created_asc"
  | "archived_desc"
  | "archived_asc"
  | "title_asc";

/** Keep this with its query and return it unchanged in the next request. */
export interface ArchiveCursor {
  readonly id: number;
  readonly number: number;
  readonly title: string;
  readonly sort: ArchiveSort;
  readonly through: number;
  readonly max_id: number;
  readonly unknown: boolean;
}

export interface ArchiveQuery {
  /** Two to 256 characters, at most eight words, without control characters. */
  readonly q?: string;
  /** Message contents are never searched without this explicit choice. */
  readonly search_messages?: boolean;
  readonly bot_id?: number;
  /** Omitted: any folder; null: root; number: the immediate folder only. */
  readonly folder_id?: number | null;
  readonly kind?: "direct" | "group";
  readonly created_from_ms?: number;
  readonly created_to_ms?: number;
  readonly archived_from_ms?: number;
  readonly archived_to_ms?: number;
  /** Whether any ancestor folder is archived, independently of the chat. */
  readonly archived_by_folder?: boolean;
  readonly sort?: ArchiveSort;
  readonly limit?: number;
  readonly after?: ArchiveCursor;
}

export interface ArchiveMessageMatch {
  readonly cursor: number;
  readonly bot_id: number;
  /** A `post` is in a chat with friends. */
  readonly role: "user" | "assistant" | "post";
  readonly created_at_ms: number;
  readonly snippet: string;
}

export interface ArchivedChat {
  readonly id: number;
  readonly bot_id: number;
  readonly members: readonly number[];
  readonly bots: readonly { readonly id: number; readonly name: string }[];
  readonly title: string;
  readonly folder_id: number | null;
  readonly folder_path: readonly {
    readonly id: number;
    readonly title: string;
    readonly archived: boolean;
  }[];
  readonly archived: boolean;
  readonly archived_by_folder: boolean;
  readonly archived_at_ms: number | null;
  readonly created_at_ms: number;
  readonly activity: number;
  readonly message_count: number;
  readonly first_message_at_ms: number | null;
  readonly last_message_at_ms: number | null;
  readonly last_activity_at_ms: number | null;
  /** Null unless the request explicitly searched message contents. */
  readonly message_match: ArchiveMessageMatch | null;
}

export interface ArchiveResult {
  readonly chats: readonly ArchivedChat[];
  readonly next: ArchiveCursor | null;
}

const SORTS: readonly ArchiveSort[] = [
  "activity_desc",
  "created_desc",
  "created_asc",
  "archived_desc",
  "archived_asc",
  "title_asc",
];
const KINDS: Readonly<Record<string, true>> = { direct: true, group: true };
const TIMES = [
  "created_from_ms",
  "created_to_ms",
  "archived_from_ms",
  "archived_to_ms",
] as const;
const MAX_TIME = 8_640_000_000_000_000;
const encoder = new TextEncoder();

function sort(value: Json | undefined): ArchiveSort {
  if (!SORTS.includes(value as ArchiveSort)) throw invalid();
  return value as ArchiveSort;
}

function time(value: Json | undefined): number {
  const parsed = count(value);
  if (parsed > MAX_TIME) throw invalid();
  return parsed;
}

const nullableTime = (value: Json | undefined) =>
  value === null ? null : time(value);

function cursor(value: Json): ArchiveCursor {
  const fields = record(value);
  return {
    id: id(fields["id"]),
    number: count(fields["number"]),
    title: text(fields["title"]),
    sort: sort(fields["sort"]),
    through: count(fields["through"]),
    max_id: id(fields["max_id"]),
    unknown: flag(fields["unknown"]),
  };
}

function match(value: Json): ArchiveMessageMatch {
  const fields = record(value);
  const role = fields["role"];
  if (role !== "user" && role !== "assistant" && role !== "post")
    throw invalid();
  return {
    cursor: id(fields["cursor"]),
    bot_id: count(fields["bot_id"]),
    role,
    created_at_ms: time(fields["created_at_ms"]),
    snippet: text(fields["snippet"]),
  };
}

function chat(value: Json, searchMessages: boolean): ArchivedChat {
  const fields = record(value);
  const archived = flag(fields["archived"]);
  const archivedByFolder = flag(fields["archived_by_folder"]);
  if (!archived && !archivedByFolder) throw invalid();
  // A chat with friends has no bot of its own.
  const bot = fields["bot_id"] ?? 0n;
  return {
    id: id(fields["id"]),
    bot_id: count(bot),
    members: list(fields["members"] ?? false, 64).map(id),
    bots: list(fields["bots"] ?? false, 64).map((value) => {
      const bot = record(value);
      return { id: id(bot["id"]), name: text(bot["name"]) };
    }),
    title: text(fields["title"]),
    folder_id: fields["folder_id"] === null ? null : id(fields["folder_id"]),
    folder_path: list(fields["folder_path"] ?? false, 8).map((value) => {
      const folder = record(value);
      return {
        id: id(folder["id"]),
        title: text(folder["title"]),
        archived: flag(folder["archived"]),
      };
    }),
    archived,
    archived_by_folder: archivedByFolder,
    archived_at_ms: nullableTime(fields["archived_at_ms"]),
    created_at_ms: time(fields["created_at_ms"]),
    activity: count(fields["activity"]),
    message_count: count(fields["message_count"]),
    first_message_at_ms: nullableTime(fields["first_message_at_ms"]),
    last_message_at_ms: nullableTime(fields["last_message_at_ms"]),
    last_activity_at_ms: nullableTime(fields["last_activity_at_ms"]),
    message_match:
      searchMessages && fields["message_match"] !== null
        ? match(fields["message_match"] ?? false)
        : null,
  };
}

function integer(value: number, min: number, max = Number.MAX_SAFE_INTEGER) {
  if (!Number.isSafeInteger(value) || value < min || value > max)
    throw invalid();
  return value;
}

function bodyOf(query: ArchiveQuery): Record<string, Body> {
  const body: Record<string, Body> = {};
  if (query.q !== undefined) {
    const q = query.q.trim();
    if (q.length > 512) throw invalid();
    const length = Array.from(q).length;
    if (
      length < 2 ||
      length > 256 ||
      q.split(/\s+/u).length > 8 ||
      /\p{Cc}/u.test(q)
    )
      throw invalid();
    body["q"] = q;
  }
  if (query.search_messages !== undefined) {
    if (typeof query.search_messages !== "boolean") throw invalid();
    body["search_messages"] = query.search_messages;
  }
  if (query.bot_id !== undefined) body["bot_id"] = integer(query.bot_id, 1);
  if (query.folder_id !== undefined) {
    body["folder_id"] =
      query.folder_id === null ? null : integer(query.folder_id, 1);
  }
  if (query.kind !== undefined) {
    if (KINDS[query.kind] !== true) throw invalid();
    body["kind"] = query.kind;
  }
  for (const field of TIMES) {
    const value = query[field];
    if (value !== undefined) body[field] = integer(value, 0, MAX_TIME);
  }
  for (const prefix of ["created", "archived"] as const) {
    const from = query[`${prefix}_from_ms`];
    const to = query[`${prefix}_to_ms`];
    if (from !== undefined && to !== undefined && from >= to) throw invalid();
  }
  if (query.archived_by_folder !== undefined) {
    if (typeof query.archived_by_folder !== "boolean") throw invalid();
    body["archived_by_folder"] = query.archived_by_folder;
  }
  if (query.sort !== undefined) body["sort"] = sort(query.sort);
  if (query.limit !== undefined) body["limit"] = integer(query.limit, 1, 100);
  if (query.after !== undefined) {
    const after = query.after;
    integer(after.id, 1);
    integer(after.number, 0);
    integer(after.through, 0);
    integer(after.max_id, 1);
    sort(after.sort);
    if (typeof after.title !== "string" || typeof after.unknown !== "boolean") {
      throw invalid();
    }
    if (after.sort !== (query.sort ?? "activity_desc")) throw invalid();
    body["after"] = { ...after };
  }
  if (encoder.encode(JSON.stringify(body)).length > 8192) throw invalid();
  return body;
}

/** No fallback: request or parsing errors are reported to the caller. */
export async function archivedChats(
  key: string,
  query: ArchiveQuery = {},
): Promise<ArchiveResult> {
  const body = bodyOf(query);
  const fields = record(
    await request(RpcMethod.CHAT_ARCHIVED, key, body, undefined, 15_000),
  );
  const chats = list(fields["chats"] ?? false, query.limit ?? 100).map(
    (value) =>
      chat(value, query.search_messages === true && body["q"] !== undefined),
  );
  if (new Set(chats.map(({ id }) => id)).size !== chats.length) throw invalid();
  const next = fields["next"] === null ? null : cursor(fields["next"] ?? false);
  if (
    next !== null &&
    (chats.length === 0 || next.sort !== (query.sort ?? "activity_desc"))
  ) {
    throw invalid();
  }
  return { chats, next };
}
