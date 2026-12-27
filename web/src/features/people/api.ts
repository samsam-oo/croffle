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
  Seat,
  SharedBot,
  SocialAction,
  User,
} from "./types";
import {
  MAX_ROOM_BOTS,
  activeMembers,
  isDirectReview,
  roomBot,
  roomBots,
} from "./types";
import { qualified, validUsername } from "./address";

const PATH = "/api/people";
const READ_MS = 15_000;
const MAX_ROOMS = 96; // 32 local, 32 independent, plus the newest 32 closed.
const MAX_INVITE_MESSAGES = 256;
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

function sharedBot(value: Json): SharedBot {
  const fields = record(value);
  return { id: id(fields["id"]), name: text(fields["name"]) };
}

function member(value: Json): Member {
  const fields = record(value);
  const result: Member = {
    ...profile(fields),
    bot: fields["bot"] === null ? null : text(fields["bot"]),
    allow_bots: flag(fields["allow_bots"]),
  };
  if (fields["joined_after"] !== undefined)
    result.joined_after = id(fields["joined_after"]);
  if (fields["left_after"] !== undefined)
    result.left_after =
      fields["left_after"] === 0n ? 0 : id(fields["left_after"]);
  if (fields["bots"] !== undefined) {
    const bots = list(fields["bots"], MAX_ROOM_BOTS).map((value) => {
      const bot = record(value);
      return {
        id: id(bot["id"]),
        name: text(bot["name"]),
        allow_bots: flag(bot["allow_bots"]),
      };
    });
    if (result.bot !== null || result.allow_bots || bots.length === 0)
      throw invalid();
    let previous = 0;
    for (const bot of bots) {
      if (bot.id <= previous) throw invalid();
      previous = bot.id;
    }
    result.bots = bots;
  }
  return result;
}

/** An omitted bot ID is unambiguous only for a single-bot owner. */
function address(
  members: readonly Member[],
  owner: string | null,
  value: Json | undefined,
): number | undefined {
  if (owner === null) {
    if (value !== undefined) throw invalid();
    return undefined;
  }
  const person = members.find((item) => item.id === owner);
  if (person === undefined) throw invalid();
  if (value === undefined) {
    if (person.bot === null) throw invalid();
    return undefined;
  }
  const botId = id(value);
  if (roomBot(person, botId) === undefined) throw invalid();
  return botId;
}

function message(
  value: Json,
  members: readonly Member[],
  local: boolean,
): Message {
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
  const result: Message = {
    id: identifier(fields["id"]),
    author: identifier(fields["author"]),
    kind,
    target: fields["target"] === null ? null : identifier(fields["target"]),
    reply_to:
      fields["reply_to"] === null ? null : identifier(fields["reply_to"]),
    text: text(fields["text"]),
    via_bot: flag(fields["via_bot"]),
  };
  const author = address(
    members,
    result.via_bot ? result.author : null,
    fields["author_bot"],
  );
  const target = address(members, result.target, fields["target_bot"]);
  if (author !== undefined) result.author_bot = author;
  if (target !== undefined) result.target_bot = target;
  if (fields["batch"] !== undefined) {
    if (
      !local ||
      kind !== "message" ||
      result.target === null ||
      result.via_bot
    )
      throw invalid();
    result.batch = identifier(fields["batch"]);
  }
  return result;
}

function validateDirect({ local, me, bot_id, room }: Local) {
  const { members, messages, status, host } = room;
  const owner = members.find(
    (person) => person.bot !== null || person.bots !== undefined,
  );
  const requester = members.find(
    (person) => person.bot === null && person.bots === undefined,
  );
  if (
    !local ||
    members.length !== 2 ||
    owner === undefined ||
    requester === undefined ||
    owner.id === requester.id ||
    (host !== owner.id && host !== requester.id) ||
    status === "open"
  )
    throw invalid();

  if (bot_id !== null) {
    if (
      me !== owner.id ||
      status !== "active" ||
      messages.length !== 0 ||
      (owner.bots !== undefined && owner.bots[0]?.id !== bot_id)
    )
      throw invalid();
    return;
  }
  if (me !== requester.id) throw invalid();
  for (const post of messages) {
    if (post.kind === "message") {
      if (
        post.author !== me ||
        post.target !== owner.id ||
        post.via_bot ||
        post.reply_to !== null ||
        (post.batch !== undefined && owner.bots === undefined)
      )
        throw invalid();
    } else {
      const mine = post.kind === "confirm" || post.kind === "cancel";
      if (
        post.author !== (mine ? me : owner.id) ||
        post.target !== null ||
        post.reply_to === null ||
        (post.kind !== "decision" && post.via_bot === mine)
      )
        throw invalid();
    }
  }
}

function local(value: Json): Local {
  const fields = record(value);
  const room = record(fields["room"] ?? null);
  const status = room["status"];
  if (status !== "open" && status !== "active" && status !== "closed")
    throw invalid();
  const friends = flag(fields["local"] ?? false);
  const direct = room["direct"] !== undefined && flag(room["direct"]);
  const botId = fields["bot_id"] === null ? null : id(fields["bot_id"]);
  // Friends chats keep their full history. Bound the response bytes instead.
  const messages = room["messages"];
  if (
    !Array.isArray(messages) ||
    (!friends && messages.length > MAX_INVITE_MESSAGES)
  )
    throw invalid();
  const members = list(room["members"] ?? null, 8).map(member);
  let count = 0;
  for (const person of members) {
    if (
      person.joined_after !== undefined &&
      (!friends || direct || person.joined_after > messages.length)
    )
      throw invalid();
    if (
      person.left_after !== undefined &&
      (!friends ||
        direct ||
        person.left_after > messages.length ||
        person.left_after < (person.joined_after ?? 0))
    )
      throw invalid();
    // A review projects only the bots with pending questions. Even one
    // remaining bot keeps its explicit address from the original roster.
    if (
      person.bots !== undefined &&
      (!friends || (person.bots.length === 1 && !(direct && botId !== null)))
    )
      throw invalid();
    count += person.bots?.length ?? (person.bot === null ? 0 : 1);
  }
  if (count > MAX_ROOM_BOTS) throw invalid();
  const result: Local = {
    local: friends,
    me: identifier(fields["me"]),
    bot_id: botId,
    rules: text(fields["rules"]),
    revision: fields["revision"] === 0n ? 0 : id(fields["revision"]),
    room: {
      id: identifier(room["id"]),
      title: text(room["title"]),
      host: identifier(room["host"]),
      status,
      members,
      messages: messages.map((item) => message(item, members, friends)),
    },
  };
  if (direct) {
    result.room.direct = true;
    validateDirect(result);
  }
  if (fields["bot_rules"] !== undefined) {
    const own = members.find((person) => person.id === result.me)?.bots;
    if (direct || own === undefined) throw invalid();
    const rules: Record<string, string> = {};
    for (const [key, rule] of Object.entries(record(fields["bot_rules"]))) {
      if (!own.some((bot) => String(bot.id) === key)) throw invalid();
      rules[key] = text(rule);
    }
    result.bot_rules = rules;
  }
  return result;
}

function pending(value: Json, rooms: readonly Local[]): Pending {
  const fields = record(value);
  const result: Pending = {
    room: identifier(fields["room"]),
    request: identifier(fields["request"]),
    question: text(fields["question"]),
    requester: identifier(fields["requester"]),
    via_bot: flag(fields["via_bot"]),
    draft: text(fields["draft"]),
    rule: text(fields["rule"]),
  };
  const local = rooms.find((item) => item.room.id === result.room);
  if (local === undefined) throw invalid();
  const { members } = local.room;
  if (
    local.room.direct &&
    (!isDirectReview(local) ||
      result.via_bot ||
      result.requester === local.me ||
      !members.some((person) => person.id === result.requester))
  )
    throw invalid();
  const author = address(
    members,
    result.via_bot ? result.requester : null,
    fields["author_bot"],
  );
  const target = address(members, local.me, fields["target_bot"]);
  if (author !== undefined) result.author_bot = author;
  if (target !== undefined) result.target_bot = target;
  return result;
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
  const viewer = profile(fields["profile"] ?? null);
  const rooms = list(fields["rooms"] ?? null, MAX_ROOMS).map(local);
  const requests = list(fields["pending"] ?? null).map((item) =>
    pending(item, rooms),
  );
  for (const room of rooms) {
    if (!room.room.direct) continue;
    if (room.me !== viewer.id) throw invalid();
    if (!isDirectReview(room)) continue;
    for (const member of room.room.members) {
      if (member.id !== room.me) continue;
      for (const bot of roomBots(member)) {
        if (
          !requests.some(
            (item) => item.room === room.room.id && item.target_bot === bot.id,
          )
        )
          throw invalid();
      }
    }
  }
  return {
    etag: reply.etag,
    data: {
      profile: viewer,
      rooms,
      pending: requests,
    },
  };
}

function identity(fields: Record<string, Json>, remoteAllowed: boolean) {
  const username = text(fields["username"]);
  const avatar = text(fields["avatar"]);
  if (
    !(validUsername(username) || (remoteAllowed && qualified(username))) ||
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
  return {
    ...identity(fields, false),
    role,
    suspended: flag(fields["suspended"]),
  };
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
    ...identity(fields, true),
    relation,
    bots: list(fields["bots"] ?? null, 64).map(sharedBot),
    sharing: list(fields["sharing"] ?? null, 64).map((value) => {
      const grant = record(value);
      return {
        bot_id: id(grant["bot_id"]),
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
  // 15 local and 128 remote contacts, each with up to 64 escaped 4 KiB grants.
  const reply = await requestIfChanged(SOCIAL, key, etag, 256 << 20, READ_MS);
  if (reply === null) return null;
  return {
    etag: reply.etag,
    data: list(record(reply.value)["contacts"] ?? null, 15 + 128).map(contact),
  };
}

export interface ChatSuggestion {
  id: string;
  title: string;
}

/** Look up an ordinary room without creating one or granting access. */
export async function suggestChat(
  key: string,
  members: readonly Seat[],
  signal: AbortSignal,
): Promise<ChatSuggestion | null> {
  const reply = record(
    await request(
      "POST",
      SOCIAL,
      key,
      {
        op: "suggest",
        members: members.map(({ user, bot_ids }) => ({ user, bot_ids })),
      },
      undefined,
      READ_MS,
      signal,
    ),
  );
  if (Object.keys(reply).length !== 1) throw invalid();
  if (reply["room"] === null) return null;
  const room = record(reply["room"] ?? null);
  const title = text(room["title"]);
  if (Object.keys(room).length !== 2 || title.trim() === "") throw invalid();
  return { id: identifier(room["id"]), title };
}

/** Bind the additional IDs to the visible audience, never to display names. */
export async function roster(key: string, local: Local): Promise<Seat[]> {
  const { room, me } = local;
  if (!local.local || room.status !== "active" || isDirectReview(local))
    throw invalid();
  const reply = record(
    await request(
      "POST",
      SOCIAL,
      key,
      { op: "roster", room: room.id },
      undefined,
      READ_MS,
    ),
  );
  const audience = activeMembers(room.members);
  const members = list(reply["members"] ?? null, audience.length);
  if (
    Object.keys(reply).length !== 1 ||
    members.length < 2 ||
    members.length !== audience.length
  )
    throw invalid();

  const seen = new Set<string>();
  const seats = members.map((value) => {
    const fields = record(value);
    const user = identifier(fields["user"]);
    const member = audience.find((person) => person.id === user);
    if (Object.keys(fields).length !== 2 || !member || seen.has(user))
      throw invalid();
    seen.add(user);
    const bot_ids = list(fields["bot_ids"] ?? null, MAX_ROOM_BOTS).map(id);
    const bots = roomBots(member);
    if (
      bot_ids.length !== bots.length ||
      bots.some((bot) => bot.id !== undefined && !bot_ids.includes(bot.id)) ||
      (user === me && member.bot !== null && bot_ids[0] !== local.bot_id)
    )
      throw invalid();
    return { user, bot_ids };
  });
  if (!seen.has(me)) throw invalid();
  return seats;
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
  action: Extract<SocialAction, { op: "chat" | "expand" }>,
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
  if (action.op !== "chat" && action.op !== "expand") return null;
  const room = identifier(reply["room"]);
  if (
    action.op === "expand" &&
    (room !== action.room || Object.keys(reply).length !== 1)
  )
    throw invalid();
  return room;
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
  if (action.op === "chat" && action.direct) {
    const multiple = action.members[0]?.bot_ids !== undefined;
    const chat = multiple ? "private chat" : "1:1 chat";
    if (error instanceof RequestError) {
      // Engines predating direct chats reject the unknown field as invalid.
      if (
        (error.status === 400 && error.code === "invalid") ||
        (error.status === 404 && error.code === "not_found")
      )
        return `The engine didn’t accept this ${chat} request. Ask the server operator to check for an engine update.`;
      if (error.status === 403 && error.code === "forbidden")
        return `The engine denied access to this ${chat}. Refresh to check your access.`;
      if (error.status === 429 && error.code === "limited")
        return "The chat limit has been reached. One of you needs to close an active chat first.";
    }
    return `Could not verify a ${chat} with ${multiple ? "these bots" : "this bot"}. Refresh before trying again.`;
  }
  switch (error instanceof RequestError ? error.status : 0) {
    case 409:
      if (action.op === "update")
        return "That username is unavailable. Try another one.";
      if (action.op === "request")
        return "You already have a connection or a pending request.";
      if (action.op === "expand")
        return "The chat or access changed, or a chat with these bots already exists. Refresh and check your chats.";
      return "This changed on another device. Refresh and try again.";
    case 429:
      return "Limit reached. Wait a moment before trying again.";
    case 400:
    case 403:
    case 404:
      if (action.op === "request")
        return action.username.includes("@")
          ? "Could not send the request. Check the full address and ask your admin whether federation is enabled for that server."
          : "Could not send the request. Check the username.";
      if (action.op === "expand" || (action.op === "chat" && action.fresh))
        return "Check that everyone is friends and that your friends’ bots are available to everyone in the chat.";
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
        ? "Chat limit reached. Start a new chat to keep talking."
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
