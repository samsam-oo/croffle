/**
 * Same-origin JSON API of the engine (ADR 0016 item 5, ADR 0017, ADR 0007).
 * Requests use path-only URLs; the device key travels only in the
 * `Authorization` header, never in a URL.
 */
import { create } from "@bufbuild/protobuf";

import type { BotImport } from "../bots/botImport";
import type {
  Bot,
  BotModel,
  BotReplyPage,
  BotWait,
  BotWaitPage,
  ChatEvent,
  ChatFile,
  ChatFolder,
  ChatFork,
  ChatHistory,
  ChatRoom,
  ChatRoot,
  ChatTree,
  Device,
  HistoryPage,
  JoinProfile,
  LastMessage,
  MessagePage,
  NodeInfo,
  Quote,
  ReadMark,
  Rewound,
  SentFile,
  TreeChange,
} from "./types";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { dataUrl } from "./dataUrl";
import {
  MAX_FILE_BYTES,
  MAX_FILE_NAME,
  MAX_IMAGES,
  MAX_QUOTES,
  MAX_TEXT_BYTES,
  MAX_TIME_MS,
  isFileCount,
  isImageCount,
  isKey,
  isReplyTo,
  isUploadId,
} from "./protocol";
import { isPlacement, validFolders } from "./tree";

/** Largest response body read. */
const MAX_BODY_BYTES = 1024 * 1024;
/** Limits on the serialized request, including JSON escapes and model choice. */
const MAX_BOT_IMPORT_BYTES = 1024 * 1024;
const MAX_BOT_ARCHIVE_BYTES = 32 * 1024 * 1024;
/** Leave time for the engine's two-minute upload and import deadline. */
const BOT_IMPORT_LIMIT_MS = 125_000;
const BOT_IMPORT_PATH = "/api/bots/import";
/** Don't leave a deletion confirmation locked on an unanswered request. */
const DELETE_BOT_LIMIT_MS = 15_000;
/**
 * Largest chat history reply: a full page whose texts are escaped at worst
 * (`\u0000` is 6 bytes per text byte) still fits.
 */
const MAX_HISTORY_BYTES = 4 * 1024 * 1024;
/** Most events in one chat history page; the engine sends at most this. */
const HISTORY_PAGE = 40;
/** Most messages in one page of a search; the engine sends at most this. */
const SEARCH_PAGE = 20;
/** Longest wait for a page of a search, which the engine ends much sooner. */
const SEARCH_LIMIT_MS = 15_000;
/** Longest start of a message in a quote, in characters. */
const MAX_QUOTE_CHARS = 300;
/** Longest wait for quotes, which show that they load meanwhile. */
const QUOTES_LIMIT_MS = 15_000;
/**
 * Longest wait for a fork or for messages taken back: a long chat is copied,
 * and a running reply has to stop first.
 */
const BRANCH_LIMIT_MS = 60_000;
/** Largest value of an engine id or cursor (int64). */
const MAX_INT64 = 2n ** 63n - 1n;
/** Engine error codes and event kinds. */
const CODE = /^[a-z][a-z0-9_]{0,63}$/;
/** Largest list accepted from the engine. */
const MAX_ITEMS = 10_000;
/** Every node scope bit known here: shell, files, screen, browser, MCP. */
const ALL_SCOPES = 31;
/**
 * Tells the engine which scope bits this app knows. Without it the engine
 * leaves MCP out of every node, for apps that refuse a bit they do not know.
 */
const SCOPES_HEADER = "X-Croffle-Scopes";
/** Longest canonical IP address text (IPv4-mapped IPv6). */
const MAX_IP_LENGTH = 45;
/** A canonical IPv4 address, or IPv6 text in hex digits and colons. */
const IP = /^(?:(?:\d{1,3}\.){3}\d{1,3}|[0-9a-f]*:[0-9a-f:.]*)$/;
/** Longest client description. */
const MAX_CLIENT_LENGTH = 64;
/** A client description: printable text without control characters. */
const CLIENT = /^[^\p{Cc}\p{Cf}\p{Zl}\p{Zp}]+$/u;
/**
 * Largest device or node list reply: a full list whose entries all carry the
 * longest ids, times, address, and a 64-character UTF-8 client or name with
 * the longest host name still fits.
 */
const MAX_DEVICES_BYTES = MAX_ITEMS * 1024;
/** Most bots a node may be limited to. */
export const MAX_NODE_BOTS = 128;
/** As above for the node list, whose entries also hold that many bot ids. */
const MAX_NODES_BYTES = MAX_ITEMS * 4096;
/**
 * Most folders in a chat tree. The engine creates at most 1024, but
 * migration 0032 split the shared group folders: each of up to 4096 group
 * chats may have gained a copy of its folder path, up to 8 deep.
 */
const MAX_TREE_FOLDERS = 1024 + 4096 * 8;
/** Up to 32 active friend chats and 32 open or active invitation rooms. */
const MAX_TREE_ROOMS = 64;
/**
 * Largest chat tree reply: the most folders and chats with longest IDs,
 * titles, member lists, and last messages, and the shared order still fit
 * (about 450 bytes per folder and 3 KiB per chat, of which there are at most
 * 4096).
 */
const MAX_TREE_BYTES = 32 * 1024 * 1024;
/**
 * Longest wait for `organize`: the engine gives up on it after 90 seconds,
 * its AI run included, and answers so itself.
 */
const ORGANIZE_LIMIT_MS = 95_000;
/**
 * Longest wait for a change that only places an item: later ones wait for
 * it, so one that gets no answer must end.
 */
const PLACEMENT_LIMIT_MS = 15_000;
/** Longest wait for a pairing, during which the app offers nothing else. */
const PAIR_LIMIT_MS = 30_000;
/** Creating a member provisions a new workspace database. */
const JOIN_LIMIT_MS = 125_000;
/** Longest wait for a read mark: later ones wait for it. */
const READ_LIMIT_MS = 15_000;
/** Longest wait for an image upload, which the engine ends after a minute. */
const UPLOAD_LIMIT_MS = 65_000;
/** Longest wait for a file upload, which it ends after three. */
const FILE_UPLOAD_LIMIT_MS = 185_000;
/** Longest wait for the list of a message's files. */
const FILE_LIST_LIMIT_MS = 15_000;
/** Most participants of a group chat. */
const MAX_MEMBERS = 64;
/** Most characters (code points) of a message's text in the chat tree. */
const LAST_MESSAGE_CHARS = 120;

const encoder = new TextEncoder();

/** A refused or failed request; `code` is the engine's error code. */
export class RequestError extends Error {
  readonly status: number;
  readonly code: string;
  /** What the engine's refusal says beside its code. */
  readonly details: Readonly<Record<string, Json>>;

  constructor(
    status: number,
    code: string,
    details: Readonly<Record<string, Json>> = {},
  ) {
    super(code);
    this.name = "RequestError";
    this.status = status;
    this.code = code;
    this.details = details;
  }
}

export interface Paired {
  id: number;
  key: string;
}

/** A parsed JSON reply; every number is an exact bigint. */
export type Json =
  bigint | string | boolean | null | Json[] | { [key: string]: Json };

/** A JSON request value; a bigint is written as a bare JSON number. */
export type Body =
  | bigint
  | number
  | string
  | boolean
  | null
  | readonly Body[]
  | { readonly [key: string]: Body };

/**
 * Parses JSON with every number as an exact bigint. Uses the number's
 * source text where the browser exposes it; otherwise refuses numbers that
 * a double cannot hold exactly.
 */
function parse(raw: string): Json {
  return JSON.parse(
    raw,
    (_key: string, value: unknown, context?: { source?: string }) => {
      if (typeof value !== "number") {
        return value;
      }
      const source = context?.source;
      if (source !== undefined) {
        if (!/^-?(?:0|[1-9]\d*)$/.test(source)) {
          throw new RequestError(0, "invalid");
        }
        return BigInt(source);
      }
      if (!Number.isSafeInteger(value)) {
        throw new RequestError(0, "invalid");
      }
      return BigInt(value);
    },
  ) as Json;
}

/**
 * Serializes a request body. Unlike `JSON.stringify`, bigints become exact
 * JSON numbers; non-finite numbers are refused.
 */
function serialize(value: Body): string {
  switch (typeof value) {
    case "bigint":
      return value.toString();
    case "number":
      if (!Number.isFinite(value)) {
        throw invalid();
      }
      return JSON.stringify(value);
    case "string":
    case "boolean":
      return JSON.stringify(value);
    default:
      if (value === null) {
        return "null";
      }
      if (Array.isArray(value)) {
        return `[${(value as readonly Body[]).map(serialize).join(",")}]`;
      }
      return `{${Object.entries(value)
        .map(([key, item]) => `${JSON.stringify(key)}:${serialize(item)}`)
        .join(",")}}`;
  }
}

export function invalid(): RequestError {
  return new RequestError(0, "invalid");
}

export function record(value: Json): Record<string, Json> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw invalid();
  }
  return value;
}

export function list(value: Json, max = MAX_ITEMS): Json[] {
  if (!Array.isArray(value) || value.length > max) {
    throw invalid();
  }
  return value;
}

export function id(value: Json | undefined): number {
  if (typeof value !== "bigint" || value <= 0n) {
    throw invalid();
  }
  const number = Number(value);
  if (!Number.isSafeInteger(number)) {
    throw invalid();
  }
  return number;
}

export function text(value: Json | undefined): string {
  if (typeof value !== "string") {
    throw invalid();
  }
  return value;
}

export function flag(value: Json | undefined): boolean {
  if (typeof value !== "boolean") {
    throw invalid();
  }
  return value;
}

function bot(value: Json): Bot {
  const fields = record(value);
  const sessionId = fields["session_id"];
  if (typeof sessionId !== "bigint" || sessionId <= 0n) {
    throw invalid();
  }
  return { id: id(fields["id"]), name: text(fields["name"]), sessionId };
}

/** A cursor or other int64 count a JavaScript number holds exactly. */
export function count(value: Json | undefined): number {
  if (typeof value !== "bigint" || value < 0n) {
    throw invalid();
  }
  const number = Number(value);
  if (!Number.isSafeInteger(number)) {
    throw invalid();
  }
  return number;
}

/**
 * The start of `text` as a chat's `LastMessage` holds it: a new string, so
 * that it does not keep the whole text in memory as a slice may.
 */
export function messageHead(text: string): string {
  // A character is at most two UTF-16 units.
  return Array.from(text.slice(0, 2 * LAST_MESSAGE_CHARS))
    .slice(0, LAST_MESSAGE_CHARS)
    .join("");
}

function lastMessage(value: Json): LastMessage {
  const fields = record(value);
  const kind = fields["kind"];
  const head = text(fields["text"]);
  // Absent without images or files.
  const imageCount = count(fields["image_count"] ?? 0n);
  const fileCount = count(fields["file_count"] ?? 0n);
  if (
    (kind !== "user" && kind !== "assistant") ||
    messageHead(head) !== head ||
    imageCount + fileCount > MAX_IMAGES
  ) {
    throw invalid();
  }
  return {
    cursor: int64(fields["cursor"], 1n),
    kind,
    botId: int64(fields["bot_id"], 0n),
    actorId: int64(fields["actor_id"], 0n),
    createdAtMs: unixMs(fields["created_at_ms"]),
    text: head,
    ...(imageCount === 0 ? {} : { imageCount }),
    ...(fileCount === 0 ? {} : { fileCount }),
  };
}

function room(value: Json): ChatRoom {
  const fields = record(value);
  const members = list(fields["members"] ?? null);
  // Null without a message, absent from older engines.
  const last = fields["last_message"] ?? null;
  // Absent without, as in older engines.
  const source = fields["fork"] ?? null;
  const connected = flag(fields["connected"] ?? false);
  if (members.length > MAX_MEMBERS) {
    throw invalid();
  }
  return {
    id: id(fields["id"]),
    botId: id(fields["bot_id"]),
    members: members.map((member) => id(member)),
    title: text(fields["title"]),
    folderId: optional(fields["folder_id"], id),
    pinned: flag(fields["pinned"]),
    archived: flag(fields["archived"]),
    ...(flag(fields["hidden"] ?? false) ? { hidden: true } : {}),
    activity: count(fields["activity"]),
    ...(last === null ? {} : { lastMessage: lastMessage(last) }),
    ...(source === null ? {} : { fork: fork(source) }),
    ...(connected ? { connected } : {}),
  };
}

function fork(value: Json): ChatFork {
  const fields = record(value);
  return {
    chatId: id(fields["chat_id"]),
    cursor: int64(fields["cursor"], 1n),
    end: int64(fields["end"], 1n),
  };
}

function folder(value: Json): ChatFolder {
  const fields = record(value);
  return {
    id: id(fields["id"]),
    ...(fields["parent_id"] === undefined
      ? {}
      : { parentId: id(fields["parent_id"]) }),
    title: text(fields["title"]),
    archived: flag(fields["archived"]),
  };
}

/** Each item at most once, with exactly one room ID per ordered room. */
function arrangement(
  tree: Record<string, Json>,
): Pick<ChatTree, "order" | "rooms"> {
  const value = tree["order"];
  const links = tree["rooms"];
  if (value === undefined || value === null) {
    if (links !== undefined) throw invalid();
    return {};
  }
  const seen = new Set<string>();
  let roomCount = 0;
  const limit = MAX_ITEMS + MAX_TREE_FOLDERS + MAX_TREE_ROOMS;
  const order = list(value, limit).map((item): ChatRoot => {
    const fields = record(item);
    const kind = fields["kind"];
    if (kind !== "chat" && kind !== "folder" && kind !== "room") {
      throw invalid();
    }
    const placed = { kind, id: id(fields["id"]) } as const;
    const key = `${kind}:${String(placed.id)}`;
    if (seen.has(key)) throw invalid();
    seen.add(key);
    if (kind === "room") roomCount++;
    return placed;
  });
  if (roomCount === 0 && links === undefined) return { order };

  const rows = list(links ?? null, MAX_TREE_ROOMS);
  if (rows.length !== roomCount) throw invalid();
  const roomIds = new Set<string>();
  const rooms = rows.map((row) => {
    const fields = record(row);
    const rosterId = id(fields["id"]);
    const roomId = text(fields["room_id"]);
    if (
      !seen.delete(`room:${String(rosterId)}`) ||
      !/^[a-f0-9]{32}$/.test(roomId) ||
      roomIds.has(roomId)
    ) {
      throw invalid();
    }
    roomIds.add(roomId);
    return {
      id: rosterId,
      roomId,
      ...(fields["folder_id"] === undefined
        ? {}
        : { folderId: id(fields["folder_id"]) }),
    };
  });
  return { order, rooms };
}

function scopeBits(value: Json | undefined): number {
  if (typeof value !== "bigint" || value < 0n || value > ALL_SCOPES) {
    throw invalid();
  }
  return Number(value);
}

/** The bits the engine can grant, without any that is not known here. */
function supportedBits(value: Json): number {
  if (typeof value !== "bigint" || value < 0n) {
    throw invalid();
  }
  return Number(value & BigInt(ALL_SCOPES));
}

function node(value: Json): NodeInfo {
  const fields = record(value);
  const effective = fields["effective"];
  const supported = fields["supported"];
  const botIds = fields["bot_ids"];
  return {
    id: id(fields["id"]),
    scopes: scopeBits(fields["scopes"]),
    ...(effective === undefined ? {} : { effective: scopeBits(effective) }),
    ...(supported === undefined ? {} : { supported: supportedBits(supported) }),
    ...(botIds === undefined
      ? {}
      : {
          bot_ids:
            botIds === null
              ? null
              : list(botIds, MAX_NODE_BOTS).map((entry) => id(entry)),
        }),
    online: flag(fields["online"]),
    ...nodeNames(fields),
  };
}

/** A node's names; null when unset, absent from older engines. */
function nodeNames(
  fields: Record<string, Json>,
): Pick<NodeInfo, "name" | "hostname"> {
  const name = optional(fields["name"] ?? null, text);
  const hostname = optional(fields["hostname"] ?? null, text);
  return {
    ...(name === null ? {} : { name }),
    ...(hostname === null ? {} : { hostname }),
  };
}

/** A Unix millisecond time a `Date` can hold. */
function time(value: Json | undefined): number {
  return Number(unixMs(value));
}

/** A Unix millisecond time a `Date` can hold, exact. */
function unixMs(value: Json | undefined): bigint {
  if (typeof value !== "bigint" || value < 0n || value > MAX_TIME_MS) {
    throw invalid();
  }
  return value;
}

/** `null`, or what `parse` makes of a present value. */
function optional<T>(
  value: Json | undefined,
  parse: (value: Json | undefined) => T,
): T | null {
  return value === null ? null : parse(value);
}

function ip(value: Json | undefined): string {
  const address = text(value);
  if (address.length > MAX_IP_LENGTH || !IP.test(address)) {
    throw invalid();
  }
  return address;
}

function clientName(value: Json | undefined): string {
  const name = text(value);
  if (name.length > MAX_CLIENT_LENGTH || !CLIENT.test(name)) {
    throw invalid();
  }
  return name;
}

function device(value: Json): Device {
  const fields = record(value);
  const linked = optional(fields["linked_device_id"] ?? null, id);
  return {
    id: id(fields["id"]),
    kind: text(fields["kind"]),
    paired_at: time(fields["paired_at"]),
    last_ip: optional(fields["last_ip"], ip),
    client: optional(fields["client"], clientName),
    last_connected_at: optional(fields["last_connected_at"], time),
    ...nodeNames(fields),
    ...(linked === null ? {} : { linked_device_id: linked }),
  };
}

function jsonPayload(
  path: string,
  body: Readonly<Record<string, Body>>,
): string {
  if (path !== BOT_IMPORT_PATH) return serialize(body);
  const archive = body["chats"] !== undefined || body["notes"] !== undefined;
  const limit = archive ? MAX_BOT_ARCHIVE_BYTES : MAX_BOT_IMPORT_BYTES;
  // Reviewed imports have no bigints. Avoid building and joining a second
  // copy of every message in a large archive.
  const payload = JSON.stringify(body);
  // Each UTF-16 unit takes at most three UTF-8 bytes.
  if (
    payload.length > limit ||
    (payload.length * 3 > limit && encoder.encode(payload).length > limit)
  ) {
    throw new RequestError(413, "payload_too_large");
  }
  return payload;
}

/** The text and headers of an accepted reply; otherwise as `request`. */
async function exchange(
  method: "GET" | "POST",
  path: string,
  key: string | null,
  body?: Readonly<Record<string, Body>> | Blob,
  maxBytes = MAX_BODY_BYTES,
  limitMs?: number,
  etag: string | null = null,
  signal: AbortSignal | null = null,
  keepalive = false,
): Promise<{
  readonly raw: string;
  readonly headers: Headers;
  readonly unchanged?: true;
}> {
  const headers = new Headers({
    Accept: "application/json",
    [SCOPES_HEADER]: String(ALL_SCOPES),
  });
  if (key !== null) {
    headers.set("Authorization", `Bearer ${key}`);
  }
  if (etag !== null) {
    headers.set("If-None-Match", etag);
  }
  const file = body instanceof Blob;
  if (body !== undefined) {
    headers.set("Content-Type", file ? body.type : "application/json");
  }
  const payload =
    body === undefined ? null : file ? body : jsonPayload(path, body);
  if (limitMs !== undefined) {
    const timeout = AbortSignal.timeout(limitMs);
    signal = signal === null ? timeout : AbortSignal.any([signal, timeout]);
  }
  const response = await fetch(path, {
    method,
    headers,
    body: payload,
    cache: "no-store",
    credentials: "same-origin",
    redirect: "error",
    referrerPolicy: "no-referrer",
    signal,
    ...(keepalive && { keepalive }),
  });
  if (etag !== null && response.status === 304) {
    return { raw: "", headers: response.headers, unchanged: true };
  }
  const length = Number(response.headers.get("Content-Length") ?? "0");
  if (length > maxBytes) {
    throw new RequestError(response.status, "invalid");
  }
  let raw: string;
  try {
    raw = await response.text();
  } catch (error) {
    // A truncated error body must not turn a definitive refusal (e.g. an
    // expired link) into a retryable network failure.
    if (response.ok) throw error;
    throw new RequestError(response.status, "unavailable");
  }
  if (raw.length > maxBytes) {
    throw new RequestError(response.status, "invalid");
  }
  if (!response.ok) {
    throw refusal(response.status, raw);
  }
  return { raw, headers: response.headers };
}

/**
 * One same-origin JSON request: the key, if any, only in the
 * `Authorization` header, no caching or redirects, a bounded reply parsed
 * with exact numbers. A refusal throws `RequestError` with the engine's code.
 * A `Blob` is sent as it is, under its own type.
 * With `limitMs`, a request without its whole reply by then fails.
 * With `keepalive`, a small one is still sent when the page goes.
 */
export async function request(
  method: "GET" | "POST",
  path: string,
  key: string | null,
  body?: Readonly<Record<string, Body>> | Blob,
  maxBytes?: number,
  limitMs?: number,
  signal?: AbortSignal,
  keepalive?: boolean,
): Promise<Json> {
  const { raw } = await exchange(
    method,
    path,
    key,
    body,
    maxBytes,
    limitMs,
    null,
    signal,
    keepalive,
  );
  return parse(raw);
}

/** A conditional GET. Keep `etag` only with the reply and pairing it came from. */
export async function requestIfChanged(
  path: string,
  key: string,
  etag: string | null,
  maxBytes: number,
  limitMs: number,
): Promise<{ value: Json; etag: string | null } | null> {
  const reply = await exchange(
    "GET",
    path,
    key,
    undefined,
    maxBytes,
    limitMs,
    etag,
  );
  return reply.unchanged
    ? null
    : {
        value: parse(reply.raw),
        etag: reply.headers.get("ETag"),
      };
}

/**
 * As `request`, for a reply whose numbers may be fractions and need not be
 * exact: they are plain JavaScript numbers.
 */
export async function requestPlain(
  method: "GET",
  path: string,
  key: string,
  maxBytes: number,
): Promise<unknown> {
  const { raw } = await exchange(method, path, key, undefined, maxBytes);
  return JSON.parse(raw);
}

/** As `requestIfChanged`, with plain numbers as `requestPlain` has them. */
export async function requestPlainIfChanged(
  path: string,
  key: string,
  etag: string | null,
  maxBytes: number,
  limitMs: number,
  signal: AbortSignal,
): Promise<{ value: unknown; etag: string | null } | null> {
  const reply = await exchange(
    "GET",
    path,
    key,
    undefined,
    maxBytes,
    limitMs,
    etag,
    signal,
  );
  return reply.unchanged
    ? null
    : { value: JSON.parse(reply.raw), etag: reply.headers.get("ETag") };
}

function refusal(status: number, raw: string): RequestError {
  try {
    const { error, ...details } = record(parse(raw));
    if (typeof error === "string" && CODE.test(error)) {
      return new RequestError(status, error, details);
    }
  } catch {
    // Not a refusal of the engine.
  }
  return new RequestError(status, "unavailable");
}

/**
 * `POST /api/pair`: redeems a device pairing token. The engine refuses a
 * token of another kind like an invalid one, without spending it; a reply
 * for any other kind breaks the contract and is refused.
 */
export async function redeem(
  token: string,
  profile?: JoinProfile,
): Promise<Paired> {
  const fields = record(
    await request(
      "POST",
      "/api/pair",
      null,
      profile === undefined
        ? { token, kind: "device" }
        : {
            token,
            kind: "device",
            username: profile.username,
            name: profile.name,
          },
      undefined,
      profile === undefined ? PAIR_LIMIT_MS : JOIN_LIMIT_MS,
    ),
  );
  const key = text(fields["key"]);
  if (!isKey(key) || text(fields["kind"]) !== "device") {
    throw invalid();
  }
  return { id: id(fields["id"]), key };
}

export async function listBots(key: string): Promise<Bot[]> {
  return list(await request("GET", "/api/bots", key)).map(bot);
}

/** Removes the bot and every private chat it belongs to. */
export async function deleteBot(key: string, botId: number): Promise<void> {
  if (!Number.isSafeInteger(botId) || botId <= 0) throw invalid();
  const fields = record(
    await request(
      "POST",
      "/api/bots/delete",
      key,
      { bot_id: botId },
      undefined,
      DELETE_BOT_LIMIT_MS,
    ),
  );
  if (fields["ok"] !== true) throw invalid();
}

/**
 * Adds a bot and resolves to its primary session's ID. Send only the
 * reviewed fields, never source paths, tool data or preview metadata.
 */
export async function createBot(
  key: string,
  name: string,
  ai?: BotModel,
  imported?: BotImport,
): Promise<bigint> {
  const path = imported === undefined ? "/api/bots" : BOT_IMPORT_PATH;
  const body: Record<string, Body> = { name };
  if (ai !== undefined) {
    body["ai"] = { account_id: ai.accountId, model: ai.model };
  }
  if (imported?.soul !== undefined) body["soul"] = imported.soul;
  if (imported?.memory !== undefined) body["memory"] = imported.memory;
  if (imported?.skills !== undefined) {
    body["skills"] = imported.skills.map(({ title, summary, content }) => ({
      title,
      summary,
      content,
    }));
  }
  if (imported?.notes !== undefined) {
    body["notes"] = imported.notes.map(({ title, content }) => ({
      title,
      content,
    }));
  }
  if (imported?.chats !== undefined) {
    body["chats"] = imported.chats.map(({ title, messages }) => ({
      title,
      messages: messages.map(({ role, text, created_at_ms, images }) => {
        const message: Record<string, Body> = { role, text, created_at_ms };
        if (images?.length) {
          message["images"] = images.map(({ mime, data }) => ({ mime, data }));
        } else if (text === "") {
          throw new RequestError(400, "invalid");
        }
        return message;
      }),
    }));
  }
  const limitMs = imported === undefined ? undefined : BOT_IMPORT_LIMIT_MS;
  const fields = record(
    await request("POST", path, key, body, undefined, limitMs),
  );
  return int64(fields["session_id"], 1n);
}

/**
 * `GET /api/chat/tree`: chats, folders and the account's arrangement,
 * including private order IDs for shared rooms.
 */
export async function loadTree(key: string): Promise<ChatTree> {
  const fields = record(
    await request("GET", "/api/chat/tree", key, undefined, MAX_TREE_BYTES),
  );
  const arranged = arrangement(fields);
  const folders = list(fields["folders"] ?? null, MAX_TREE_FOLDERS).map(folder);
  if (!validFolders(folders)) throw invalid();
  return {
    chats: list(fields["chats"] ?? null).map(room),
    folders,
    ...arranged,
  };
}

/**
 * `POST /api/chat/tree`: applies one checked change; resolves to the ID of
 * the item it created or changed, or to the undo ID of `organize`,
 * the one change that may answer 0: no filing or reordering needed.
 */
export async function changeTree(
  key: string,
  change: TreeChange,
): Promise<number> {
  const organize = change.op === "organize";
  const { id: changed } = record(
    await request(
      "POST",
      "/api/chat/tree",
      key,
      change,
      MAX_BODY_BYTES,
      organize
        ? ORGANIZE_LIMIT_MS
        : isPlacement(change)
          ? PLACEMENT_LIMIT_MS
          : undefined,
    ),
  );
  return organize ? count(changed) : id(changed);
}

/**
 * `GET /api/nodes`: the paired nodes, and whether the engine's own browser,
 * which is none of them, is available; the engine tells that in a header.
 */
export async function listNodes(
  key: string,
  signal?: AbortSignal,
): Promise<{ nodes: NodeInfo[]; defaultBrowser: boolean }> {
  const { raw, headers } = await exchange(
    "GET",
    "/api/nodes",
    key,
    undefined,
    MAX_NODES_BYTES,
    undefined,
    null,
    signal,
  );
  return {
    nodes: list(parse(raw)).map(node),
    defaultBrowser: headers.get("X-Croffle-Browser") === "1",
  };
}

/** `POST /api/nodes/{id}/name`: names the node; null clears its name. */
export async function renameNode(
  key: string,
  nodeId: number,
  name: string | null,
): Promise<NodeInfo> {
  const renamed = node(
    await request("POST", `/api/nodes/${String(nodeId)}/name`, key, { name }),
  );
  if (renamed.id !== nodeId) {
    throw invalid();
  }
  return renamed;
}

/**
 * `POST /api/nodes/{id}/scopes`: sets what the node allows and, with
 * `botIds`, which bots may use it; without it the engine keeps them.
 */
export async function grantNode(
  key: string,
  nodeId: number,
  scopes: number,
  botIds?: readonly number[] | null,
): Promise<NodeInfo> {
  return node(
    await request("POST", `/api/nodes/${String(nodeId)}/scopes`, key, {
      scopes,
      ...(botIds === undefined ? {} : { bot_ids: botIds }),
    }),
  );
}

export async function listDevices(key: string): Promise<Device[]> {
  return list(
    await request("GET", "/api/devices", key, undefined, MAX_DEVICES_BYTES),
  ).map(device);
}

/**
 * `POST /api/devices/{id}/revoke`: deletes the device; repeating it
 * succeeds the same way. A reply naming another device is refused.
 */
export async function revokeDevice(
  key: string,
  deviceId: number,
): Promise<void> {
  const fields = record(
    await request("POST", `/api/devices/${String(deviceId)}/revoke`, key, {}),
  );
  if (id(fields["id"]) !== deviceId) {
    throw invalid();
  }
}

/** An int64 engine value of at least `min`. */
function int64(value: Json | undefined, min: bigint): bigint {
  if (typeof value !== "bigint" || value < min || value > MAX_INT64) {
    throw invalid();
  }
  return value;
}

/**
 * One logged event of `sessionId`, held to the same rules as on `/ws`. An
 * absent `created_at_ms`, from an engine before event times, is unknown (0),
 * an absent `image_count` or `file_count`, from one before images or files,
 * is none, and an absent `call_id` or `reply_to`, from one that did not name
 * the call an outcome or the message another one answers, is 0.
 */
function chatEvent(value: Json, sessionId: bigint): ChatEvent {
  const fields = record(value);
  const kind = text(fields["kind"]);
  const body = text(fields["text"]);
  const createdAtMs = fields["created_at_ms"];
  const imageCount = count(fields["image_count"] ?? 0n);
  const fileCount = count(fields["file_count"] ?? 0n);
  const replyTo = int64(fields["reply_to"] ?? 0n, 0n);
  if (
    !CODE.test(kind) ||
    !isReplyTo(kind, replyTo) ||
    !isImageCount(kind, imageCount) ||
    !isFileCount(kind, imageCount, fileCount) ||
    int64(fields["session_id"], 1n) !== sessionId ||
    encoder.encode(body).length > MAX_TEXT_BYTES
  ) {
    throw invalid();
  }
  return create(EventSchema, {
    cursor: int64(fields["cursor"], 1n),
    kind,
    botId: int64(fields["bot_id"], 0n),
    sessionId,
    text: body,
    approvalId: int64(fields["approval_id"], 0n),
    callId: int64(fields["call_id"] ?? 0n, 0n),
    actorId: int64(fields["actor_id"], 1n),
    createdAtMs: createdAtMs === undefined ? 0n : unixMs(createdAtMs),
    imageCount,
    fileCount,
    replyTo,
  });
}

/**
 * `POST /api/chat/images`: uploads one JPEG or PNG for a message this device
 * sends next; resolves to its ID.
 */
export function uploadImage(key: string, image: Blob): Promise<string> {
  return upload("/api/chat/images", key, image, UPLOAD_LIMIT_MS);
}

/**
 * `POST /api/chat/files`: uploads one file for a message this device sends
 * next, with the text read from it unless it is text; resolves to its ID.
 */
export async function uploadFile(key: string, file: SentFile): Promise<string> {
  const { name, type, data, text: read, truncated } = file;
  const url = await dataUrl(data);
  return upload(
    "/api/chat/files",
    key,
    {
      name,
      type,
      data: url.slice(url.indexOf(",") + 1),
      ...(read === undefined ? {} : { text: read }),
      ...(truncated === undefined ? {} : { truncated }),
    },
    FILE_UPLOAD_LIMIT_MS,
  );
}

async function upload(
  path: string,
  key: string,
  body: Readonly<Record<string, Body>> | Blob,
  limitMs: number,
): Promise<string> {
  const uploaded = text(
    record(await request("POST", path, key, body, MAX_BODY_BYTES, limitMs))[
      "id"
    ],
  );
  if (!isUploadId(uploaded)) {
    throw invalid();
  }
  return uploaded;
}

/** `GET /api/chat/files/{cursor}`: the files of the message at `cursor`. */
export async function chatFiles(
  key: string,
  cursor: bigint,
): Promise<readonly ChatFile[]> {
  const fields = record(
    await request(
      "GET",
      `/api/chat/files/${String(cursor)}`,
      key,
      undefined,
      undefined,
      FILE_LIST_LIMIT_MS,
    ),
  );
  return list(fields["files"] ?? null, MAX_IMAGES).map((value) =>
    chatFileOf(record(value)),
  );
}

function chatFileOf(file: Record<string, Json>): ChatFile {
  const name = text(file["name"]);
  const type = file["type"];
  const length = Array.from(name).length;
  if (
    length === 0 ||
    length > MAX_FILE_NAME ||
    (type !== "text" && type !== "csv" && type !== "xlsx" && type !== "pdf")
  ) {
    throw invalid();
  }
  return {
    name,
    type,
    bytes: count(file["bytes"]),
    truncated: flag(file["truncated"]),
  };
}

/**
 * `GET /api/chat/files/{cursor}/{index}`: the original of a file, for the
 * user to save.
 */
export async function chatFile(
  key: string,
  cursor: bigint,
  index: number,
): Promise<Blob> {
  const response = await fetch(
    `/api/chat/files/${String(cursor)}/${String(index)}`,
    {
      method: "GET",
      headers: new Headers({
        Accept: "application/octet-stream",
        Authorization: `Bearer ${key}`,
      }),
      cache: "no-store",
      credentials: "same-origin",
      redirect: "error",
      referrerPolicy: "no-referrer",
    },
  );
  const length = Number(response.headers.get("Content-Length") ?? "0");
  if (!response.ok || length > MAX_FILE_BYTES) {
    await response.body?.cancel();
    throw new RequestError(response.status, "unavailable");
  }
  // Never a type of the engine's or the file's own that a browser would open.
  return new Blob([await response.arrayBuffer()], {
    type: "application/octet-stream",
  });
}

const BOT_WAITS_LIMIT_MS = 15_000;
const BOT_WAITS_PAGE = 100;
const BOT_WAIT_CURSOR = /^[1-9][0-9]*:[0-9]+$/;

function nullable<T>(
  value: Json | undefined,
  read: (value: Json | undefined) => T,
): T | null {
  return value === null ? null : read(value);
}

function botWait(value: Json): BotWait {
  const fields = record(value);
  const state = fields["state"];
  const phase = fields["phase"];
  const handoff = fields["handoff_state"];
  if (
    (state !== "waiting" &&
      state !== "done" &&
      state !== "failed" &&
      state !== "cancelled") ||
    (phase !== "pending" &&
      phase !== "running" &&
      phase !== "waiting" &&
      phase !== "done" &&
      phase !== "failed" &&
      phase !== "cancelled") ||
    (handoff !== "open" && handoff !== "done" && handoff !== "cancelled")
  ) {
    throw invalid();
  }
  return {
    handoff_id: id(fields["handoff_id"]),
    job_id: id(fields["job_id"]),
    source_bot_id: id(fields["source_bot_id"]),
    target_bot_id: id(fields["target_bot_id"]),
    target_session_id: id(fields["target_session_id"]),
    source_turn: id(fields["source_turn"]),
    created_at_ms: count(fields["created_at_ms"]),
    source_bot_name: nullable(fields["source_bot_name"], text),
    target_bot_name: nullable(fields["target_bot_name"], text),
    target_session_title: nullable(fields["target_session_title"], text),
    target_hidden: nullable(fields["target_hidden"], flag),
    source_rewound: flag(fields["source_rewound"]),
    report_turn: nullable(fields["report_turn"], id),
    ended_at_ms: nullable(fields["ended_at_ms"], count),
    state,
    phase,
    handoff_state: handoff,
    reply_truncated: flag(fields["reply_truncated"]),
  };
}

/** Paired, session-scoped delegation history, newest handoff first. */
export async function loadBotWaits(
  key: string,
  sessionId: bigint,
  before: string | null,
  signal: AbortSignal,
): Promise<BotWaitPage> {
  if (
    sessionId <= 0n ||
    sessionId > MAX_INT64 ||
    (before !== null && !BOT_WAIT_CURSOR.test(before))
  ) {
    throw invalid();
  }
  const query = new URLSearchParams({
    session_id: String(sessionId),
    limit: String(BOT_WAITS_PAGE),
  });
  if (before !== null) query.set("before", before);
  const fields = record(
    await request(
      "GET",
      `/api/bot-waits?${query.toString()}`,
      key,
      undefined,
      undefined,
      BOT_WAITS_LIMIT_MS,
      signal,
    ),
  );
  const session = id(fields["session_id"]);
  const next = nullable(fields["next_before"], text);
  const waits = list(fields["waits"] ?? null, BOT_WAITS_PAGE).map(botWait);
  if (
    BigInt(session) !== sessionId ||
    (next !== null &&
      (!BOT_WAIT_CURSOR.test(next) || next === before || waits.length === 0)) ||
    new Set(waits.map((wait) => wait.job_id)).size !== waits.length
  ) {
    throw invalid();
  }
  return {
    session_id: session,
    title: nullable(fields["title"], text),
    hidden: flag(fields["hidden"]),
    waits,
    next_before: next,
  };
}

/** One original reply slice. `offset` and `next` count UTF-8 bytes. */
export async function loadBotReply(
  key: string,
  sessionId: bigint,
  jobId: number,
  offset: number,
  signal: AbortSignal,
): Promise<BotReplyPage> {
  if (
    sessionId <= 0n ||
    sessionId > MAX_INT64 ||
    !Number.isSafeInteger(jobId) ||
    jobId <= 0 ||
    !Number.isSafeInteger(offset) ||
    offset < 0
  ) {
    throw invalid();
  }
  const query = new URLSearchParams({
    session_id: String(sessionId),
    offset: String(offset),
  });
  const fields = record(
    await request(
      "GET",
      `/api/bot-waits/${String(jobId)}/reply?${query.toString()}`,
      key,
      undefined,
      undefined,
      BOT_WAITS_LIMIT_MS,
      signal,
    ),
  );
  const reply = {
    job_id: id(fields["job_id"]),
    target_bot_id: id(fields["target_bot_id"]),
    target_bot_name: nullable(fields["target_bot_name"], text),
    text: text(fields["text"]),
    offset: count(fields["offset"]),
    next: nullable(fields["next"], count),
  };
  if (
    reply.job_id !== jobId ||
    reply.offset !== offset ||
    (reply.next !== null && reply.next <= offset)
  ) {
    throw invalid();
  }
  return reply;
}

/** `POST /api/chat/read`: tells how far a chat or shared room was read. */
export async function markRead(key: string, mark: ReadMark): Promise<void> {
  await request(
    "POST",
    "/api/chat/read",
    key,
    mark,
    undefined,
    READ_LIMIT_MS,
    undefined,
    true,
  );
}

/**
 * `POST /api/chat/history`: up to `HISTORY_PAGE` logged events of one
 * session, oldest first, the closest ones strictly before or after the
 * cursor of `page`; `more` tells whether further events lie that way. A
 * reply off the session, out of order, beyond the cursor, or claiming more
 * with an empty page is refused.
 */
export async function loadHistory(
  key: string,
  sessionId: bigint,
  page: HistoryPage,
): Promise<ChatHistory> {
  const before = "before" in page ? page.before : null;
  const after = "after" in page ? page.after : null;
  if (
    sessionId <= 0n ||
    sessionId > MAX_INT64 ||
    (before === null) === (after === null) ||
    (before !== null && (before <= 0n || before > MAX_INT64)) ||
    (after !== null && (after < 0n || after > MAX_INT64))
  ) {
    throw invalid();
  }
  const fields = record(
    await request(
      "POST",
      "/api/chat/history",
      key,
      before === null
        ? { session_id: sessionId, after }
        : { session_id: sessionId, before },
      MAX_HISTORY_BYTES,
    ),
  );
  const items = list(fields["events"] ?? null);
  const more = flag(fields["more"]);
  if (items.length > HISTORY_PAGE || (more && items.length === 0)) {
    throw invalid();
  }
  // Cursors must rise strictly and stay on the requested side.
  let last = after ?? 0n;
  const events = items.map((item) => {
    const event = chatEvent(item, sessionId);
    if (event.cursor <= last || (before !== null && event.cursor >= before)) {
      throw invalid();
    }
    last = event.cursor;
    return event;
  });
  return { events, more };
}

/**
 * `POST /api/chat/quotes`: the start of the messages of one session that
 * `cursors` name, without those that no longer show there. One not asked for,
 * or told twice, is refused.
 */
export async function loadQuotes(
  key: string,
  sessionId: bigint,
  cursors: readonly bigint[],
): Promise<readonly Quote[]> {
  const left = new Set(cursors);
  if (
    sessionId <= 0n ||
    sessionId > MAX_INT64 ||
    left.size !== cursors.length ||
    left.size === 0 ||
    left.size > MAX_QUOTES ||
    cursors.some((cursor) => cursor <= 0n || cursor > MAX_INT64)
  ) {
    throw invalid();
  }
  const fields = record(
    await request(
      "POST",
      "/api/chat/quotes",
      key,
      { session_id: sessionId, cursors },
      undefined,
      QUOTES_LIMIT_MS,
    ),
  );
  return list(fields["quotes"] ?? null, MAX_QUOTES).map((item) => {
    const quote = record(item);
    const cursor = int64(quote["cursor"], 1n);
    const role = quote["role"];
    const start = text(quote["text"]);
    if (
      !left.delete(cursor) ||
      (role !== "user" && role !== "assistant") ||
      Array.from(start).length > MAX_QUOTE_CHARS
    ) {
      throw invalid();
    }
    return {
      cursor,
      role,
      botId: int64(quote["bot_id"], 0n),
      text: start,
      imageCount: count(quote["image_count"]),
      fileCount: count(quote["file_count"]),
    };
  });
}

/**
 * `POST /api/chat/fork`: copies the chat up to the message at `cursor`, or
 * all of it for 0; resolves to the new chat's ID.
 */
export async function forkChat(
  key: string,
  sessionId: bigint,
  cursor: bigint,
): Promise<bigint> {
  checkCursors([sessionId, 1n], [cursor, 0n]);
  const fields = record(
    await request(
      "POST",
      "/api/chat/fork",
      key,
      { session_id: sessionId, cursor },
      undefined,
      BRANCH_LIMIT_MS,
    ),
  );
  const forked = int64(fields["id"], 1n);
  if (forked === sessionId) {
    throw invalid();
  }
  return forked;
}

/**
 * `POST /api/chat/rewind`: takes back the user message at `cursor` and all
 * after it. The engine refuses it when another device wrote in the chat after
 * `seen`, the newest event known here.
 */
export async function rewindChat(
  key: string,
  sessionId: bigint,
  cursor: bigint,
  seen: bigint,
): Promise<Rewound> {
  checkCursors([sessionId, 1n], [cursor, 1n], [seen, cursor]);
  const fields = record(
    await request(
      "POST",
      "/api/chat/rewind",
      key,
      { session_id: sessionId, cursor, seen },
      undefined,
      BRANCH_LIMIT_MS,
    ),
  );
  const staged = new Set<string>();
  const upload = (value: Json | undefined) => {
    const uploaded = text(value);
    if (!isUploadId(uploaded) || staged.has(uploaded)) {
      throw invalid();
    }
    staged.add(uploaded);
    return uploaded;
  };
  const images = list(fields["images"] ?? null, MAX_IMAGES).map((image) => ({
    id: upload(record(image)["id"]),
  }));
  const files = list(fields["files"] ?? null, MAX_IMAGES).map((value) => {
    const file = record(value);
    return { id: upload(file["id"]), ...chatFileOf(file) };
  });
  if (staged.size > MAX_IMAGES) {
    throw invalid();
  }
  // Its event comes after the message it takes back.
  return { id: int64(fields["id"], cursor + 1n), images, files };
}

/** `POST /api/chat/rewind/undo`: brings back what rewind `rewound` took. */
export async function restoreChat(
  key: string,
  sessionId: bigint,
  rewound: bigint,
): Promise<void> {
  checkCursors([sessionId, 1n], [rewound, 1n]);
  const fields = record(
    await request(
      "POST",
      "/api/chat/rewind/undo",
      key,
      { session_id: sessionId, id: rewound },
      undefined,
      BRANCH_LIMIT_MS,
    ),
  );
  if (fields["ok"] !== true) {
    throw invalid();
  }
}

/** Refuses to send a value the engine cannot hold or below its minimum. */
function checkCursors(
  ...values: readonly (readonly [value: bigint, min: bigint])[]
): void {
  if (values.some(([value, min]) => value < min || value > MAX_INT64)) {
    throw invalid();
  }
}

/**
 * `POST /api/chat/search`: up to `SEARCH_PAGE` messages with every word of
 * `query`, newest first, on from `before` if any. An imported message may
 * have a later cursor than the text that was found. A reply that would not
 * get further is refused.
 */
export async function searchMessages(
  key: string,
  query: string,
  before: bigint | null,
  signal: AbortSignal,
): Promise<MessagePage> {
  const fields = record(
    await request(
      "POST",
      "/api/chat/search",
      key,
      before === null ? { q: query } : { q: query, before },
      undefined,
      SEARCH_LIMIT_MS,
      signal,
    ),
  );
  const hits = list(fields["results"] ?? null, SEARCH_PAGE).map((item) => {
    const hit = record(item);
    const role = hit["role"];
    if (role !== "user" && role !== "assistant") {
      throw invalid();
    }
    return {
      cursor: int64(hit["cursor"], 1n),
      sessionId: id(hit["session_id"]),
      botId: count(hit["bot_id"]),
      role,
      createdAtMs: time(hit["created_at_ms"]),
      snippet: text(hit["snippet"]),
    } as const;
  });
  const next = optional(fields["next"], (value) => int64(value, 1n));
  if (next !== null && before !== null && next >= before) {
    throw invalid();
  }
  return { hits, next, partial: flag(fields["partial"]) };
}
