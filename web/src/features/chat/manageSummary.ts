/**
 * One of the AI's `/manage` requests in words, for a decision without
 * reading its JSON. Whatever these words leave out is named, so no setting
 * goes unnoticed; the exact request is there beside them.
 */
import { t, type PlainKey } from "../../i18n";
import { approvalLabel } from "../ai/approvalPolicy";
import type { Engine } from "../connection";
import type { Json } from "../connection/http";
import { botLabels, displayLabels, shownTitle } from "../labels";
import { nodeLabel } from "../screen/nodeLabel";
import { SCOPES } from "../screen/scopes";
import {
  closedConfig,
  defaultRules,
  isChat,
  KINDS,
  newConfig,
  providerName,
} from "../settings/channels";
import { scopeLabel } from "../settings/connect";
import { commandText } from "../settings/mcp";
import { deviceName } from "../shell/DevicesList";
import type { ManageRequest } from "./manage";
import { pictureAccount } from "./pictures";

export interface Summary {
  readonly rows: readonly (readonly [name: string, value: string])[];
  /** What it does to this device or to a node that the rows do not name. */
  readonly cautions: readonly string[];
}

type Fields = Readonly<Record<string, Json>>;

/** The longest text shown here; more of it is in the exact request. */
const MAX_TEXT = 200;
/** The most IDs or names named one by one. */
const MAX_LISTED = 5;

type Names = Readonly<Record<string, PlainKey>>;

/**
 * What the known fields are called within a sentence; one missing here goes
 * by its own name.
 */
const NAMES: Names = {
  account_id: "chatManage.field.accountId",
  after: "chatManage.field.after",
  ai: "chatManage.field.ai",
  all: "chatManage.field.all",
  all_rooms: "chatManage.field.allRooms",
  all_users: "chatManage.field.allUsers",
  answer_bots: "chatManage.field.answerBots",
  app: "chatManage.field.app",
  app_tools: "chatManage.field.appTools",
  archived: "chatManage.field.archived",
  attempt: "chatManage.field.attempt",
  before: "chatManage.field.before",
  blocked_roles: "chatManage.field.blockedRoles",
  blocked_rooms: "chatManage.field.blockedRooms",
  blocked_users: "chatManage.field.blockedUsers",
  broadcast: "chatManage.field.broadcast",
  case_sensitive: "chatManage.field.caseSensitive",
  channel_follow: "chatManage.field.channelFollow",
  client_id: "chatManage.field.clientId",
  compact: "chatManage.field.compact",
  completed: "chatManage.field.completed",
  context: "chatManage.field.context",
  corner: "chatManage.field.corner",
  cursor: "chatManage.field.cursor",
  dm: "chatManage.field.dm",
  effort: "chatManage.field.effort",
  enable_chat: "chatManage.field.enableChat",
  enable_knowledge: "chatManage.field.enableKnowledge",
  enabled: "chatManage.field.enabled",
  failed: "chatManage.field.failed",
  fast: "chatManage.field.fast",
  folder_id: "chatManage.field.folderId",
  grant_id: "chatManage.field.grantId",
  hidden: "chatManage.field.hidden",
  id: "chatManage.field.id",
  identity: "chatManage.field.identity",
  ignore_others: "chatManage.field.ignoreOthers",
  initiator_only: "chatManage.field.initiatorOnly",
  instructions: "chatManage.field.instructions",
  keywords: "chatManage.field.keywords",
  kind: "chatManage.field.kind",
  label: "chatManage.field.label",
  live_updates: "chatManage.field.liveUpdates",
  match_mode: "chatManage.field.matchMode",
  memory: "chatManage.field.memory",
  memory_in_rooms: "chatManage.field.memoryInRooms",
  memory_scope: "chatManage.field.memoryScope",
  memory_users: "chatManage.field.memoryUsers",
  mention: "chatManage.field.mention",
  message: "chatManage.field.message",
  model: "chatManage.field.model",
  name: "chatManage.field.name",
  open: "chatManage.field.open",
  org_id: "chatManage.field.orgId",
  page: "chatManage.field.page",
  pinned: "chatManage.field.pinned",
  platform_history: "chatManage.field.platformHistory",
  processing: "chatManage.field.processing",
  profile_id: "chatManage.field.profileId",
  provider: "chatManage.field.provider",
  query: "chatManage.field.query",
  read_bots: "chatManage.field.readBots",
  read_edits: "chatManage.field.readEdits",
  read_webhooks: "chatManage.field.readWebhooks",
  receive_only: "chatManage.field.receiveOnly",
  reconnect_id: "chatManage.field.reconnectId",
  replied: "chatManage.field.replied",
  reply: "chatManage.field.reply",
  retention: "chatManage.field.retention",
  revoke: "chatManage.field.revoke",
  roles: "chatManage.field.roles",
  rooms: "chatManage.field.rooms",
  scope: "chatManage.field.scope",
  search: "chatManage.field.search",
  size: "chatManage.field.size",
  soul: "chatManage.field.soul",
  target_id: "chatManage.field.targetId",
  target_kind: "chatManage.field.targetKind",
  text: "chatManage.field.text",
  theme: "chatManage.field.theme",
  thread_follow: "chatManage.field.threadFollow",
  threads: "chatManage.field.threads",
  title: "chatManage.field.title",
  turn: "chatManage.field.turn",
  typing: "chatManage.field.typing",
  user_id: "chatManage.field.userId",
  user_profile: "chatManage.field.userProfile",
  users: "chatManage.field.users",
  view: "chatManage.field.view",
  width: "chatManage.field.width",
};

/** The choices of the fields that have a few fixed ones. */
const CHOICES: Readonly<Record<string, Names>> = {
  corner: {
    "top-left": "chatManage.choice.corner.topLeft",
    "top-right": "chatManage.choice.corner.topRight",
    "bottom-left": "chatManage.choice.corner.bottomLeft",
    "bottom-right": "chatManage.choice.corner.bottomRight",
  },
  kind: {
    chat: "chatManage.choice.kind.chat",
    folder: "chatManage.choice.kind.folder",
  },
  match_mode: {
    contains: "chatManage.choice.matchMode.contains",
    starts: "chatManage.choice.matchMode.starts",
    exact: "chatManage.choice.matchMode.exact",
    regex: "chatManage.choice.matchMode.regex",
  },
  memory_scope: {
    selected: "chatManage.choice.memoryScope.selected",
    all: "chatManage.choice.memoryScope.all",
    listed: "chatManage.choice.memoryScope.listed",
  },
  reply: {
    same: "chatManage.choice.reply.same",
    thread: "chatManage.choice.reply.thread",
    channel: "chatManage.choice.reply.channel",
  },
  size: {
    small: "chatManage.choice.size.small",
    large: "chatManage.choice.size.large",
  },
  target_kind: {
    chat: "chatManage.choice.kind.chat",
    folder: "chatManage.choice.kind.folder",
  },
  theme: {
    light: "chatManage.choice.theme.light",
    dark: "chatManage.choice.theme.dark",
  },
  threads: {
    mention: "chatManage.choice.threads.mention",
    after_mention: "chatManage.choice.threads.afterMention",
    after_reply: "chatManage.choice.threads.afterReply",
    all: "chatManage.choice.threads.all",
    never: "chatManage.choice.threads.never",
  },
};

/** The fields of a bot's automatic learning, as its settings call them. */
const LEARNING: Names = {
  memory: "chatManage.learning.memory",
  dream: "chatManage.learning.dream",
  dream_hour: "chatManage.learning.dreamHour",
  dream_zone: "chatManage.learning.dreamZone",
  skills: "chatManage.learning.skills",
  skill_steps: "chatManage.learning.skillSteps",
  auto_enable: "chatManage.learning.autoEnable",
};

/** What a bot may do in a channel on its own. */
const GRANTED: Names = {
  send: "chatManage.grant.send",
  react: "chatManage.grant.react",
  history: "chatManage.grant.history",
};

function permissionRules(
  value: Json | undefined,
  botOf: (value: Json | undefined) => string,
): string | null {
  const bots = fieldsOf(value);
  if (bots === null)
    return value === undefined ? null : t("chatManage.rules.invalid");
  const entries = Object.entries(bots).map(([bot, rules]) => {
    const ruleFields = fieldsOf(rules);
    const listedRules =
      ruleFields === null
        ? t("chatManage.rules.invalidValue", { value: inWords(rules) })
        : Object.entries(ruleFields)
            .map(([rule, allowed]) =>
              typeof allowed === "boolean"
                ? t(
                    allowed
                      ? "chatManage.rules.allow"
                      : "chatManage.rules.deny",
                    { rule },
                  )
                : `${rule} = ${inWords(allowed)}`,
            )
            .join(", ");
    return `${botOf(BigInt(/^[0-9]+$/u.test(bot) ? bot : "0"))}: ${listedRules || t("chatManage.rules.noneOfBot")}`;
  });
  return entries.length === 0 ? t("chatManage.rules.none") : entries.join("; ");
}

/** Whom memory and the profile are used for. */
const MEMORY_FOR: Names = {
  all: "chatManage.memory.all",
  listed: "chatManage.memory.listed",
};

/** What a field is called within a sentence. */
function fieldWords(key: string): string {
  return Object.hasOwn(NAMES, key)
    ? known(NAMES, key)
    : key.replace(/_/gu, " ").toLowerCase();
}

/** The same at the start of a line. */
function fieldName(key: string): string {
  const words = Object.hasOwn(NAMES, key)
    ? known(NAMES, key)
    : key.replace(/_/gu, " ").replace(/\bid(s?)$/u, "ID$1");
  return `${words.charAt(0).toUpperCase()}${words.slice(1)}`;
}

function fieldsOf(value: Json | undefined): Fields | null {
  return typeof value === "object" && value !== null && !Array.isArray(value)
    ? value
    : null;
}

function itemsOf(value: Json | undefined): readonly Json[] {
  return Array.isArray(value) ? value : [];
}

/** One plain value in words, or null for one with parts of its own. */
function words(value: Json): string | null {
  switch (typeof value) {
    case "string":
      return value === ""
        ? t("chatManage.value.empty")
        : value.length > MAX_TEXT
          ? t("chatManage.value.cut", { text: value.slice(0, MAX_TEXT) })
          : value;
    case "bigint":
      return value.toString();
    case "boolean":
      return yesNo(value);
    default:
      if (value === null) return t("chatManage.value.none");
      if (!Array.isArray(value)) return null;
      return value.some((item) => typeof item === "object")
        ? null
        : listed(value);
  }
}

function listed(values: readonly Json[]): string {
  if (values.length === 0) return t("chatManage.value.none");
  const items = values
    .slice(0, MAX_LISTED)
    .map((item) => words(item) ?? "…")
    .join(", ");
  const more = values.length - MAX_LISTED;
  return more > 0
    ? t("chatManage.value.more", { items, more: String(more) })
    : items;
}

/** `value` in words, or where to read it. */
function inWords(value: Json): string {
  return words(value) ?? t("chatManage.value.exact");
}

/** The value of the field `key`, with the words for a fixed choice. */
function fieldValue(key: string, value: Json): string {
  const choices = Object.hasOwn(CHOICES, key) ? CHOICES[key] : undefined;
  return choices !== undefined &&
    typeof value === "string" &&
    Object.hasOwn(choices, value)
    ? known(choices, value)
    : inWords(value);
}

function yesNo(value: boolean): string {
  return t(value ? "chatManage.value.yes" : "chatManage.value.no");
}

function onOff(value: boolean): string {
  return t(value ? "chatManage.value.on" : "chatManage.value.off");
}

/** The text for `key`, or the key itself when it is not a known one. */
function known(names: Names, key: string): string {
  const name = Object.hasOwn(names, key) ? names[key] : undefined;
  return name === undefined ? key : t(name);
}

/** This app's own plain values, as the fields of a request arrive. */
function jsonOf(value: object): Fields {
  return JSON.parse(JSON.stringify(value), (_key, item: unknown) =>
    typeof item === "number" ? BigInt(item) : item,
  ) as Fields;
}

/** Whether `value` is what a new connection starts with. */
function same(value: Json, start: unknown): boolean {
  const plain = JSON.stringify(value, (_key, item: unknown) =>
    typeof item === "bigint" ? Number(item) : item,
  );
  return plain === JSON.stringify(start);
}

/** Reads an object field by field and knows which ones nobody read. */
class Reader {
  readonly #fields: Fields;
  readonly #read = new Set<string>();

  constructor(fields: Fields) {
    this.#fields = fields;
  }

  take(key: string): Json | undefined {
    this.#read.add(key);
    return this.#fields[key];
  }

  rest(): (readonly [key: string, value: Json])[] {
    return Object.entries(this.#fields).filter(([key]) => !this.#read.has(key));
  }
}

/**
 * A limit in words. A change may give only one of its parts; the other then
 * stays as it is.
 */
function limitText(rate: Json | undefined, minutes: Json | undefined): string {
  if (rate === 0n) return t("chatManage.limit.none");
  const spoken = (value: Json) => words(value) ?? t("chatManage.value.unknown");
  if (rate === undefined) {
    return minutes === undefined || minutes === 1n
      ? t("chatManage.limit.same.minute")
      : t("chatManage.limit.same.minutes", { minutes: spoken(minutes) });
  }
  const messages = { count: rate === 1n ? 1 : 2, rate: spoken(rate) };
  return minutes === undefined
    ? t("chatManage.limit.sameTime", messages)
    : minutes === 1n
      ? t("chatManage.limit.minute", messages)
      : t("chatManage.limit.minutes", {
          ...messages,
          minutes: spoken(minutes),
        });
}

/** Everyone or every channel but some, or only the listed ones. */
function access(
  reader: Reader,
  kind: "rooms" | "users",
  everything: PlainKey,
): string | null {
  const all = reader.take(`all_${kind}`);
  const chosen = reader.take(kind);
  const blocked = reader.take(`blocked_${kind}`);
  const parts: string[] = [];
  if (all === true) {
    parts.push(t(everything));
  } else if (all === false && itemsOf(chosen).length === 0) {
    parts.push(t("chatManage.value.none"));
  }
  if (itemsOf(chosen).length > 0) {
    parts.push(
      t(
        all === true ? "chatManage.access.unneeded" : "chatManage.access.only",
        { items: listed(itemsOf(chosen)) },
      ),
    );
  } else if (all === undefined && chosen !== undefined) {
    parts.push(t("chatManage.access.noneListed"));
  }
  if (itemsOf(blocked).length > 0) {
    parts.push(
      t(
        all === false
          ? "chatManage.access.blockedIfOpen"
          : "chatManage.access.blocked",
        { items: listed(itemsOf(blocked)) },
      ),
    );
  } else if (all === undefined && blocked !== undefined) {
    parts.push(t("chatManage.access.noneBlocked"));
  }
  return parts.length === 0 ? null : parts.join("; ");
}

/** What a bot answers, for a config that gives every trigger. */
function triggers(rules: Reader): string {
  const answers = [
    [rules.take("all"), "chatManage.answers.all"],
    [rules.take("mention"), "chatManage.answers.mentions"],
    [rules.take("replied"), "chatManage.answers.replies"],
    [rules.take("dm"), "chatManage.answers.dm"],
  ] as const;
  const keywords = itemsOf(rules.take("keywords"));
  const found: string[] = answers
    .filter(([on]) => on === true)
    .map(([, name]) => t(name));
  if (keywords.length > 0) {
    found.push(
      t("chatManage.answers.keywords", { keywords: listed(keywords) }),
    );
  }
  if (rules.take("receive_only") === true) {
    return t("chatManage.answers.onlyReads");
  }
  return found.length === 0 ? t("chatManage.value.nothing") : found.join(", ");
}

/**
 * A channel connection: the whole of a `new` or `replaced` one, or what a
 * `changed` one is given.
 */
function channel(
  sent: Fields,
  kind: "new" | "replaced" | "changed",
  botOf: (value: Json | undefined) => string,
): Summary["rows"] {
  const whole = kind !== "changed";
  const rows: [string, string][] = [];
  const provider = KINDS.find((known) => known === sent["provider"]);
  // What a whole config leaves out, the engine takes as closed and off, but
  // the answering bot of a new platform bot gets every grant.
  const config: Fields =
    whole && provider !== undefined
      ? {
          ...jsonOf({ ...closedConfig(provider, "", 0), enabled: false }),
          ...(kind === "new" && isChat(provider)
            ? {
                grants: [
                  {
                    bot: sent["owner"] ?? null,
                    send: true,
                    react: true,
                    history: true,
                  },
                ],
              }
            : {}),
          ...sent,
          rules: { ...jsonOf(defaultRules()), ...fieldsOf(sent["rules"]) },
        }
      : sent;
  const reader = new Reader(config);
  reader.take("provider");
  const name = reader.take("name");
  const title = [
    provider === undefined ? null : providerName(provider),
    typeof name === "string" ? name : null,
  ].filter((part) => part !== null);
  if (title.length > 0) {
    rows.push([t("chatManage.row.channel"), title.join(" · ")]);
  }
  const owner = reader.take("owner");
  if (owner !== undefined) {
    rows.push([t("chatManage.row.bot"), botOf(owner)]);
  }
  const enabled = reader.take("enabled");
  if (enabled === false || (enabled === true && !whole)) {
    rows.push([t("chatManage.row.status"), onOff(enabled)]);
  }

  // Only people and channels of a platform are let in or kept out.
  const chat = provider === undefined ? null : isChat(provider);
  const given = fieldsOf(reader.take("rules"));
  if (chat !== false) {
    const where = access(reader, "rooms", "chatManage.access.allRooms");
    if (where !== null) rows.push([t("chatManage.row.where"), where]);
    const who = access(reader, "users", "chatManage.access.everyone");
    if (who !== null) rows.push([t("chatManage.row.who"), who]);
    for (const roles of ["roles", "blocked_roles"]) {
      const ids = reader.take(roles);
      if (ids !== undefined && (itemsOf(ids).length > 0 || !whole)) {
        rows.push([fieldName(roles), listed(itemsOf(ids))]);
      }
    }
  }

  const permissions = reader.take("permissions");
  if (permissions !== undefined) {
    rows.push([
      t("chatManage.row.actions"),
      permissionRules(permissions, botOf) ?? t("chatManage.rules.none"),
    ]);
  }

  const grants = reader.take("grants");
  if (grants !== undefined) {
    const allowed = itemsOf(grants).map((entry) => {
      const { bot, ...can } = fieldsOf(entry) ?? {};
      const actions = Object.entries(can)
        .filter(([, on]) => on === true)
        .map(([action]) => known(GRANTED, action));
      return `${botOf(bot)}: ${actions.length === 0 ? t("chatManage.grant.nothing") : actions.join(", ")}`;
    });
    // No bot acts by itself on an incoming webhook.
    if (allowed.length > 0 || !whole || provider !== "incoming") {
      rows.push([
        t("chatManage.row.alone"),
        allowed.length === 0
          ? t("chatManage.value.nothing")
          : allowed.join("; "),
      ]);
    }
  }

  const start =
    whole && provider !== undefined ? newConfig(provider, "", 0) : null;
  const changed: string[] = [];
  if (given !== null) {
    const rules = new Reader(given);
    if (start !== null && chat === true) {
      rows.push([t("chatManage.row.answers"), triggers(rules)]);
      rows.push([
        fieldName("platform_history"),
        yesNo(rules.take("platform_history") === true),
      ]);
      const appTools = rules.take("app_tools");
      if (appTools !== undefined) {
        rows.push([t("chatManage.row.appTools"), onOff(appTools === true)]);
      }
      const memory = rules.take("memory") === true;
      const profile = rules.take("user_profile") === true;
      const scope = rules.take("memory_scope");
      // The people allowed by ID get it wherever they are answered.
      const inRooms =
        rules.take("memory_in_rooms") === true || scope === "listed";
      const users = itemsOf(rules.take("memory_users"));
      let shared = t("chatManage.value.off");
      if (memory || profile) {
        const what = t(
          memory
            ? profile
              ? "chatManage.memory.both"
              : "chatManage.memory.memory"
            : "chatManage.memory.profile",
        );
        const who =
          scope === "selected"
            ? t("chatManage.memory.selected", { people: listed(users) })
            : typeof scope === "string"
              ? known(MEMORY_FOR, scope)
              : t("chatManage.value.unknown");
        shared = t(
          inRooms ? "chatManage.memory.rooms" : "chatManage.memory.dm",
          { what, who },
        );
      }
      rows.push([t("chatManage.row.memory"), shared]);
    }
    for (const [key, value] of rules.rest()) {
      if (start === null) {
        rows.push([fieldName(key), fieldValue(key, value)]);
      } else if (!same(value, start.rules[key as keyof typeof start.rules])) {
        changed.push(fieldWords(key));
      }
    }
  }

  const rooms = Object.keys(fieldsOf(reader.take("overrides")) ?? {});
  if (rooms.length > 0) {
    rows.push([t("chatManage.row.ownRules"), listed(rooms)]);
  }
  const directions = reader.take("instructions");
  if (directions !== undefined && (directions !== "" || !whole)) {
    rows.push([fieldName("instructions"), inWords(directions)]);
  }
  for (const [name, key] of [
    ["chatManage.row.limitTotal", "rate"],
    ["chatManage.row.limitPerson", "user_rate"],
  ] as const) {
    const rate = reader.take(key);
    const minutes = reader.take(`${key}_minutes`);
    if (rate === undefined && minutes === undefined) continue;
    // No limit is where a whole config starts: the rest says so.
    if (whole && rate === 0n) continue;
    rows.push([t(name), limitText(rate, minutes)]);
  }
  for (const [key, value] of reader.rest()) {
    if (start === null) {
      rows.push([fieldName(key), fieldValue(key, value)]);
    } else if (!same(value, start[key as keyof typeof start])) {
      changed.push(fieldWords(key));
    }
  }
  if (start !== null) {
    rows.push([
      t("chatManage.row.rest"),
      changed.length === 0
        ? t("chatManage.rest.defaults")
        : t("chatManage.rest.changed", { fields: changed.join(", ") }),
    ]);
  }
  return rows;
}

/** What a request is about, with the names the user knows. */
export function manageSummary(
  { op, id, body = {} }: ManageRequest,
  {
    bots,
    nodes,
    devices,
    deviceId,
    tree,
    accounts = new Map(),
  }: Pick<Engine, "bots" | "nodes" | "devices" | "deviceId" | "tree"> & {
    /** What each AI account is called, by its ID, where that is known. */
    readonly accounts?: ReadonlyMap<number, string>;
  },
): Summary {
  const labels = botLabels(bots);
  const botOf = (value: Json | undefined) =>
    typeof value === "bigint"
      ? (labels.get(Number(value)) ??
        t("chatManage.unknown.botId", { id: value.toString() }))
      : t("chatManage.unknown.bot");
  const nodeOf = (value: Json) =>
    displayLabels(nodes, nodeLabel).get(Number(value)) ??
    t("chatManage.unknown.node", { id: words(value) ?? "" });

  const rows: (readonly [string, string])[] = [];
  const cautions: string[] = [];
  const reader = new Reader(body);
  // The title says what it does; the revision only guards against a clash.
  const kind = reader.take(op === "login" ? "action" : "op");
  const revision = reader.take("revision");

  if (op === "revoke_device" && id !== undefined) {
    rows.push([
      t("chatManage.row.device"),
      displayLabels(devices, deviceName).get(id) ??
        t("chatManage.unknown.device", { id: String(id) }),
    ]);
    if (BigInt(id) === deviceId) {
      cautions.push(t("chatManage.caution.thisDevice"));
    }
    const linked = devices.find((device) => device.linked_device_id === id);
    if (linked !== undefined) {
      const name = displayLabels(devices, deviceName).get(linked.id);
      cautions.push(
        t("chatManage.caution.linkedNode", {
          name: name ?? deviceName(linked),
        }),
      );
    }
  } else if (id !== undefined) {
    rows.push([t("chatManage.row.node"), nodeOf(BigInt(id))]);
  }

  const config = fieldsOf(reader.take("config"));
  if (config !== null) {
    const added = (body["id"] ?? null) === null && (revision ?? null) === null;
    const saved = added ? "new" : "replaced";
    rows.push(...channel(config, kind === "save" ? saved : "changed", botOf));
  }

  for (const [key, value] of reader.rest()) {
    switch (key) {
      case "bot_id":
        rows.push([t("chatManage.row.bot"), botOf(value)]);
        break;
      case "bot_ids":
      case "members":
        rows.push([
          t("chatManage.row.bots"),
          value === null
            ? t("chatManage.bots.all")
            : itemsOf(value).length === 0
              ? t("chatManage.bots.none")
              : itemsOf(value).map(botOf).join(", "),
        ]);
        break;
      case "node_id":
        rows.push([
          t("chatManage.row.node"),
          value === null ? t("chatManage.value.none") : nodeOf(value),
        ]);
        break;
      case "session_id":
      case "chat_id": {
        const chat = tree?.chats.find((room) => room.id === Number(value));
        rows.push([
          t("chatManage.row.chat"),
          chat === undefined
            ? t("chatManage.unknown.chat", { id: words(value) ?? "" })
            : shownTitle(chat.title),
        ]);
        break;
      }
      case "url":
        rows.push([t("chatManage.row.address"), inWords(value)]);
        break;
      case "stdio": {
        const { command, args } = fieldsOf(value) ?? {};
        rows.push([
          t("chatManage.row.command"),
          commandText({
            command: typeof command === "string" ? command : "",
            args: itemsOf(args).map((arg) => words(arg) ?? ""),
          }),
        ]);
        break;
      }
      case "scopes":
        rows.push([
          t("chatManage.row.allows"),
          typeof value === "bigint"
            ? SCOPES.filter(({ bit }) => (Number(value) & bit) !== 0)
                .map(({ label }) => label)
                .join(", ") || t("chatManage.value.nothing")
            : itemsOf(value)
                .map((scope) =>
                  typeof scope === "string"
                    ? scopeLabel(scope)
                    : t("chatManage.unknown.scope"),
                )
                .join("; ") || t("chatManage.value.nothing"),
        ]);
        break;
      case "approvals": {
        const policy: Fields = fieldsOf(value) ?? {};
        const modes = Object.entries(policy);
        for (const [name, mode] of [
          ["chatManage.row.runsAlone", "auto"],
          ["chatManage.row.asksFirst", "manual"],
        ] as const) {
          const kinds = modes
            .filter(([, set]) => set === mode)
            .map(([action]) => approvalLabel(action));
          if (kinds.length > 0) rows.push([t(name), kinds.join(", ")]);
        }
        break;
      }
      case "learning":
        for (const [name, set] of Object.entries(fieldsOf(value) ?? {})) {
          rows.push([known(LEARNING, name), inWords(set)]);
        }
        break;
      case "images": {
        const { mode, accounts: chosen } = fieldsOf(value) ?? {};
        rows.push([
          t("chat.manage.pictures"),
          mode === "auto"
            ? t("chat.manage.pictures.auto")
            : mode === "off"
              ? t("chat.manage.pictures.off")
              : itemsOf(chosen).length > 0
                ? itemsOf(chosen)
                    .map((account) => pictureAccount(Number(account), accounts))
                    .join(t("chat.manage.pictures.then"))
                : t("chatManage.value.exact"),
        ]);
        break;
      }
      case "steps":
        rows.push([
          t("chatManage.row.models"),
          itemsOf(value)
            .map((step) => {
              const { model, account_id: account } = fieldsOf(step) ?? {};
              const name =
                typeof model === "string" && model !== ""
                  ? model
                  : t("chatManage.models.auto");
              return typeof account === "bigint"
                ? t("chatManage.models.of", {
                    model: name,
                    id: account.toString(),
                  })
                : name;
            })
            .join(t("chatManage.models.then")),
        ]);
        break;
      default:
        rows.push([fieldName(key), fieldValue(key, value)]);
    }
  }
  if (
    op === "change_mcp" &&
    (kind === "add" || kind === "update") &&
    body["node_id"] === undefined
  ) {
    rows.push([t("chatManage.row.caller"), t("chatManage.caller.engine")]);
  }
  return { rows, cautions };
}
