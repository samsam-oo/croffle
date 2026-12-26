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
  AccountAction,
  Accounts,
  Action,
  Contact,
  Local,
  Member,
  Message,
  Pending,
  People,
  Profile,
  Result,
  SocialAction,
  User,
} from "./types";

const PATH = "/api/people";
const READ_MS = 15_000;
const MAX_ROOMS = 96; // 32 local, 32 independent, plus the newest 32 closed.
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
    local: flag(fields["local"] ?? false),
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

export interface Snapshot<T> {
  data: T;
  etag: string | null;
}

export async function load(
  key: string,
  etag: string | null,
): Promise<Snapshot<People> | null> {
  const reply = await requestIfChanged(PATH, key, etag, MAX_BYTES, READ_MS);
  if (reply === null) return null;
  const fields = record(reply.value);
  return {
    etag: reply.etag,
    data: {
      profile: profile(fields["profile"] ?? null),
      rooms: list(fields["rooms"] ?? null, MAX_ROOMS).map(local),
      pending: list(fields["pending"] ?? null).map(pending),
    },
  };
}

function identity(fields: Record<string, Json>) {
  const username = text(fields["username"]);
  const avatar = text(fields["avatar"]);
  if (
    !/^[a-z0-9_]{3,32}$/.test(username) ||
    avatar.length > 96 * 1024 ||
    (avatar !== "" &&
      !/^data:image\/(?:png|jpeg);base64,[A-Za-z0-9+/]+={0,2}$/.test(avatar))
  ) {
    throw invalid();
  }
  return {
    ...profile(fields),
    username,
    avatar,
    status: text(fields["status"]),
  };
}

function user(value: Json): User {
  const fields = record(value);
  const role = fields["role"];
  if (role !== "owner" && role !== "admin" && role !== "member")
    throw invalid();
  return { ...identity(fields), role, suspended: flag(fields["suspended"]) };
}

function contact(value: Json): Contact {
  const fields = record(value);
  const relation = fields["relation"];
  if (
    relation !== "friend" &&
    relation !== "incoming" &&
    relation !== "outgoing" &&
    relation !== "blocked"
  ) {
    throw invalid();
  }
  return {
    ...identity(fields),
    relation,
    bots: list(fields["bots"] ?? null, 64).map((value) => {
      const bot = record(value);
      return {
        id: id(bot["id"]),
        name: text(bot["name"]),
        allow_bots: flag(bot["allow_bots"]),
      };
    }),
    sharing: list(fields["sharing"] ?? null, 64).map((value) => {
      const grant = record(value);
      return {
        bot_id: id(grant["bot_id"]),
        allow_bots: flag(grant["allow_bots"]),
        rules: text(grant["rules"]),
      };
    }),
  };
}

const ACCOUNTS = "/api/accounts";
const SOCIAL = "/api/social";

export async function accounts(
  key: string,
  etag: string | null,
): Promise<Snapshot<Accounts> | null> {
  // Up to 16 members, each with a 96 KiB avatar, and the caller.
  const reply = await requestIfChanged(ACCOUNTS, key, etag, 2 << 20, READ_MS);
  if (reply === null) return null;
  const fields = record(reply.value);
  return {
    etag: reply.etag,
    data: {
      me: user(fields["me"] ?? null),
      members: list(fields["members"] ?? null, 16).map(user),
      can_invite: flag(fields["can_invite"]),
    },
  };
}

export async function contacts(
  key: string,
  etag: string | null,
): Promise<Snapshot<Contact[]> | null> {
  // 15 contacts with avatars and up to 64 JSON-escaped 4 KiB grants each.
  const reply = await requestIfChanged(SOCIAL, key, etag, 32 << 20, READ_MS);
  if (reply === null) return null;
  return {
    etag: reply.etag,
    data: list(record(reply.value)["contacts"] ?? null, 15).map(contact),
  };
}

export async function changeAccount(
  key: string,
  action: AccountAction,
): Promise<{ token?: string }> {
  const reply = record(
    await request("POST", ACCOUNTS, key, action, undefined, 125_000),
  );
  if (action.op !== "invite" && action.op !== "pair") return {};
  const token = text(reply["token"]);
  if (!/^[a-f0-9]{64}$/.test(token)) throw invalid();
  return { token };
}

export function changeContacts(
  key: string,
  action: Extract<SocialAction, { op: "chat" }>,
): Promise<string>;
export function changeContacts(
  key: string,
  action: SocialAction,
): Promise<string | null>;
export async function changeContacts(
  key: string,
  action: SocialAction,
): Promise<string | null> {
  const reply = record(
    await request("POST", SOCIAL, key, action, undefined, 30_000),
  );
  return action.op === "chat" ? identifier(reply["room"]) : null;
}

export function directoryProblem(
  error: unknown,
  action: AccountAction | SocialAction,
): string {
  if (
    action.op === "invite" &&
    error instanceof RequestError &&
    error.status === 503 &&
    error.code === "member_setup_unavailable"
  ) {
    return "This server can’t create member workspaces. Ask the server operator to check database permissions.";
  }
  switch (error instanceof RequestError ? error.status : 0) {
    case 409:
      if (action.op === "update")
        return "That username is unavailable. Try another one.";
      if (action.op === "request")
        return "You already have a connection or a pending request.";
      return "This changed on another device. Refresh and try again.";
    case 429:
      return "Limit reached. Wait a moment before trying again.";
    case 400:
    case 403:
    case 404:
      if (action.op === "request")
        return "Could not send the request. Check the username.";
      if (action.op === "chat" && action.share !== undefined)
        return "Could not share and start the chat. Check that everyone is friends and has access to any bots your friends are bringing.";
      if (action.op === "chat")
        return "Check that everyone is friends and each bot is shared with everyone in the chat.";
      return "The engine refused this change. Check the details and your permissions.";
    default:
      return "Could not confirm this change. Refresh before trying again.";
  }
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
