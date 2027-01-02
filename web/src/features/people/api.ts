import type { PlainKey } from "../../i18n";
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import {
  RequestError,
  count,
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
import { MAX_IMAGES, MAX_TIME_MS } from "../connection/protocol";
import { attachedOf } from "./roomLog";
import type {
  AccountAction,
  Accounts,
  Action,
  Attached,
  Contact,
  IssuedLink,
  Local,
  Member,
  Message,
  Pending,
  People,
  PendingPost,
  Profile,
  RoomAbility,
  RoomHead,
  Seat,
  SharedBot,
  SocialAction,
  Stay,
  User,
} from "./types";
import {
  MAX_ROOM_BOTS,
  activeMembers,
  formerBot,
  isDirectReview,
  roomBot,
  roomBots,
} from "./types";
import { qualified, validUsername } from "./address";
import type { AccountLink } from "./links";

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
  if (fields["earlier"] !== undefined)
    result.earlier = stays(fields["earlier"]);
  return result;
}

/** Most memberships a room ever has, with those that ended. */
const MAX_STAYS = 64;

function stays(value: Json): Stay[] {
  let end = 0;
  return list(value, MAX_STAYS).map((item) => {
    const fields = record(item);
    const joined = count(fields["joined_after"] ?? null);
    const left = count(fields["left_after"] ?? null);
    if (joined < end || left < joined) throw invalid();
    end = left;
    return {
      joined_after: joined,
      left_after: left,
      bots: list(fields["bots"] ?? null, MAX_ROOM_BOTS).map((value) => {
        const bot = record(value);
        return { ...sharedBot(bot), allow_bots: flag(bot["allow_bots"]) };
      }),
    };
  });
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
  if ((roomBot(person, botId) ?? formerBot(person, botId)) === undefined)
    throw invalid();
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
    kind !== "decision" &&
    kind !== "note" &&
    fields["of"] === undefined
  )
    throw invalid();
  const result: Message = {
    id: identifier(fields["id"]),
    author: identifier(fields["author"]),
    kind: fields["of"] === undefined ? (kind as Message["kind"]) : "change",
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

/**
 * Gives each of `messages` what the entries of `values` that change it say. The
 * engine put the latest text in already.
 */
function applyChanges(
  messages: readonly Message[],
  values: readonly Json[],
): void {
  for (const value of values) {
    const fields = record(value);
    if (fields["of"] === undefined) continue;
    const of = identifier(fields["of"]);
    const post = messages.find(({ id }) => id === of);
    if (post === undefined) throw invalid();
    for (const entry of post.batch === undefined
      ? [post]
      : messages.filter(({ batch }) => batch === post.batch)) {
      if (fields["kind"] === "edit") entry.edited = true;
      else if (fields["kind"] === "delete") {
        entry.deleted = true;
        delete entry.edited;
        delete entry.reactions;
      } else if (fields["kind"] === "react") {
        const emoji = text(fields["emoji"]);
        const owner = identifier(fields["author"]);
        const bot = fields["author_bot"];
        const user =
          fields["via_bot"] === true ? `${owner}:${String(id(bot))}` : owner;
        const on = flag(fields["on"]);
        if (
          on &&
          entry.reactions?.some(
            (reaction) =>
              reaction.emoji === emoji && reaction.by.includes(user),
          )
        )
          continue;
        const others = (entry.reactions ?? []).map((reaction) => ({
          emoji: reaction.emoji,
          by:
            reaction.emoji === emoji
              ? reaction.by.filter((id) => id !== user)
              : reaction.by,
        }));
        if (on) {
          const known = others.find((reaction) => reaction.emoji === emoji);
          if (known === undefined) others.push({ emoji, by: [user] });
          else known.by = [...known.by, user];
        }
        const left = others.filter(({ by }) => by.length > 0);
        if (left.length === 0) delete entry.reactions;
        else entry.reactions = left;
      }
    }
  }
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
    if (post.kind === "note" || post.kind === "change") continue;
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

/** A Unix millisecond time a `Date` can hold; 0 is unknown. */
function sentAt(value: Json): number {
  const time = count(value);
  if (time > MAX_TIME_MS) throw invalid();
  return time;
}

const ABILITIES: Readonly<Record<string, RoomAbility>> = {
  room_log: "room_log",
  live: "live",
  files: "files",
  edits: "edits",
  reactions: "reactions",
};
/** Posts that wait for another server at once, far more than one person has. */
const MAX_PENDING_POSTS = 1024;

/** What comes with a room in the log; undefined for any other. */
function head(fields: Record<string, Json>): RoomHead | undefined {
  if (fields["session"] === undefined) return undefined;
  return {
    session: id(fields["session"]),
    last: count(fields["last_seq"]),
    reads: new Map(
      Object.entries(record(fields["reads"] ?? {})).map(([user, seq]) => [
        identifier(user),
        count(seq),
      ]),
    ),
    // An engine may know more than this page.
    can: new Set(
      list(fields["can"] ?? []).flatMap((name) => ABILITIES[text(name)] ?? []),
    ),
    behind: list(fields["behind"] ?? []).map(identifier),
    pending: list(fields["pending"] ?? [], MAX_PENDING_POSTS).map(pendingPost),
  };
}

function pendingPost(value: Json): PendingPost {
  const fields = record(value);
  const state = fields["state"];
  const kind = fields["kind"] ?? "message";
  if (
    (state !== "sending" && state !== "not_sent") ||
    (kind !== "message" && kind !== "edit" && kind !== "delete")
  )
    throw invalid();
  return {
    id: identifier(fields["id"]),
    kind,
    ...(kind === "message" ? {} : { of: identifier(fields["of"]) }),
    text: text(fields["text"]),
    ...attached(fields["files"]),
    state,
  };
}

/** What a post came with, as the engine names it; nothing without any. */
function attached(value: Json | undefined): { attached?: Attached } {
  if (value === undefined) return {};
  return attachedOf(
    list(value, MAX_IMAGES).map((entry) => {
      const file = record(entry);
      return {
        name: text(file["name"] ?? ""),
        type: text(file["type"]),
        size: count(file["size"]),
        image: file["image"] === true,
      };
    }),
  );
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
  const log = head(fields);
  // Friends chats keep their full history. Bound the response bytes instead.
  // Those in the log come without.
  const messages = room["messages"] ?? (log === undefined ? null : []);
  if (
    !Array.isArray(messages) ||
    (!friends && messages.length > MAX_INVITE_MESSAGES)
  )
    throw invalid();
  const members = list(room["members"] ?? null, MAX_STAYS).map(member);
  const last = log?.last ?? messages.length;
  let seats = 0;
  for (const person of members) {
    if (
      person.joined_after !== undefined &&
      (!friends || direct || person.joined_after > last)
    )
      throw invalid();
    if (
      person.left_after !== undefined &&
      (!friends ||
        direct ||
        person.left_after > last ||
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
    if (
      person.earlier !== undefined &&
      (!friends ||
        direct ||
        (person.earlier.at(-1)?.left_after ?? 0) > (person.joined_after ?? 0))
    )
      throw invalid();
    if (person.left_after === undefined)
      seats += person.bots?.length ?? (person.bot === null ? 0 : 1);
  }
  if (seats > MAX_ROOM_BOTS) throw invalid();
  const result: Local = {
    local: friends,
    me: identifier(fields["me"]),
    bot_id: botId,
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
  applyChanges(result.room.messages, messages);
  if (direct) {
    result.room.direct = true;
    validateDirect(result);
  }
  // All three are absent from older engines.
  if (fields["sent_at"] !== undefined) {
    const times = list(fields["sent_at"], messages.length);
    if (times.length !== messages.length) throw invalid();
    result.sent_at = times.map(sentAt);
  }
  if (fields["quotes"] !== undefined) {
    result.quotes = new Map(
      Object.entries(record(fields["quotes"])).map(([post, quoted]) => [
        identifier(post),
        identifier(quoted),
      ]),
    );
  }
  if (fields["replies"] !== undefined) result.replies = flag(fields["replies"]);
  if (log !== undefined) {
    result.log = log;
    result.replies = log.can.has("room_log");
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
    ...attached(fields["files"]),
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

export const load = (key: string, etag: string | null) => read(key, etag);

/** Leaves out the posts of the rooms that have them in the log. */
export const loadHeads = (key: string, etag: string | null) =>
  read(key, etag, { log: true });

async function read(
  key: string,
  etag: string | null,
  body?: { readonly log: true },
): Promise<Snapshot<People> | null> {
  const reply = await requestIfChanged(
    RpcMethod.PEOPLE_GET,
    key,
    etag,
    MAX_BYTES,
    READ_MS,
    body,
  );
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
    sharing: list(fields["sharing"] ?? null, 64).map((value) => ({
      bot_id: id(record(value)["bot_id"]),
    })),
  };
}

export async function accounts(
  key: string,
  etag: string | null,
): Promise<Snapshot<Accounts> | null> {
  // Up to 16 members, each with a 96 KiB avatar, and the caller.
  const reply = await requestIfChanged(
    RpcMethod.ACCOUNTS_GET,
    key,
    etag,
    2 << 20,
    READ_MS,
  );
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
  // 15 local and 128 remote contacts, each with a 96 KiB avatar and up to 64 bots.
  const reply = await requestIfChanged(
    RpcMethod.SOCIAL_GET,
    key,
    etag,
    32 << 20,
    READ_MS,
  );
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
      RpcMethod.SOCIAL_CHANGE,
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
      RpcMethod.SOCIAL_CHANGE,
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

function accountLink(value: Json): AccountLink {
  const fields = record(value);
  const kind = fields["kind"];
  if (kind !== "device" && kind !== "invite") throw invalid();
  return {
    id: identifier(fields["id"]),
    kind,
    issued_by: identifier(fields["issued_by"]),
    created_at_ms: sentAt(fields["created_at_ms"] ?? null),
    expires_at_ms:
      fields["expires_at_ms"] === null
        ? null
        : sentAt(fields["expires_at_ms"] ?? null),
    reusable: flag(fields["reusable"]),
    use_count: count(fields["use_count"]),
  };
}

/** The links that can still be used, newest first. */
export async function links(key: string): Promise<AccountLink[]> {
  const reply = record(await request(RpcMethod.LINKS_LIST, key));
  return list(reply["links"] ?? null).map(accountLink);
}

export async function changeAccount(
  key: string,
  action: AccountAction,
): Promise<Partial<IssuedLink>> {
  const reply = record(
    await request(RpcMethod.ACCOUNTS_CHANGE, key, action, undefined, 125_000),
  );
  if (action.op !== "invite" && action.op !== "pair") return {};
  const token = text(reply["token"]);
  if (!/^[a-f0-9]{64}$/.test(token)) throw invalid();
  return { token, link: accountLink(reply["link"] ?? null) };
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
    await request(RpcMethod.SOCIAL_CHANGE, key, action, undefined, 30_000),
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

/** The people whose older server is why the directory refused, if it is. */
export function olderServers(error: unknown): string | null {
  if (!(error instanceof RequestError) || error.code !== "old_server")
    return null;
  const { people } = error.details;
  return Array.isArray(people)
    ? people.filter((name) => typeof name === "string").join(", ")
    : "";
}

/** Why the directory refused `action`, as the key of the text. */
export function directoryProblem(
  error: unknown,
  action: AccountAction | SocialAction,
): PlainKey {
  if (
    action.op === "invite" &&
    error instanceof RequestError &&
    error.status === 503 &&
    error.code === "member_setup_unavailable"
  ) {
    return "people.problem.memberSetup";
  }
  if (action.op === "chat" && action.direct) {
    const oneToOne = action.members[0]?.bot_ids === undefined;
    if (error instanceof RequestError) {
      // Engines predating direct chats reject the unknown field as invalid.
      if (
        (error.status === 400 && error.code === "invalid") ||
        (error.status === 404 && error.code === "not_found")
      )
        return oneToOne
          ? "people.problem.directUnsupported"
          : "people.problem.privateUnsupported";
      if (error.status === 403 && error.code === "forbidden")
        return oneToOne
          ? "people.problem.directDenied"
          : "people.problem.privateDenied";
      if (error.status === 429 && error.code === "limited")
        return "people.problem.chatLimit";
    }
    return oneToOne
      ? "people.problem.directUnverified"
      : "people.problem.privateUnverified";
  }
  if (olderServers(error) !== null) return "people.problem.oldServer";
  switch (error instanceof RequestError ? error.status : 0) {
    case 409:
      if (action.op === "update") return "people.problem.usernameTaken";
      if (action.op === "request") return "people.problem.alreadyConnected";
      if (action.op === "expand") return "people.problem.chatChanged";
      return "people.problem.changed";
    case 429:
      return "people.problem.limited";
    case 400:
    case 403:
    case 404:
      if (action.op === "request")
        return action.username.includes("@")
          ? "people.problem.addressUnreachable"
          : "people.problem.usernameUnknown";
      if (action.op === "expand" || action.op === "chat")
        return "people.problem.notShared";
      return "people.problem.refused";
    default:
      return "people.problem.unconfirmed";
  }
}

export async function post(key: string, action: Action): Promise<void> {
  record(
    await request(RpcMethod.PEOPLE_CHANGE, key, action, undefined, 125_000),
  );
}

/**
 * The key of the text for a refusal. Keep refusals local and never display a
 * response body.
 */
export function problem(error: unknown, action: Action): PlainKey {
  switch (error instanceof RequestError ? error.code : "unavailable") {
    case "old_server":
      return action.op === "send"
        ? "people.problem.filesOldServer"
        : "people.problem.oldServer";
    case "conflict":
      return "people.problem.roomChanged";
    case "limited":
      return action.op === "send"
        ? "people.problem.roomFull"
        : action.op === "edit" || action.op === "react"
          ? "people.problem.changedOften"
          : "people.problem.roomLimited";
    case "forbidden":
    case "invalid":
    case "not_found":
      return "people.problem.roomRefused";
    default:
      return "people.problem.roomUnconfirmed";
  }
}
