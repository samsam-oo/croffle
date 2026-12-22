/**
 * Channel routes of the engine's JSON API (`/api/channels`): the Discord and
 * Slack bots, incoming hooks, and outgoing webhooks an owner connected, who
 * may use each one, and how its messages are answered. Same request rules as
 * the rest of the app (connection/http.ts). A token or signing secret only
 * ever travels to the engine; no reply carries one, and nothing here is kept
 * in the browser. Field names are the engine's own, so a config is sent back
 * exactly as it was read.
 */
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
import { MAX_BOTS, nameProblem } from "./mcp";

export { RequestError, nameProblem };

export type Provider = "discord" | "slack" | "incoming" | "outgoing";
/** How `keywords` are looked for in a message. */
export type MatchMode = "contains" | "starts" | "exact" | "regex";
/** Where an answer goes: where it was asked, a new thread, or the channel. */
export type ReplyPlace = "same" | "thread" | "channel";
/** What in a thread is answered without a new trigger. */
export type ThreadMode =
  "mention" | "after_mention" | "after_reply" | "all" | "never";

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
   * Discord and Slack: answers to people allowed by their own ID may use the
   * answering bot's memory, and the user's profile, only to read.
   */
  readonly memory: boolean;
  readonly user_profile: boolean;
}

/** The most earlier messages given to the bot. */
export const MAX_CONTEXT = 40;

/** What one bot may do on a connection by itself. */
export interface Grant {
  readonly bot: number;
  readonly send: boolean;
  readonly react: boolean;
  readonly read: boolean;
}

/** The grant that allows a bot nothing. */
export function noGrant(bot: number): Grant {
  return { bot, send: false, react: false, read: false };
}

export interface ChannelConfig {
  readonly name: string;
  readonly provider: Provider;
  /** The bot that answers. */
  readonly owner: number;
  readonly enabled: boolean;
  /** Channel IDs messages are taken from and sent to; empty is none. */
  readonly rooms: readonly string[];
  readonly users: readonly string[];
  /** Discord only; a message needs an allowed user or an allowed role. */
  readonly roles: readonly string[];
  readonly grants: readonly Grant[];
  readonly rules: Rules;
  /** Rules that replace `rules` whole in one channel, by its ID. */
  readonly overrides: Readonly<Record<string, Rules>>;
  /** The owner's own directions for answers and for a hook's events. */
  readonly instructions: string;
  /** The most messages handled per minute, 1 to `MAX_RATE`. */
  readonly rate: number;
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

/** The most messages a connection may be set to handle per minute. */
export const MAX_RATE = 120;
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

/** The engine's own defaults. */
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
    memory: false,
    user_profile: false,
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

function texts(value: Json | undefined): string[] {
  return list(value ?? false).map((entry) => text(entry));
}

function rules(value: Json | undefined): Rules {
  const fields = record(value ?? false);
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
    // An engine from before these never shares either.
    memory: flag(fields["memory"] ?? false),
    user_profile: flag(fields["user_profile"] ?? false),
  };
}

function config(value: Json | undefined): ChannelConfig {
  const fields = record(value ?? false);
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
    rooms: texts(fields["rooms"]),
    users: texts(fields["users"]),
    roles: texts(fields["roles"]),
    grants: list(fields["grants"] ?? false, MAX_BOTS).map((entry) => {
      const grant = record(entry);
      return {
        bot: id(grant["bot"]),
        send: flag(grant["send"]),
        react: flag(grant["react"]),
        read: flag(grant["read"]),
      };
    }),
    rules: rules(fields["rules"]),
    overrides: Object.fromEntries(
      Object.entries(record(fields["overrides"] ?? false)).map(
        ([room, entry]) => [room, rules(entry)],
      ),
    ),
    instructions: text(fields["instructions"]),
    rate: whole(fields["rate"], MAX_RATE),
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

function configBody(value: ChannelConfig): Body {
  return {
    ...value,
    grants: value.grants.map((grant) => ({ ...grant })),
    rules: { ...value.rules },
    overrides: Object.fromEntries(
      Object.entries(value.overrides).map(([room, entry]) => [
        room,
        { ...entry },
      ]),
    ),
  };
}

function post(
  key: string,
  body: Readonly<Record<string, Body>>,
): Promise<Json> {
  return request("POST", "/api/channels", key, body, undefined, WRITE_MS);
}

/** `GET /api/channels`: every connection and how it is doing. */
export async function getChannels(key: string): Promise<Channels> {
  return overview(
    await request("GET", "/api/channels", key, undefined, undefined, READ_MS),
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

export const PROVIDERS: Readonly<Record<Provider, string>> = {
  discord: "Discord",
  slack: "Slack",
  incoming: "Incoming webhook",
  outgoing: "Outgoing webhook",
};

/** Whether the connection is a platform bot people talk to. */
export function isChat(provider: Provider): provider is "discord" | "slack" {
  return provider === "discord" || provider === "slack";
}

/** Whether another connection of the provider has this name; case is ignored. */
export function nameTaken(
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
    users: /^[UW][A-Z0-9]{8,23}$/u,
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
  readonly text: string;
}

/** Why credentials cannot be sent, by field, or null when their shape can. */
export function secretsProblem(
  provider: Provider,
  secrets: Secrets,
): SecretsProblem | null {
  const { token, app_token: appToken } = secrets;
  const wrong = (text: string) => ({ field: "token" as const, text });
  switch (provider) {
    case "discord":
      if (token === "") return wrong("Paste the bot token.");
      return /^[\x21-\x7e]+$/u.test(token)
        ? null
        : wrong("This does not look like a bot token. Copy it again.");
    case "slack":
      if (!/^xoxb-[\x21-\x7e]+$/u.test(token)) {
        return wrong("Paste the bot token, which starts with xoxb-.");
      }
      return /^xapp-[\x21-\x7e]+$/u.test(appToken)
        ? null
        : {
            field: "app_token",
            text: "Paste the app-level token, which starts with xapp-.",
          };
    case "incoming":
      return /^[\x21-\x7e]{32,256}$/u.test(token)
        ? null
        : wrong("Use 32 to 256 characters without spaces.");
    case "outgoing": {
      if (token.length > 1024) return wrong("Use at most 1024 characters.");
      let url: URL;
      try {
        url = new URL(token);
      } catch {
        return wrong("Paste the full https:// address.");
      }
      if (url.protocol !== "https:") return wrong("Use an https:// address.");
      return url.username === "" && url.password === "" && url.hash === ""
        ? null
        : wrong("Leave out any user name, password, or fragment (#…).");
    }
  }
}

/** A new connection: on, but open to no one and no channel yet. */
export function newConfig(
  provider: Provider,
  name: string,
  owner: number,
): ChannelConfig {
  return {
    name,
    provider,
    owner,
    enabled: true,
    rooms: [],
    users: [],
    roles: [],
    grants: [],
    // A webhook has no one to show the bot typing to.
    rules: { ...defaultRules(), typing: isChat(provider) },
    overrides: {},
    instructions: "",
    rate: 20,
  };
}

/**
 * `value` answered by another bot. Consent to use one bot's memory and the
 * profile never carries over to the next, as the engine enforces, too; what
 * bots may do by themselves stays.
 */
export function withOwner(value: ChannelConfig, owner: number): ChannelConfig {
  const unshared = (entry: Rules): Rules => ({
    ...entry,
    memory: false,
    user_profile: false,
  });
  return {
    ...value,
    owner,
    rules: unshared(value.rules),
    overrides: Object.fromEntries(
      Object.entries(value.overrides).map(([room, entry]) => [
        room,
        unshared(entry),
      ]),
    ),
  };
}
