import {
  RequestError,
  flag,
  id,
  invalid,
  list,
  record,
  request,
  requestIfChanged,
  text,
  type Json,
} from "../connection/http";
import type {
  Action,
  Local,
  Member,
  Message,
  Pending,
  People,
  Profile,
  Result,
} from "./types";

const PATH = "/api/people";
const READ_MS = 15_000;
const MAX_ROOMS = 64; // 32 open or active, plus the newest 32 closed.
const MAX_MESSAGES = 256;
const MAX_BYTES = 128 * 1024 * 1024;

function identifier(value: Json | undefined): string {
  const result = text(value);
  if (!/^[a-f0-9]{32}$/.test(result)) throw invalid();
  return result;
}

function profile(value: Json): Profile {
  const fields = record(value);
  return { id: identifier(fields["id"]), name: text(fields["name"]) };
}

function member(value: Json): Member {
  const fields = record(value);
  return {
    ...profile(fields),
    bot: fields["bot"] === null ? null : text(fields["bot"]),
    allow_bots: flag(fields["allow_bots"]),
  };
}

function message(value: Json): Message {
  const fields = record(value);
  const kind = fields["kind"];
  if (
    kind !== "message" &&
    kind !== "reply" &&
    kind !== "offer" &&
    kind !== "confirm" &&
    kind !== "cancel" &&
    kind !== "decision"
  )
    throw invalid();
  return {
    id: identifier(fields["id"]),
    author: identifier(fields["author"]),
    kind,
    target: fields["target"] === null ? null : identifier(fields["target"]),
    reply_to:
      fields["reply_to"] === null ? null : identifier(fields["reply_to"]),
    text: text(fields["text"]),
    via_bot: flag(fields["via_bot"]),
  };
}

function local(value: Json): Local {
  const fields = record(value);
  const room = record(fields["room"] ?? null);
  const status = room["status"];
  if (status !== "open" && status !== "active" && status !== "closed")
    throw invalid();
  return {
    me: identifier(fields["me"]),
    bot_id: fields["bot_id"] === null ? null : id(fields["bot_id"]),
    rules: text(fields["rules"]),
    revision: fields["revision"] === 0n ? 0 : id(fields["revision"]),
    room: {
      id: identifier(room["id"]),
      title: text(room["title"]),
      host: identifier(room["host"]),
      status,
      members: list(room["members"] ?? null, 8).map(member),
      messages: list(room["messages"] ?? null, MAX_MESSAGES).map(message),
    },
  };
}

function pending(value: Json): Pending {
  const fields = record(value);
  return {
    room: identifier(fields["room"]),
    request: identifier(fields["request"]),
    question: text(fields["question"]),
    requester: identifier(fields["requester"]),
    via_bot: flag(fields["via_bot"]),
    draft: text(fields["draft"]),
    rule: text(fields["rule"]),
  };
}

export interface Reminder {
  room: string;
  bot_id: number;
}

/** No room text, rules or private questions while the window is closed. */
export async function reminders(key: string): Promise<Reminder[]> {
  const data = record(
    await request(
      "GET",
      `${PATH}/pending`,
      key,
      undefined,
      512 * 1024,
      READ_MS,
    ),
  );
  return list(data["pending"] ?? null).map((item) => {
    const fields = record(item);
    return { room: identifier(fields["room"]), bot_id: id(fields["bot_id"]) };
  });
}

export interface Snapshot {
  people: People;
  etag: string | null;
}

export async function load(
  key: string,
  etag: string | null,
): Promise<Snapshot | null> {
  const reply = await requestIfChanged(PATH, key, etag, MAX_BYTES, READ_MS);
  if (reply === null) return null;
  const fields = record(reply.value);
  return {
    etag: reply.etag,
    people: {
      profile:
        fields["profile"] === null ? null : profile(fields["profile"] ?? null),
      rooms: list(fields["rooms"] ?? null, MAX_ROOMS).map(local),
      pending: list(fields["pending"] ?? null).map(pending),
    },
  };
}

/** The engine contacts the host. Never follow an invite or send it a device key. */
export function inviteOrigin(code: string): string | null {
  if (code.length > 2048 || !URL.canParse(code)) return null;
  const { origin, protocol, hostname, hash } = new URL(code);
  const local =
    hostname === "127.0.0.1" ||
    hostname === "[::1]" ||
    hostname === "localhost";
  if (protocol !== "https:" && !(local && protocol === "http:")) return null;
  return code === `${origin}/${hash}` &&
    /^#room=[a-f0-9]{32}&key=[a-f0-9]{64}$/.test(hash)
    ? origin
    : null;
}

export async function post(key: string, action: Action): Promise<Result> {
  const data = record(
    await request("POST", PATH, key, action, undefined, 125_000),
  );
  switch (action.op) {
    case "create":
    case "join":
      return { room: identifier(data["room"]) };
    case "invite": {
      const code = text(data["code"]);
      if (inviteOrigin(code) === null) throw invalid();
      return { code };
    }
    case "preview":
      return { text: text(data["text"]) };
    default:
      return {};
  }
}

/** Keep refusals local and never display a response body or an invite code. */
export function problem(error: unknown, action: Action): string {
  switch (error instanceof RequestError ? error.code : "unavailable") {
    case "conflict":
      return "This changed on another device. Review the latest version and try again.";
    case "limited":
      return action.op === "send"
        ? "Room is full. Create a new room to keep chatting."
        : "Limit reached. Check the room and try again.";
    case "forbidden":
    case "invalid":
    case "not_found":
      if (action.op === "join")
        return "Could not join. Check the host and ask for a fresh invite.";
      if (action.op === "invite")
        return "Use a reachable HTTPS engine address to invite people. HTTP only works on loopback.";
      return "The engine refused this request. Check the room and remove any keys or secrets from your text.";
    default:
      return "Could not confirm this change. Check the room before trying again.";
  }
}
