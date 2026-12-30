import {
  flag,
  id,
  invalid,
  record,
  request,
  requestIfChanged,
  text,
  type Json,
} from "../connection/http";
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { MAX_TIME_MS } from "../connection/protocol";

const LIMIT_MS = 15_000;
// Pending work does not age out. Bound the wire size, not the number of rows.
const MAX_BYTES = 32 * 1024 * 1024;
const ID = /^[a-z0-9:_-]{1,128}$/;
const ACCOUNT = /^[a-f0-9]{32}$/;
export const READ_BATCH = 100;

/** Who an item is from, by the engine's word. */
export interface Sender {
  readonly kind: "bot" | "person";
  /**
   * The user's own bot, or a person's account. Null for other people's bots
   * and where the engine keeps the account to itself.
   */
  readonly id: string | null;
  readonly name: string;
}

export interface Item {
  readonly id: string;
  readonly kind:
    | "reply"
    | "scheduled"
    | "mention"
    | "question"
    | "approval"
    | "failure"
    | "vault"
    | "friend"
    | "request"
    | "offer";
  readonly title: string;
  readonly body: string;
  readonly at: number;
  readonly count: number;
  readonly read: boolean;
  readonly pending: boolean;
  readonly session: string | null;
  readonly cursor: string | null;
  readonly room: string | null;
  readonly target: string | null;
  /** Null for the vault, a hidden channel chat, and from older engines. */
  readonly sender: Sender | null;
  /** The title of the chat or room alone; `title` holds both. */
  readonly chat: string | null;
  /** How many of `count` are unread: 0 exactly when `read`. */
  readonly unread: number;
  /**
   * All that a pending approval would run, as its card in the chat shows it.
   * Null where the engine won't say it here: only the chat may decide then.
   */
  readonly action: string | null;
}

function kind(value: Json | undefined): Item["kind"] {
  switch (value) {
    case "reply":
    case "scheduled":
    case "mention":
    case "question":
    case "approval":
    case "failure":
    case "vault":
    case "friend":
    case "request":
    case "offer":
      return value;
    default:
      throw invalid();
  }
}

function decimal(value: Json | undefined): string | null {
  if (value === null) return null;
  const number = text(value);
  if (!/^[1-9]\d{0,18}$/.test(number) || BigInt(number) > 2n ** 63n - 1n)
    throw invalid();
  return number;
}

function sender(value: Json, own: boolean): Sender | null {
  if (value === null) return null;
  const fields = record(value);
  const type = fields["kind"];
  const name = text(fields["name"]);
  // The IDs of bots and people are different namespaces.
  if (type === "bot") {
    const bot = decimal(fields["id"]);
    if (!own && bot !== null) throw invalid();
    return { kind: type, id: bot, name };
  }
  if (type !== "person" || own) throw invalid();
  const person = fields["id"] === null ? null : text(fields["id"]);
  if (person !== null && !ACCOUNT.test(person)) throw invalid();
  return { kind: type, id: person, name };
}

function unreadOf(value: Json | undefined, count: number, read: boolean) {
  if (value === undefined) return read ? 0 : 1;
  if (
    typeof value !== "bigint" ||
    value < 0n ||
    value > BigInt(count) ||
    (value === 0n) !== read
  )
    throw invalid();
  return Number(value);
}

function item(value: Json): Item {
  const fields = record(value);
  const key = text(fields["id"]);
  const type = kind(fields["kind"]);
  const at = fields["at"];
  const session =
    (type === "approval" || type === "question") && fields["session"] === "0"
      ? "0"
      : decimal(fields["session"]);
  const cursor = decimal(fields["cursor"]);
  const room = fields["room"] === null ? null : text(fields["room"]);
  const target = fields["target"] === null ? null : text(fields["target"]);
  if (
    !ID.test(key) ||
    typeof at !== "bigint" ||
    at < 0n ||
    at > MAX_TIME_MS ||
    (cursor !== null && session === null) ||
    (target !== null && !ID.test(target))
  )
    throw invalid();
  // Vault activity opens a fixed Settings section, never a supplied target.
  // Never interpret an ID from one of the other namespaces in another.
  if (type === "vault") {
    if (
      !/^vault:[1-9]\d{0,18}$/.test(key) ||
      session !== null ||
      room !== null ||
      target !== null ||
      fields["pending"] !== false
    )
      throw invalid();
  } else if (type === "friend") {
    if (session !== null || room !== null || target === null) throw invalid();
  } else if (room !== null) {
    if (
      session !== null ||
      !/^[a-f0-9]{32}$/.test(room) ||
      target === null ||
      (type !== "reply" &&
        type !== "mention" &&
        type !== "request" &&
        type !== "offer")
    )
      throw invalid();
  } else if (
    session === null ||
    type === "mention" ||
    type === "request" ||
    type === "offer"
  )
    throw invalid();
  const count = id(fields["count"]);
  const read = flag(fields["read"]);
  const pending = flag(fields["pending"]);
  // The next four are absent from older engines, whose rows go by `title`.
  const from = sender(fields["sender"] ?? null, session !== null);
  const chat = fields["chat"] ?? null;
  const action = fields["action"] ?? null;
  if (
    ((type === "vault" || session === "0") &&
      (from !== null || chat !== null)) ||
    // A decision is taken by its ID on what the action says.
    (action !== null &&
      (type !== "approval" ||
        !pending ||
        session === "0" ||
        target === null ||
        decimal(target) === null))
  )
    throw invalid();
  return {
    id: key,
    kind: type,
    title: text(fields["title"]),
    body: text(fields["body"]),
    at: Number(at),
    count,
    read,
    pending,
    session,
    cursor,
    room,
    target,
    sender: from,
    chat: chat === null ? null : text(chat),
    unread: unreadOf(fields["unread"], count, read),
    action: action === null ? null : text(action),
  };
}

export async function load(key: string, etag: string | null) {
  const reply = await requestIfChanged(
    RpcMethod.INBOX_GET,
    key,
    etag,
    MAX_BYTES,
    LIMIT_MS,
  );
  if (reply === null) return null;
  const rows = record(reply.value)["items"];
  if (!Array.isArray(rows)) throw invalid();
  const ids = new Set<string>();
  const items = rows.map((row) => {
    const entry = item(row);
    if (ids.has(entry.id)) throw invalid();
    ids.add(entry.id);
    return entry;
  });
  return { items, ids, etag: reply.etag };
}

export type Change = { read: readonly string[] } | { resolve: string };

export async function save(key: string, change: Change): Promise<void> {
  if (
    "read" in change
      ? change.read.length === 0 ||
        change.read.length > READ_BATCH ||
        change.read.some((value) => !ID.test(value))
      : !ID.test(change.resolve)
  )
    throw invalid();
  const reply = await request(
    RpcMethod.INBOX_CHANGE,
    key,
    change,
    1024,
    LIMIT_MS,
  );
  if (record(reply)["ok"] !== true) throw invalid();
}
