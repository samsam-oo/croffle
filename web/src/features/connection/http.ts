/** Typed paired-domain RPC adapters. Pairing alone remains HTTP bootstrap. */
import { create, type MessageInitShape } from "@bufbuild/protobuf";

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
  Rewound,
  TreeChange,
} from "./types";

import {
  EventSchema,
  type PostSchema,
} from "../../generated/croffle/v1/envelope_pb";
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { invoke } from "./domainRpc";
import { RpcError } from "./rpc";
import {
  MAX_FILE_NAME,
  MAX_IMAGES,
  MAX_QUOTES,
  MAX_TEXT_BYTES,
  MAX_TIME_MS,
  isFileCount,
  isImageCount,
  isKey,
  isPost,
  isReplyTo,
  isUploadId,
} from "./protocol";
import { isPlacement, validFolders } from "./tree";
import { validChatReactions } from "./chatReactions";

/** Largest response body read. */
const MAX_BODY_BYTES = 1024 * 1024;
/** Limits on the serialized request, including JSON escapes and model choice. */
const MAX_BOT_IMPORT_BYTES = 1024 * 1024;
const MAX_BOT_ARCHIVE_BYTES = 32 * 1024 * 1024;
/** Leave time for the engine's two-minute upload and import deadline. */
const BOT_IMPORT_LIMIT_MS = 125_000;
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
/** Longest wait for an image upload, which the engine ends after a minute. */
const UPLOAD_LIMIT_MS = 65_000;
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
  if (fields["author"] !== undefined) {
    const at = fields["at"] ?? null;
    return {
      cursor: int64(fields["cursor"], 1n),
      kind: "post",
      ...postAuthor(fields),
      botId: 0n,
      actorId: 0n,
      createdAtMs: at === null ? 0n : unixMs(at),
      text: messageHead(head),
      ...(imageCount === 0 ? {} : { imageCount }),
      ...(fileCount === 0 ? {} : { fileCount }),
    };
  }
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

/** Who wrote something in a friend or group chat. */
function postAuthor(fields: Record<string, Json>) {
  const author = text(fields["author"]);
  // -1 is an only bot whose number the engine never learned.
  const authorBot = int64(fields["author_bot"] ?? 0n, -1n);
  if (!isUploadId(author)) throw invalid();
  return { author, authorBot: Number(authorBot) };
}

function room(value: Json): ChatRoom {
  const fields = record(value);
  // Absent for a chat with bots.
  const shared = optional(fields["room"] ?? null, text);
  if (shared !== null && !isUploadId(shared)) throw invalid();
  const members = list(fields["members"] ?? null);
  // Null without a message, absent from older engines.
  const last = fields["last_message"] ?? null;
  // Absent without, as in older engines.
  const source = fields["fork"] ?? null;
  const before = fields["history"] ?? null;
  const connected = flag(fields["connected"] ?? false);
  if (members.length > MAX_MEMBERS) {
    throw invalid();
  }
  return {
    id: id(fields["id"]),
    ...(shared === null
      ? { botId: id(fields["bot_id"]) }
      : { botId: 0, room: shared }),
    members: members.map((member) => id(member)),
    title: text(fields["title"]),
    folderId: optional(fields["folder_id"], id),
    pinned: flag(fields["pinned"]),
    archived: flag(fields["archived"]),
    ...(flag(fields["hidden"] ?? false) ? { hidden: true } : {}),
    activity: count(fields["activity"]),
    ...(last === null ? {} : { lastMessage: lastMessage(last) }),
    ...(source === null ? {} : { fork: fork(source) }),
    ...(before === null ? {} : { history: int64(before, 1n) }),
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
    // Absent from older engines.
    ...(fields["closed"] === undefined
      ? {}
      : { closed: flag(fields["closed"]) }),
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
  method: RpcMethod,
  body: Readonly<Record<string, Body>>,
): string {
  if (method !== RpcMethod.BOT_IMPORT) return serialize(body);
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

/** Typed metadata, never headers or a path supplied by a paired caller. */
export interface RequestOptions {
  readonly target?: bigint;
  readonly index?: number;
  readonly scopes?: number;
  readonly mime?: string;
}

/** Preserve domain refusals and transport failures without replaying writes. */
async function exchange(
  method: RpcMethod,
  key: string,
  body?: Readonly<Record<string, Body>> | Blob,
  maxBytes = MAX_BODY_BYTES,
  limitMs?: number,
  etag: string | null = null,
  signal?: AbortSignal,
  options: RequestOptions = {},
) {
  try {
    const reply = await invoke(key, method, {
      ...options,
      scopes:
        options.scopes ??
        (method === RpcMethod.NODES_LIST ||
        method === RpcMethod.NODE_SET_SCOPES ||
        method === RpcMethod.NODE_SET_NAME
          ? ALL_SCOPES
          : 0),
      ...(body === undefined
        ? {}
        : {
            body: body instanceof Blob ? body : jsonPayload(method, body),
            ...(body instanceof Blob ? { mime: body.type } : {}),
          }),
      maxBytes,
      ...(limitMs === undefined ? {} : { timeoutMs: limitMs }),
      ...(signal === undefined ? {} : { signal }),
      ...(etag === null ? {} : { etag }),
    });
    if (etag !== null && reply.status === 304) {
      return { ...reply, unchanged: true as const };
    }
    if (reply.status < 200 || reply.status >= 300) {
      throw refusal(reply.status, reply.raw);
    }
    return { ...reply, unchanged: false as const };
  } catch (error) {
    if (error instanceof RpcError) {
      throw new RequestError(
        error.code === "unauthorized" ? 401 : 0,
        error.code,
      );
    }
    throw error;
  }
}

/** One bounded typed domain call; numbers are parsed as exact bigints. */
export async function request(
  method: RpcMethod,
  key: string,
  body?: Readonly<Record<string, Body>> | Blob,
  maxBytes?: number,
  limitMs?: number,
  signal?: AbortSignal,
  options?: RequestOptions,
): Promise<Json> {
  const { raw } = await exchange(
    method,
    key,
    body,
    maxBytes,
    limitMs,
    null,
    signal,
    options,
  );
  return parse(raw);
}

/** Keep an ETag only with the reply and pairing it came from. */
export async function requestIfChanged(
  method: RpcMethod,
  key: string,
  etag: string | null,
  maxBytes: number,
  limitMs: number,
  body?: Readonly<Record<string, Body>>,
): Promise<{ value: Json; etag: string | null } | null> {
  const reply = await exchange(method, key, body, maxBytes, limitMs, etag);
  return reply.unchanged
    ? null
    : { value: parse(reply.raw), etag: reply.etag || null };
}

/** For domain values that may be fractional, such as usage costs. */
export async function requestPlain(
  method: RpcMethod,
  key: string,
  maxBytes: number,
  body?: Readonly<Record<string, Body>>,
): Promise<unknown> {
  const { raw } = await exchange(method, key, body, maxBytes);
  return JSON.parse(raw);
}

export async function requestPlainIfChanged(
  method: RpcMethod,
  key: string,
  etag: string | null,
  maxBytes: number,
  limitMs: number,
  signal: AbortSignal,
  body?: Readonly<Record<string, Body>>,
): Promise<{ value: unknown; etag: string | null } | null> {
  const reply = await exchange(
    method,
    key,
    body,
    maxBytes,
    limitMs,
    etag,
    signal,
  );
  return reply.unchanged
    ? null
    : { value: JSON.parse(reply.raw), etag: reply.etag || null };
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
  claimId: string,
  profile?: JoinProfile,
): Promise<Paired> {
  const fields = record(
    await pair(
      profile === undefined
        ? { token, kind: "device", claim_id: claimId }
        : {
            token,
            kind: "device",
            claim_id: claimId,
            username: profile.username,
            name: profile.name,
          },
      profile === undefined ? PAIR_LIMIT_MS : JOIN_LIMIT_MS,
    ),
  );
  const key = text(fields["key"]);
  if (!isKey(key) || text(fields["kind"]) !== "device") {
    throw invalid();
  }
  return { id: id(fields["id"]), key };
}

/** The unauthenticated bootstrap protocol is intentionally not domain RPC. */
async function pair(
  body: Readonly<Record<string, Body>>,
  limitMs: number,
): Promise<Json> {
  const response = await fetch("/api/pair", {
    method: "POST",
    headers: { Accept: "application/json", "Content-Type": "application/json" },
    body: serialize(body),
    cache: "no-store",
    credentials: "same-origin",
    redirect: "error",
    referrerPolicy: "no-referrer",
    signal: AbortSignal.timeout(limitMs),
  });
  const length = Number(response.headers.get("Content-Length") ?? "0");
  if (length > MAX_BODY_BYTES)
    throw new RequestError(response.status, "invalid");
  let raw: string;
  try {
    raw = await response.text();
  } catch (error) {
    if (response.ok) throw error;
    throw new RequestError(response.status, "unavailable");
  }
  if (raw.length > MAX_BODY_BYTES)
    throw new RequestError(response.status, "invalid");
  if (!response.ok) throw refusal(response.status, raw);
  return parse(raw);
}

export async function listBots(key: string): Promise<Bot[]> {
  return list(await request(RpcMethod.BOTS_LIST, key)).map(bot);
}

/** Removes the bot and every private chat it belongs to. */
export async function deleteBot(key: string, botId: number): Promise<void> {
  if (!Number.isSafeInteger(botId) || botId <= 0) throw invalid();
  const fields = record(
    await request(
      RpcMethod.BOT_DELETE,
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
  const method =
    imported === undefined ? RpcMethod.BOT_CREATE : RpcMethod.BOT_IMPORT;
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
  const fields = record(await request(method, key, body, undefined, limitMs));
  return int64(fields["session_id"], 1n);
}

/**
 * `ChatTreeGet`: chats, folders and the account's arrangement,
 * including private order IDs for shared rooms.
 */
export async function loadTree(key: string): Promise<ChatTree> {
  const fields = record(
    await request(RpcMethod.CHAT_TREE_GET, key, undefined, MAX_TREE_BYTES),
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
 * `ChatTreeChange`: applies one checked change; resolves to the ID of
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
      RpcMethod.CHAT_TREE_CHANGE,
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
 * `NodesList`: the paired nodes, and typed metadata telling whether the
 * engine's own browser, which is none of them, is available.
 */
export async function listNodes(
  key: string,
  signal?: AbortSignal,
): Promise<{ nodes: NodeInfo[]; defaultBrowser: boolean }> {
  const { raw, browser } = await exchange(
    RpcMethod.NODES_LIST,
    key,
    undefined,
    MAX_NODES_BYTES,
    undefined,
    null,
    signal,
  );
  return {
    nodes: list(parse(raw)).map(node),
    defaultBrowser: browser,
  };
}

/** `NodeSetName`: names the target node; null clears its name. */
export async function renameNode(
  key: string,
  nodeId: number,
  name: string | null,
): Promise<NodeInfo> {
  if (!Number.isSafeInteger(nodeId) || nodeId <= 0) throw invalid();
  const renamed = node(
    await request(
      RpcMethod.NODE_SET_NAME,
      key,
      { name },
      undefined,
      undefined,
      undefined,
      { target: BigInt(nodeId) },
    ),
  );
  if (renamed.id !== nodeId) {
    throw invalid();
  }
  return renamed;
}

/**
 * `NodeSetScopes`: sets what the target node allows and, with
 * `botIds`, which bots may use it; without it the engine keeps them.
 */
export async function grantNode(
  key: string,
  nodeId: number,
  scopes: number,
  botIds?: readonly number[] | null,
): Promise<NodeInfo> {
  if (!Number.isSafeInteger(nodeId) || nodeId <= 0) throw invalid();
  return node(
    await request(
      RpcMethod.NODE_SET_SCOPES,
      key,
      {
        scopes,
        ...(botIds === undefined ? {} : { bot_ids: botIds }),
      },
      undefined,
      undefined,
      undefined,
      { target: BigInt(nodeId) },
    ),
  );
}

export async function listDevices(key: string): Promise<Device[]> {
  return list(
    await request(RpcMethod.DEVICES_LIST, key, undefined, MAX_DEVICES_BYTES),
  ).map(device);
}

/**
 * `DeviceRevoke`: deletes the target device; repeating it succeeds the same
 * way. Self-revocation acknowledges with an empty 200 before closing the
 * connection. A nonempty reply naming another device is refused.
 */
export async function revokeDevice(
  key: string,
  deviceId: number,
): Promise<void> {
  if (!Number.isSafeInteger(deviceId) || deviceId <= 0) throw invalid();
  const { raw, status, mime } = await exchange(
    RpcMethod.DEVICE_REVOKE,
    key,
    {},
    undefined,
    undefined,
    null,
    undefined,
    { target: BigInt(deviceId) },
  );
  if (mime !== "") throw invalid();
  if (status === 200 && raw === "") return;
  const fields = record(parse(raw));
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
 * One logged event of `sessionId`, held to the same rules as the RPC log. An
 * absent `created_at_ms`, from an engine before event times, is unknown (0),
 * an absent `image_count` or `file_count`, from one before images or files,
 * is none, and an absent `call_id` or `reply_to`, from one that did not name
 * the call an outcome or the message another one answers, is 0. An entry of a
 * friend or group chat has a `post`.
 */
function chatEvent(value: Json, sessionId: bigint): ChatEvent {
  const fields = record(value);
  const kind = text(fields["kind"]);
  const body = text(fields["text"]);
  const createdAtMs = fields["created_at_ms"];
  const imageCount = count(fields["image_count"] ?? 0n);
  const fileCount = count(fields["file_count"] ?? 0n);
  const replyTo = int64(fields["reply_to"] ?? 0n, 0n);
  const post = fields["post"];
  const chatReactions = fields["chat_reactions"];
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
  const event = create(EventSchema, {
    cursor: int64(fields["cursor"], 1n),
    kind,
    botId: int64(fields["bot_id"], 0n),
    sessionId,
    text: body,
    approvalId: int64(fields["approval_id"], 0n),
    callId: int64(fields["call_id"] ?? 0n, 0n),
    actorId: int64(fields["actor_id"], 0n),
    createdAtMs: createdAtMs === undefined ? 0n : unixMs(createdAtMs),
    imageCount,
    fileCount,
    replyTo,
    ...(post === undefined ? {} : { post: chatPost(post) }),
    ...(chatReactions === undefined
      ? {}
      : {
          chatReactions: {
            changed: int64(record(chatReactions)["changed"], 1n),
            reactions: chatReactionList(record(chatReactions)["reactions"]),
          },
        }),
  });
  if (!isPost(event) || !validChatReactions(event)) throw invalid();
  return event;
}

/** The `post` of an entry; a missing field is one it does not have. */
function chatPost(value: Json): MessageInitShape<typeof PostSchema> {
  const fields = record(value);
  return {
    roomSeq: int64(fields["room_seq"], 1n),
    author: text(fields["author"]),
    authorBot: int64(fields["author_bot"], -1n),
    id: text(fields["id"]),
    step: text(fields["step"]),
    to: text(fields["to"] ?? ""),
    toBot: int64(fields["to_bot"] ?? 0n, -1n),
    answers: text(fields["answers"] ?? ""),
    quote: text(fields["quote"] ?? ""),
    batch: text(fields["batch"] ?? ""),
    files: list(fields["files"] ?? []).map((entry) => {
      const file = record(entry);
      return {
        id: text(file["id"]),
        name: text(file["name"] ?? ""),
        type: text(file["type"]),
        size: count(file["size"]),
        image: file["image"] === true,
      };
    }),
    of: text(fields["of"] ?? ""),
    emoji: text(fields["emoji"] ?? ""),
    on: flag(fields["on"] ?? false),
    deleted: flag(fields["deleted"] ?? false),
    edited: flag(fields["edited"] ?? false),
    changed: int64(fields["changed"] ?? 0n, 0n),
    reactions: chatReactionList(fields["reactions"] ?? []),
  };
}

function chatReactionList(value: Json | undefined) {
  return list(value ?? null).map((entry) => {
    const reaction = record(entry);
    return {
      emoji: text(reaction["emoji"]),
      by: list(reaction["by"] ?? null).map(text),
    };
  });
}

/**
 * `ImageUpload`: uploads one JPEG or PNG for a message this device
 * sends next; resolves to its ID.
 */
export function uploadImage(key: string, image: Blob): Promise<string> {
  return upload(RpcMethod.IMAGE_UPLOAD, key, image, UPLOAD_LIMIT_MS);
}

async function upload(
  method: RpcMethod,
  key: string,
  body: Readonly<Record<string, Body>> | Blob,
  limitMs: number,
): Promise<string> {
  const uploaded = text(
    record(await request(method, key, body, MAX_BODY_BYTES, limitMs))["id"],
  );
  if (!isUploadId(uploaded)) {
    throw invalid();
  }
  return uploaded;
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

const BOT_WAITS_LIMIT_MS = 15_000;
const BOT_WAITS_PAGE = 100;
const BOT_WAIT_CURSOR = /^[1-9][0-9]*:[0-9]+$/;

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
    source_bot_name: optional(fields["source_bot_name"], text),
    target_bot_name: optional(fields["target_bot_name"], text),
    target_session_title: optional(fields["target_session_title"], text),
    target_hidden: optional(fields["target_hidden"], flag),
    source_rewound: flag(fields["source_rewound"]),
    report_turn: optional(fields["report_turn"], id),
    ended_at_ms: optional(fields["ended_at_ms"], count),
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
  const query: Record<string, string> = {
    session_id: String(sessionId),
    limit: String(BOT_WAITS_PAGE),
  };
  if (before !== null) query["before"] = before;
  const fields = record(
    await request(
      RpcMethod.BOT_WAITS_LIST,
      key,
      query,
      undefined,
      BOT_WAITS_LIMIT_MS,
      signal,
    ),
  );
  const session = id(fields["session_id"]);
  const next = optional(fields["next_before"], text);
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
    title: optional(fields["title"], text),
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
  const query = {
    session_id: String(sessionId),
    offset: String(offset),
  };
  const fields = record(
    await request(
      RpcMethod.BOT_WAIT_REPLY,
      key,
      query,
      undefined,
      BOT_WAITS_LIMIT_MS,
      signal,
      { target: BigInt(jobId) },
    ),
  );
  const reply = {
    job_id: id(fields["job_id"]),
    target_bot_id: id(fields["target_bot_id"]),
    target_bot_name: optional(fields["target_bot_name"], text),
    text: text(fields["text"]),
    offset: count(fields["offset"]),
    next: optional(fields["next"], count),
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

/**
 * `ChatHistory`: up to `HISTORY_PAGE` logged events of one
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
      RpcMethod.CHAT_HISTORY,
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
 * `ChatQuotes`: the start of the messages of one session that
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
      RpcMethod.CHAT_QUOTES,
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
 * `ChatQuotes` for a friend or group chat: its posts with those `ids`, each
 * with the start of its text, without those it does not have. One not asked
 * for, or told twice, is refused.
 */
export async function loadPosts(
  key: string,
  sessionId: bigint,
  ids: readonly string[],
): Promise<readonly ChatEvent[]> {
  const left = new Set(ids);
  if (
    sessionId <= 0n ||
    sessionId > MAX_INT64 ||
    left.size !== ids.length ||
    left.size === 0 ||
    left.size > MAX_QUOTES ||
    !ids.every(isUploadId)
  ) {
    throw invalid();
  }
  const fields = record(
    await request(
      RpcMethod.CHAT_QUOTES,
      key,
      { session_id: sessionId, posts: ids },
      undefined,
      QUOTES_LIMIT_MS,
    ),
  );
  return list(fields["posts"] ?? null, MAX_QUOTES).map((item) => {
    const event = chatEvent(
      {
        ...record(item),
        kind: "post",
        bot_id: 0n,
        approval_id: 0n,
        actor_id: 0n,
      },
      sessionId,
    );
    if (
      !left.delete(event.post?.id ?? "") ||
      Array.from(event.text).length > MAX_QUOTE_CHARS
    ) {
      throw invalid();
    }
    return event;
  });
}

/**
 * `ChatQuotes` for the answers of bots in a friend or group chat: those of
 * `ids` right below the question they answer, which needs no quoting there.
 * One not asked for, or told twice, is refused.
 */
export async function loadAdjacent(
  key: string,
  sessionId: bigint,
  ids: readonly string[],
): Promise<ReadonlySet<string>> {
  const left = new Set(ids);
  if (
    sessionId <= 0n ||
    sessionId > MAX_INT64 ||
    left.size !== ids.length ||
    left.size === 0 ||
    left.size > MAX_QUOTES ||
    !ids.every(isUploadId)
  ) {
    throw invalid();
  }
  const fields = record(
    await request(
      RpcMethod.CHAT_QUOTES,
      key,
      { session_id: sessionId, replies: ids },
      undefined,
      QUOTES_LIMIT_MS,
    ),
  );
  const adjacent = new Set<string>();
  for (const item of list(fields["replies"] ?? null, MAX_QUOTES)) {
    const reply = record(item);
    const id = text(reply["id"]);
    const below = reply["adjacent"];
    if (!left.delete(id) || typeof below !== "boolean") throw invalid();
    if (below) adjacent.add(id);
  }
  return adjacent;
}

/**
 * `ChatFork`: copies the chat up to the message at `cursor`, or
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
      RpcMethod.CHAT_FORK,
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
 * `ChatReact`: the user's reaction to the message at `cursor`, given or taken
 * back. The log tells of it, unless it was so already.
 */
export async function reactChat(
  key: string,
  sessionId: bigint,
  cursor: bigint,
  emoji: string,
  on: boolean,
): Promise<void> {
  checkCursors([sessionId, 1n], [cursor, 1n]);
  record(
    await request(RpcMethod.CHAT_REACT, key, {
      session_id: sessionId,
      cursor,
      emoji,
      on,
    }),
  );
}

/**
 * `ChatRewind`: takes back the user message at `cursor` and all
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
      RpcMethod.CHAT_REWIND,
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

/** `ChatRewindUndo`: brings back what rewind `rewound` took. */
export async function restoreChat(
  key: string,
  sessionId: bigint,
  rewound: bigint,
): Promise<void> {
  checkCursors([sessionId, 1n], [rewound, 1n]);
  const fields = record(
    await request(
      RpcMethod.CHAT_REWIND_UNDO,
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
 * `ChatSearch`: up to `SEARCH_PAGE` messages with every word of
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
      RpcMethod.CHAT_SEARCH,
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
    const found = {
      cursor: int64(hit["cursor"], 1n),
      sessionId: id(hit["session_id"]),
      createdAtMs: time(hit["created_at_ms"]),
      snippet: text(hit["snippet"]),
    };
    if (hit["author"] !== undefined) {
      return { ...found, botId: 0, role: "post", ...postAuthor(hit) } as const;
    }
    if (role !== "user" && role !== "assistant") {
      throw invalid();
    }
    return { ...found, botId: count(hit["bot_id"]), role } as const;
  });
  const next = optional(fields["next"], (value) => int64(value, 1n));
  if (next !== null && before !== null && next >= before) {
    throw invalid();
  }
  return { hits, next, partial: flag(fields["partial"]) };
}
