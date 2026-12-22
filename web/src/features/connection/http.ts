/**
 * Same-origin JSON API of the engine (ADR 0016 item 5, ADR 0017, ADR 0007).
 * Requests use path-only URLs; the device key travels only in the
 * `Authorization` header, never in a URL.
 */
import { create } from "@bufbuild/protobuf";

import type {
  Bot,
  ChatEvent,
  ChatFolder,
  ChatHistory,
  ChatRoom,
  ChatRoot,
  ChatTree,
  Device,
  HistoryPage,
  NodeInfo,
  TreeChange,
} from "./types";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { MAX_TEXT_BYTES, MAX_TIME_MS, isKey } from "./protocol";

/** Largest response body read. */
const MAX_BODY_BYTES = 1024 * 1024;
/**
 * Largest chat history reply: a full page whose texts are escaped at worst
 * (`\u0000` is 6 bytes per text byte) still fits.
 */
const MAX_HISTORY_BYTES = 4 * 1024 * 1024;
/** Most events in one chat history page; the engine sends at most this. */
const HISTORY_PAGE = 40;
/** Largest value of an engine id or cursor (int64). */
const MAX_INT64 = 2n ** 63n - 1n;
/** Engine error codes and event kinds. */
const CODE = /^[a-z][a-z0-9_]{0,63}$/;
/** Largest list accepted from the engine. */
const MAX_ITEMS = 10_000;
/** Highest node scope bit set: shell, files, screen, browser. */
const ALL_SCOPES = 15;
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
/**
 * Most folders in a chat tree. The engine creates at most 1024, but
 * migration 0032 split the shared group folders: each of up to 4096 group
 * chats may have gained a copy of its folder path, up to 8 deep.
 */
const MAX_TREE_FOLDERS = 1024 + 4096 * 8;
/**
 * Largest chat tree reply: the most folders and chats with longest IDs,
 * titles, and member lists, and the shared order still fit (about 450
 * bytes per folder and 2 KiB per chat).
 */
const MAX_TREE_BYTES = 32 * 1024 * 1024;
/**
 * Longest wait for `organize`: the engine gives up on it after 90 seconds,
 * its AI run included, and answers so itself.
 */
const ORGANIZE_LIMIT_MS = 95_000;
/** Most participants of a group chat. */
const MAX_MEMBERS = 64;

const encoder = new TextEncoder();

/** A refused or failed request; `code` is the engine's error code. */
export class RequestError extends Error {
  readonly status: number;
  readonly code: string;

  constructor(status: number, code: string) {
    super(code);
    this.name = "RequestError";
    this.status = status;
    this.code = code;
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
function count(value: Json | undefined): number {
  if (typeof value !== "bigint" || value < 0n) {
    throw invalid();
  }
  const number = Number(value);
  if (!Number.isSafeInteger(number)) {
    throw invalid();
  }
  return number;
}

function room(value: Json): ChatRoom {
  const fields = record(value);
  const members = list(fields["members"] ?? null);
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
    activity: count(fields["activity"]),
  };
}

function folder(value: Json): ChatFolder {
  const fields = record(value);
  return {
    id: id(fields["id"]),
    title: text(fields["title"]),
    archived: flag(fields["archived"]),
  };
}

/** The arranged items, each at most once; null when none were arranged. */
function order(value: Json | undefined): ChatRoot[] | null {
  if (value === undefined || value === null) {
    return null;
  }
  const seen = new Set<string>();
  return list(value, MAX_ITEMS + MAX_TREE_FOLDERS).map((item) => {
    const fields = record(item);
    const kind = fields["kind"];
    if (kind !== "chat" && kind !== "folder") {
      throw invalid();
    }
    const placed = { kind, id: id(fields["id"]) } as const;
    const key = `${kind}:${String(placed.id)}`;
    if (seen.has(key)) {
      throw invalid();
    }
    seen.add(key);
    return placed;
  });
}

function scopeBits(value: Json | undefined): number {
  if (typeof value !== "bigint" || value < 0n || value > ALL_SCOPES) {
    throw invalid();
  }
  return Number(value);
}

function node(value: Json): NodeInfo {
  const fields = record(value);
  const effective = fields["effective"];
  return {
    id: id(fields["id"]),
    scopes: scopeBits(fields["scopes"]),
    ...(effective === undefined ? {} : { effective: scopeBits(effective) }),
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
  return {
    id: id(fields["id"]),
    kind: text(fields["kind"]),
    paired_at: time(fields["paired_at"]),
    last_ip: optional(fields["last_ip"], ip),
    client: optional(fields["client"], clientName),
    last_connected_at: optional(fields["last_connected_at"], time),
    ...nodeNames(fields),
  };
}

/**
 * One same-origin JSON request: the key, if any, only in the
 * `Authorization` header, no caching or redirects, a bounded reply parsed
 * with exact numbers. A refusal throws `RequestError` with the engine's code.
 * With `limitMs`, a request without its whole reply by then fails.
 */
export async function request(
  method: "GET" | "POST",
  path: string,
  key: string | null,
  body?: Readonly<Record<string, Body>>,
  maxBytes = MAX_BODY_BYTES,
  limitMs?: number,
): Promise<Json> {
  const headers = new Headers({ Accept: "application/json" });
  if (key !== null) {
    headers.set("Authorization", `Bearer ${key}`);
  }
  if (body !== undefined) {
    headers.set("Content-Type", "application/json");
  }
  const response = await fetch(path, {
    method,
    headers,
    body: body === undefined ? null : serialize(body),
    cache: "no-store",
    credentials: "same-origin",
    redirect: "error",
    referrerPolicy: "no-referrer",
    signal: limitMs === undefined ? null : AbortSignal.timeout(limitMs),
  });
  const length = Number(response.headers.get("Content-Length") ?? "0");
  if (length > maxBytes) {
    throw new RequestError(response.status, "invalid");
  }
  const raw = await response.text();
  if (raw.length > maxBytes) {
    throw new RequestError(response.status, "invalid");
  }
  if (!response.ok) {
    throw new RequestError(response.status, errorCode(raw));
  }
  return parse(raw);
}

function errorCode(raw: string): string {
  try {
    const code = record(parse(raw))["error"];
    return typeof code === "string" && CODE.test(code) ? code : "unavailable";
  } catch {
    return "unavailable";
  }
}

/**
 * `POST /api/pair`: redeems a device pairing token. The engine refuses a
 * token of another kind like an invalid one, without spending it; a reply
 * for any other kind breaks the contract and is refused.
 */
export async function redeem(token: string): Promise<Paired> {
  const fields = record(
    await request("POST", "/api/pair", null, { token, kind: "device" }),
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

/** `POST /api/bots`: adds a bot; resolves to its primary session's ID. */
export async function createBot(key: string, name: string): Promise<bigint> {
  const fields = record(await request("POST", "/api/bots", key, { name }));
  return int64(fields["session_id"], 1n);
}

/**
 * `GET /api/chat/tree`: every chat and folder, in the engine's order, and
 * the order they are arranged in.
 */
export async function loadTree(key: string): Promise<ChatTree> {
  const fields = record(
    await request("GET", "/api/chat/tree", key, undefined, MAX_TREE_BYTES),
  );
  const arranged = order(fields["order"]);
  return {
    chats: list(fields["chats"] ?? null).map(room),
    folders: list(fields["folders"] ?? null, MAX_TREE_FOLDERS).map(folder),
    ...(arranged === null ? {} : { order: arranged }),
  };
}

/**
 * `POST /api/chat/tree`: applies one checked change; resolves to the ID of
 * the chat or folder it created or changed, or to the undo ID of `organize`,
 * the one change that may answer 0: no related chats to file.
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
      organize ? ORGANIZE_LIMIT_MS : undefined,
    ),
  );
  return organize ? count(changed) : id(changed);
}

export async function listNodes(key: string): Promise<NodeInfo[]> {
  return list(
    await request("GET", "/api/nodes", key, undefined, MAX_DEVICES_BYTES),
  ).map(node);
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

export async function grantNode(
  key: string,
  nodeId: number,
  scopes: number,
): Promise<NodeInfo> {
  return node(
    await request("POST", `/api/nodes/${String(nodeId)}/scopes`, key, {
      scopes,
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
 * absent `created_at_ms`, from an engine before event times, is unknown (0).
 */
function chatEvent(value: Json, sessionId: bigint): ChatEvent {
  const fields = record(value);
  const kind = text(fields["kind"]);
  const body = text(fields["text"]);
  const createdAtMs = fields["created_at_ms"];
  if (
    !CODE.test(kind) ||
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
    actorId: int64(fields["actor_id"], 1n),
    createdAtMs: createdAtMs === undefined ? 0n : unixMs(createdAtMs),
  });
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
