/**
 * Channel RPC methods of the engine: the Discord and
 * Slack bots, incoming hooks, and outgoing webhooks an owner connected, who
 * may use each one, and how its messages are answered. Same request rules as
 * the rest of the app (connection/http.ts). A token or signing secret only
 * ever travels to the engine; no reply carries one, and nothing here is kept
 * in the browser. Field names are the engine's own, so a config is sent back
 * exactly as it was read.
 */
import { t, type PlainKey } from "../../i18n";
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import {
  RequestError,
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
import { MAX_BOTS, nameProblemKey } from "./mcp";

export { RequestError };

export type Provider = "discord" | "slack" | "incoming" | "outgoing";
/** How `keywords` are looked for in a message. */
export type MatchMode = "contains" | "starts" | "exact" | "regex";
/** Where an answer goes: where it was asked, a new thread, or the channel. */
export type ReplyPlace = "same" | "thread" | "channel";
/** What in a thread is answered without a new trigger. */
export type ThreadMode =
  "mention" | "after_mention" | "after_reply" | "all" | "never";
/**
 * Whose answers may use memory and profile: everyone who may use the bot,
 * the people of `memory_users`, or, from before there was a choice, everyone
 * in the list of allowed `users`.
 */
export type MemoryScope = "selected" | "all" | "listed";

/** When and where one connection answers; never who may use it. */
export interface Rules {
  /** Take messages in without answering them. */
  readonly receive_only: boolean;
  readonly dm: boolean;
  readonly mention: boolean;
  readonly replied: boolean;
  readonly all: boolean;
  readonly keywords: readonly string[];
  readonly match_mode: MatchMode;
  readonly case_sensitive: boolean;
  readonly reply: ReplyPlace;
  readonly threads: ThreadMode;
  /** Seconds a channel conversation stays open; 0 is off. */
  readonly channel_follow: number;
  /** Seconds a thread conversation stays open; 0 has no limit. */
  readonly thread_follow: number;
  readonly initiator_only: boolean;
  readonly ignore_others: boolean;
  /** Slack only: also show a thread answer in the channel. */
  readonly broadcast: boolean;
  /** Discord and Slack: show the bot typing while it answers. */
  readonly typing: boolean;
  /** Status reactions: an emoji, or empty for none. */
  readonly processing: string;
  readonly completed: string;
  readonly failed: string;
  /** Earlier messages given to the bot, 0 to `MAX_CONTEXT`. */
  readonly context: number;
  /** Seconds an unanswered message is kept as context; 0 drops it. */
  readonly retention: number;
  /**
   * Discord and Slack: take in what other bots, and webhooks, write, and
   * later edits of a message, as context only.
   */
  readonly read_bots: boolean;
  readonly read_webhooks: boolean;
  readonly read_edits: boolean;
  /** Bring an answer being written up to date with newer context. */
  readonly live_updates: boolean;
  /** Answer a bot or webhook that is taken in when it mentions this bot. */
  readonly answer_bots: boolean;
  /**
   * Discord and Slack: an answer to a person may look up older messages of
   * its own conversation on the platform; not while `context` is 0.
   */
  readonly platform_history: boolean;
  /** Discord and Slack: answers may use app tools in the answering bot. */
  readonly app_tools: boolean;
  /**
   * Discord and Slack: answers to the people of `memory_scope` may use the
   * answering bot's memory, and the user's profile. On Discord the bot also
   * learns memories from the conversations `memory` covers, as its settings
   * say.
   */
  readonly memory: boolean;
  readonly user_profile: boolean;
  readonly memory_scope: MemoryScope;
  /** The user IDs of the scope `selected`. */
  readonly memory_users: readonly string[];
  /**
   * Also in channels, where others see the answer, and not only in direct
   * messages. The scope `listed` always covers both.
   */
  readonly memory_in_rooms: boolean;
}

/** The most earlier messages given to the bot. */
export const MAX_CONTEXT = 40;

/** Open, maximum context defaults for a new Discord or Slack connection. */
export const OPEN_ANSWER_DEFAULTS = {
  app_tools: true,
  memory: true,
  user_profile: true,
  memory_scope: "all",
  memory_in_rooms: true,
  context: MAX_CONTEXT,
  retention: 2_592_000,
  read_bots: true,
  read_webhooks: true,
  read_edits: true,
  live_updates: true,
  platform_history: true,
} satisfies Pick<
  Rules,
  | "app_tools"
  | "memory"
  | "user_profile"
  | "memory_scope"
  | "memory_in_rooms"
  | "context"
  | "retention"
  | "read_bots"
  | "read_webhooks"
  | "read_edits"
  | "live_updates"
  | "platform_history"
>;

/** What one bot may do on a connection by itself. */
export interface Grant {
  readonly bot: number;
  readonly send: boolean;
  readonly react: boolean;
  /** Read older messages from the platform itself, never direct messages. */
  readonly history: boolean;
}

/** The grant that allows a bot nothing. */
export function noGrant(bot: number): Grant {
  return { bot, send: false, react: false, history: false };
}

/** Whether a grant allows anything; one of nothing is not kept. */
export function grantsAny({ send, react, history }: Grant): boolean {
  return send || react || history;
}

export interface ChannelConfig {
  readonly name: string;
  readonly provider: Provider;
  /** The bot that answers. */
  readonly owner: number;
  readonly enabled: boolean;
  /**
   * Every channel the bot can see but `blocked_rooms`, instead of `rooms`
   * alone. The list not in use is kept, and never means its opposite.
   */
  readonly all_rooms: boolean;
  /** Channel IDs messages are taken from and sent to; empty is none. */
  readonly rooms: readonly string[];
  readonly blocked_rooms: readonly string[];
  /**
   * Everyone but `blocked_users` and `blocked_roles`, instead of `users` and
   * `roles` alone.
   */
  readonly all_users: boolean;
  readonly users: readonly string[];
  /** Discord only; a message needs an allowed user or an allowed role. */
  readonly roles: readonly string[];
  readonly blocked_users: readonly string[];
  /** Discord only. */
  readonly blocked_roles: readonly string[];
  readonly grants: readonly Grant[];
  /** Per-connection, per-bot action overrides; missing nodes inherit defaults. */
  readonly permissions?: Readonly<
    Record<string, Readonly<Record<string, boolean>>>
  >;
  readonly rules: Rules;
  /** Rules that replace `rules` whole in one channel, by its ID. */
  readonly overrides: Readonly<Record<string, Rules>>;
  /** The owner's own directions for answers and for a hook's events. */
  readonly instructions: string;
  /**
   * The most messages handled in any `rate_minutes` minutes, up to
   * `MAX_RATE`; 0 has no limit, and keeps the minutes.
   */
  readonly rate: number;
  /** 1 to `MAX_RATE_MINUTES`. */
  readonly rate_minutes: number;
  /** The same for the messages of one person. */
  readonly user_rate: number;
  readonly user_rate_minutes: number;
}

/** One message as the rules see it; `room` is always the parent channel. */
export interface Incoming {
  readonly id: string;
  readonly room: string;
  readonly thread: string | null;
  readonly sender: string;
  readonly roles: readonly string[];
  readonly text: string;
  readonly dm: boolean;
  readonly mentioned: boolean;
  readonly replied: boolean;
  readonly other_mention: boolean;
  /** Written by another bot, or by a webhook, never both. */
  readonly bot: boolean;
  readonly webhook: boolean;
  /** A later edit of a message. */
  readonly edited: boolean;
}

/**
 * How a connection is doing. `disconnected` and `error` try again, but after
 * an `error` the platform refused something; a connection that is on yet
 * `disabled` lost the device it runs under.
 */
export type Status =
  "connecting" | "connected" | "disconnected" | "disabled" | "error";

export interface Connection {
  readonly id: string;
  /** Rises with every change; a change of an older one is refused. */
  readonly revision: number;
  /** The device whose access the connection runs under. */
  readonly sponsor: number;
  /** The platform's own ID of the bot; empty for webhooks. */
  readonly identity: string;
  readonly config: ChannelConfig;
  readonly status: Status;
}

export interface Channels {
  /** The engine has the key it seals credentials with. */
  readonly enabled: boolean;
  readonly connections: readonly Connection[];
}

/**
 * What a connection signs in with. `token` is a bot token, an incoming
 * hook's signing secret, or an outgoing webhook's address.
 */
export interface Secrets {
  readonly token: string;
  /** Slack only: the app-level token of Socket Mode. */
  readonly app_token: string;
}

/** The most messages a limit may allow, and the longest time it may span. */
export const MAX_RATE = 1000;
export const MAX_RATE_MINUTES = 1440;
/** Longest wait for a read, and for a change the platform is asked about. */
const READ_MS = 20_000;
const WRITE_MS = 60_000;

const CONNECTION_ID = /^[0-9a-f]{32}$/u;

/** What the engine would do with a message. */
export interface Decision {
  readonly action: "ignore" | "store" | "respond";
  readonly reason: string;
  /** The thread an answer goes to; null is the channel itself. */
  readonly thread: string | null;
}

/** The engine's own defaults, also for what an older config leaves out. */
export function defaultRules(): Rules {
  return {
    receive_only: true,
    dm: false,
    mention: true,
    replied: false,
    all: false,
    keywords: [],
    match_mode: "contains",
    case_sensitive: false,
    reply: "same",
    threads: "mention",
    channel_follow: 0,
    thread_follow: 1800,
    initiator_only: false,
    ignore_others: true,
    broadcast: false,
    typing: true,
    processing: "",
    completed: "",
    failed: "",
    context: 10,
    retention: 0,
    read_bots: false,
    read_webhooks: false,
    read_edits: false,
    live_updates: false,
    answer_bots: false,
    platform_history: false,
    app_tools: false,
    memory: false,
    user_profile: false,
    memory_scope: "listed",
    memory_users: [],
    memory_in_rooms: false,
  };
}

function oneOf<T extends string>(
  value: Json | undefined,
  allowed: readonly T[],
): T {
  const found = allowed.find((option) => option === value);
  if (found === undefined) throw invalid();
  return found;
}

function whole(value: Json | undefined, max = Number.MAX_SAFE_INTEGER): number {
  if (typeof value !== "bigint" || value < 0n || value > BigInt(max)) {
    throw invalid();
  }
  return Number(value);
}

/** The minutes a limit spans; an engine from before them counts by one. */
function minutes(value: Json = 1n): number {
  const count = whole(value, MAX_RATE_MINUTES);
  if (count === 0) throw invalid();
  return count;
}

function texts(value: Json | undefined): string[] {
  return list(value ?? false).map((entry) => text(entry));
}

function rules(value: Json | undefined): Rules {
  const fields = record(value ?? false);
  const { memory_scope: scope = "listed", memory_users: memoryUsers = [] } =
    fields;
  return {
    receive_only: flag(fields["receive_only"]),
    dm: flag(fields["dm"]),
    mention: flag(fields["mention"]),
    replied: flag(fields["replied"]),
    all: flag(fields["all"]),
    keywords: texts(fields["keywords"]),
    match_mode: oneOf(fields["match_mode"], [
      "contains",
      "starts",
      "exact",
      "regex",
    ]),
    case_sensitive: flag(fields["case_sensitive"]),
    reply: oneOf(fields["reply"], ["same", "thread", "channel"]),
    threads: oneOf(fields["threads"], [
      "mention",
      "after_mention",
      "after_reply",
      "all",
      "never",
    ]),
    channel_follow: whole(fields["channel_follow"]),
    thread_follow: whole(fields["thread_follow"]),
    initiator_only: flag(fields["initiator_only"]),
    ignore_others: flag(fields["ignore_others"]),
    broadcast: flag(fields["broadcast"]),
    typing: flag(fields["typing"]),
    processing: text(fields["processing"]),
    completed: text(fields["completed"]),
    failed: text(fields["failed"]),
    context: whole(fields["context"], MAX_CONTEXT),
    retention: whole(fields["retention"]),
    // An engine from before these does none of them.
    read_bots: flag(fields["read_bots"] ?? false),
    read_webhooks: flag(fields["read_webhooks"] ?? false),
    read_edits: flag(fields["read_edits"] ?? false),
    live_updates: flag(fields["live_updates"] ?? false),
    answer_bots: flag(fields["answer_bots"] ?? false),
    platform_history: flag(fields["platform_history"] ?? false),
    app_tools: flag(fields["app_tools"] ?? false),
    memory: flag(fields["memory"] ?? false),
    user_profile: flag(fields["user_profile"] ?? false),
    memory_scope: oneOf(scope, ["selected", "all", "listed"]),
    memory_users: texts(memoryUsers),
    memory_in_rooms: flag(fields["memory_in_rooms"] ?? false),
  };
}

function config(value: Json | undefined): ChannelConfig {
  const fields = record(value ?? false);
  // Only a missing list is empty: a malformed one would let people in.
  const {
    blocked_rooms: blockedRooms = [],
    blocked_users: blockedUsers = [],
    blocked_roles: blockedRoles = [],
    user_rate: userRate = 0n,
  } = fields;
  return {
    name: text(fields["name"]),
    provider: oneOf(fields["provider"], [
      "discord",
      "slack",
      "incoming",
      "outgoing",
    ]),
    owner: id(fields["owner"]),
    enabled: flag(fields["enabled"]),
    all_rooms: flag(fields["all_rooms"] ?? false),
    rooms: texts(fields["rooms"]),
    blocked_rooms: texts(blockedRooms),
    all_users: flag(fields["all_users"] ?? false),
    users: texts(fields["users"]),
    roles: texts(fields["roles"]),
    blocked_users: texts(blockedUsers),
    blocked_roles: texts(blockedRoles),
    grants: list(fields["grants"] ?? false, MAX_BOTS).map((entry) => {
      const grant = record(entry);
      return {
        bot: id(grant["bot"]),
        send: flag(grant["send"]),
        react: flag(grant["react"]),
        history: flag(grant["history"] ?? false),
      };
    }),
    ...(fields["permissions"] === undefined
      ? {}
      : {
          permissions: Object.fromEntries(
            Object.entries(record(fields["permissions"])).map(
              ([bot, nodes]) => [
                bot,
                Object.fromEntries(
                  Object.entries(record(nodes)).map(([node, allowed]) => [
                    node,
                    flag(allowed),
                  ]),
                ),
              ],
            ),
          ),
        }),
    rules: rules(fields["rules"]),
    overrides: Object.fromEntries(
      Object.entries(record(fields["overrides"] ?? false)).map(
        ([room, entry]) => [room, rules(entry)],
      ),
    ),
    instructions: text(fields["instructions"]),
    rate: whole(fields["rate"], MAX_RATE),
    rate_minutes: minutes(fields["rate_minutes"]),
    user_rate: whole(userRate, MAX_RATE),
    user_rate_minutes: minutes(fields["user_rate_minutes"]),
  };
}

function configBody(value: ChannelConfig): Body {
  const { permissions, ...body } = value;
  return {
    ...body,
    grants: value.grants.map((grant) => ({ ...grant })),
    ...(permissions === undefined || Object.keys(permissions).length === 0
      ? {}
      : { permissions }),
    rules: { ...value.rules },
    overrides: Object.fromEntries(
      Object.entries(value.overrides).map(([room, entry]) => [
        room,
        { ...entry },
      ]),
    ),
  };
}

function overview(value: Json): Channels {
  const fields = record(value);
  return {
    enabled: flag(fields["enabled"]),
    connections: list(fields["connections"] ?? false).map((entry) => {
      const item = record(entry);
      const connectionId = text(item["id"]);
      if (!CONNECTION_ID.test(connectionId)) throw invalid();
      return {
        id: connectionId,
        revision: whole(item["revision"]),
        sponsor: id(item["sponsor"]),
        identity: text(item["identity"]),
        config: config(item["config"]),
        status: oneOf(item["status"], [
          "connecting",
          "connected",
          "disconnected",
          "disabled",
          "error",
        ]),
      };
    }),
  };
}

function post(
  key: string,
  body: Readonly<Record<string, Body>>,
): Promise<Json> {
  return request(RpcMethod.CHANNELS_CHANGE, key, body, undefined, WRITE_MS);
}

/** `GET /api/channels`: every connection and how it is doing. */
export async function getChannels(key: string): Promise<Channels> {
  return overview(
    await request(RpcMethod.CHANNELS_GET, key, undefined, undefined, READ_MS),
  );
}

/** Checks the credentials with the platform, then stores a connection. */
export async function addChannel(
  key: string,
  value: ChannelConfig,
  secrets: Secrets,
): Promise<Channels> {
  return overview(
    await post(key, {
      op: "save",
      config: configBody(value),
      secrets: { ...secrets },
    }),
  );
}

/**
 * Replaces a connection's config, and its credentials when given; they must
 * belong to the same bot. `revision` is the one the change was made on.
 */
export async function saveChannel(
  key: string,
  connectionId: string,
  revision: number,
  value: ChannelConfig,
  secrets: Secrets | null,
): Promise<Channels> {
  return overview(
    await post(key, {
      op: "save",
      id: connectionId,
      revision,
      config: configBody(value),
      ...(secrets === null ? {} : { secrets: { ...secrets } }),
    }),
  );
}

/** Stops a connection and forgets its credentials. */
export async function removeChannel(
  key: string,
  connectionId: string,
  revision: number,
): Promise<Channels> {
  return overview(
    await post(key, { op: "remove", id: connectionId, revision }),
  );
}

/** What the saved rules do with a made-up message; nothing is sent. */
export async function testChannel(
  key: string,
  connectionId: string,
  revision: number,
  message: Incoming,
): Promise<Decision> {
  const fields = record(
    await post(key, {
      op: "test",
      id: connectionId,
      revision,
      message: { ...message },
    }),
  );
  const thread = fields["thread"];
  return {
    action: oneOf(fields["action"], ["ignore", "store", "respond"]),
    reason: text(fields["reason"]),
    thread: thread === null ? null : text(thread),
  };
}

/** Every provider, in the order they are offered. */
export const KINDS: readonly Provider[] = [
  "discord",
  "slack",
  "incoming",
  "outgoing",
];

const PROVIDER_NAMES: Readonly<Record<Provider, PlainKey>> = {
  discord: "channels.provider.discord",
  slack: "channels.provider.slack",
  incoming: "channels.provider.incoming",
  outgoing: "channels.provider.outgoing",
};

export function providerName(provider: Provider): string {
  return t(PROVIDER_NAMES[provider]);
}

/** Whether the connection is a platform bot people talk to. */
export function isChat(provider: Provider): provider is "discord" | "slack" {
  return provider === "discord" || provider === "slack";
}

/** Whether another connection of the provider has this name; case is ignored. */
function nameTaken(
  connections: readonly Connection[],
  provider: Provider,
  name: string,
  exceptId: string | null,
): boolean {
  const lower = name.toLowerCase();
  return connections.some(
    (entry) =>
      entry.id !== exceptId &&
      entry.config.provider === provider &&
      entry.config.name.toLowerCase() === lower,
  );
}

/** Why a (trimmed) name cannot be given to a connection, or null when it can. */
export function connectionNameProblem(
  connections: readonly Connection[],
  provider: Provider,
  name: string,
  exceptId: string | null,
): PlainKey | null {
  return (
    nameProblemKey(name) ??
    (nameTaken(connections, provider, name, exceptId)
      ? "channels.name.taken"
      : null)
  );
}

/** The most connections the engine stores. */
export const MAX_CONNECTIONS = 32;
/** The most entries of each ID list. */
export const MAX_IDS = 128;
/** The longest directions, in UTF-8 bytes. */
export const MAX_INSTRUCTIONS_BYTES = 8 * 1024;

/** Whose IDs a list holds. */
export type IdKind = "rooms" | "users" | "roles";

/** What each kind of ID looks like. */
const IDS: Readonly<
  Record<"discord" | "slack", Readonly<Record<IdKind, RegExp>>>
> = {
  discord: {
    rooms: /^[1-9]\d{14,19}$/u,
    users: /^[1-9]\d{14,19}$/u,
    roles: /^[1-9]\d{14,19}$/u,
  },
  slack: {
    rooms: /^[CG][A-Z0-9]{8,23}$/u,
    // `B` is a bot that posts without a user ID.
    users: /^[UWB][A-Z0-9]{8,23}$/u,
    roles: /^$/u,
  },
};

/** A pasted mention: `<#C1|general>`, `<@123>`, `<@&123>`. */
const MENTION = /^<(?:#|@[!&]?)([A-Z0-9]+)(?:\|[^>]*)?>$/u;

/**
 * The IDs in pasted text, separated by spaces, commas, or lines, with the
 * mentions the platforms copy unwrapped; and what is not an ID of the kind.
 */
export function readIds(
  provider: "discord" | "slack",
  kind: IdKind,
  pasted: string,
): { readonly ids: readonly string[]; readonly bad: string | null } {
  const ids = pasted
    .split(/[\s,;]+(?![^<]*>)/u)
    .filter((entry) => entry !== "")
    .map((entry) => MENTION.exec(entry)?.[1] ?? entry);
  return {
    ids: [...new Set(ids)],
    bad: ids.find((entry) => !IDS[provider][kind].test(entry)) ?? null,
  };
}

export interface SecretsProblem {
  readonly field: keyof Secrets;
  readonly reason: PlainKey;
}

/** Why credentials cannot be sent, by field, or null when their shape can. */
export function secretsProblem(
  provider: Provider,
  secrets: Secrets,
): SecretsProblem | null {
  const { token, app_token: appToken } = secrets;
  const wrong = (reason: PlainKey) => ({ field: "token" as const, reason });
  switch (provider) {
    case "discord":
      if (token === "") return wrong("channels.secret.token.missing");
      return /^[\x21-\x7e]+$/u.test(token)
        ? null
        : wrong("channels.secret.token.wrong");
    case "slack":
      if (!/^xoxb-[\x21-\x7e]+$/u.test(token)) {
        return wrong("channels.secret.token.slack");
      }
      return /^xapp-[\x21-\x7e]+$/u.test(appToken)
        ? null
        : {
            field: "app_token",
            reason: "channels.secret.appToken.wrong",
          };
    case "incoming":
      return /^[\x21-\x7e]{32,256}$/u.test(token)
        ? null
        : wrong("channels.secret.signing.wrong");
    case "outgoing": {
      if (token.length > 1024) return wrong("channels.secret.address.long");
      let url: URL;
      try {
        url = new URL(token);
      } catch {
        return wrong("channels.secret.address.missing");
      }
      if (url.protocol !== "https:")
        return wrong("channels.secret.address.insecure");
      return url.username === "" && url.password === "" && url.hash === ""
        ? null
        : wrong("channels.secret.address.extra");
    }
  }
}

/** Whether messages of the channel `room` are taken, as the engine decides. */
export function allowsRoom(
  value: Pick<ChannelConfig, "all_rooms" | "rooms" | "blocked_rooms">,
  room: string,
): boolean {
  return value.all_rooms
    ? !value.blocked_rooms.includes(room)
    : value.rooms.includes(room);
}

/**
 * `value` with other channels, and without the rules of those no longer
 * taken: the engine refuses them.
 */
export function withRooms(
  value: ChannelConfig,
  change: Partial<Pick<ChannelConfig, "all_rooms" | "rooms" | "blocked_rooms">>,
): ChannelConfig {
  const next = { ...value, ...change };
  return {
    ...next,
    overrides: Object.fromEntries(
      Object.entries(next.overrides).filter(([room]) => allowsRoom(next, room)),
    ),
  };
}

/** A connection that is on, but open to no one and no channel yet. */
export function closedConfig(
  provider: Provider,
  name: string,
  owner: number,
): ChannelConfig {
  return {
    name,
    provider,
    owner,
    enabled: true,
    all_rooms: false,
    rooms: [],
    blocked_rooms: [],
    all_users: false,
    users: [],
    roles: [],
    blocked_users: [],
    blocked_roles: [],
    grants: [],
    // A webhook has no one to show the bot typing to.
    rules: { ...defaultRules(), typing: isChat(provider) },
    overrides: {},
    instructions: "",
    rate: 0,
    rate_minutes: 1,
    user_rate: 0,
    user_rate_minutes: 1,
  };
}

/**
 * What a connection added here starts with. A Discord or Slack bot answers
 * everyone who mentions, replies to, or writes to it, in every channel it can
 * see. All allowed people may use app tools, memory, and profile in direct
 * messages and channels, and context uses the maximum message count and
 * retention. Answers may look up older messages on the platform, and that bot
 * may do so, send, and react by itself; no other bot may do anything. Nothing
 * is limited. A stored config is never opened up like this.
 */
export function newConfig(
  provider: Provider,
  name: string,
  owner: number,
): ChannelConfig {
  const closed = closedConfig(provider, name, owner);
  if (!isChat(provider)) return closed;
  return {
    ...closed,
    all_rooms: true,
    all_users: true,
    grants: [{ bot: owner, send: true, react: true, history: true }],
    rules: {
      ...closed.rules,
      receive_only: false,
      dm: true,
      replied: true,
      reply: provider === "slack" ? "thread" : "same",
      threads: "after_mention",
      thread_follow: 3600,
      ...OPEN_ANSWER_DEFAULTS,
    },
  };
}

/**
 * `value` answered by another bot. Consent to look up older messages never
 * carries over to the next, as the engine enforces, too. Whether and for whom
 * answers use memory, then the next bot's own, and the profile stays, and so
 * does what bots may do by themselves; a next bot of Discord or Slack without
 * any grant may send and react.
 */
export function withOwner(value: ChannelConfig, owner: number): ChannelConfig {
  const { grants, provider } = value;
  return {
    ...value,
    owner,
    grants:
      isChat(provider) && !grants.some(({ bot }) => bot === owner)
        ? [...grants, { ...noGrant(owner), send: true, react: true }]
        : grants,
    rules: { ...value.rules, platform_history: false },
    overrides: Object.fromEntries(
      Object.entries(value.overrides).map(([room, entry]) => [
        room,
        { ...entry, platform_history: false },
      ]),
    ),
  };
}
