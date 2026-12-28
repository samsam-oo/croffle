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
import { MAX_TIME_MS } from "../connection/protocol";

const PATH = "/api/inbox";
const LIMIT_MS = 15_000;
// Pending work does not age out. Bound the wire size, not the number of rows.
const MAX_BYTES = 32 * 1024 * 1024;
const ID = /^[a-z0-9:_-]{1,128}$/;
export const READ_BATCH = 100;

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

function item(value: Json): Item {
  const fields = record(value);
  const key = text(fields["id"]);
  const type = kind(fields["kind"]);
  const at = fields["at"];
  const session =
    type === "approval" && fields["session"] === "0"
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
  return {
    id: key,
    kind: type,
    title: text(fields["title"]),
    body: text(fields["body"]),
    at: Number(at),
    count: id(fields["count"]),
    read: flag(fields["read"]),
    pending: flag(fields["pending"]),
    session,
    cursor,
    room,
    target,
  };
}

export async function load(key: string, etag: string | null) {
  const reply = await requestIfChanged(PATH, key, etag, MAX_BYTES, LIMIT_MS);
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
  const reply = await request("POST", PATH, key, change, 1024, LIMIT_MS);
  if (record(reply)["ok"] !== true) throw invalid();
}
