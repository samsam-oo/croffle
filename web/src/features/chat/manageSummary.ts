/**
 * One of the AI's `/manage` requests in words, for a decision without
 * reading its JSON. Whatever these words leave out is named, so no setting
 * goes unnoticed; the exact request is there beside them.
 */
import { t } from "../../i18n";
import { APPROVAL_LABELS } from "../ai/approvalPolicy";
import type { Engine } from "../connection";
import type { Json } from "../connection/http";
import { botLabels, displayLabels } from "../labels";
import { nodeLabel } from "../screen/nodeLabel";
import { SCOPES } from "../screen/scopes";
import {
  closedConfig,
  defaultRules,
  isChat,
  newConfig,
  PROVIDERS,
  type Provider,
} from "../settings/channels";
import { scopeLabels } from "../settings/connect";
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

/** What the fields are called where their own name says too little. */
const NAMES: Readonly<Record<string, string>> = {
  account_id: "AI account ID",
  all: "Answers every message",
  answer_bots: "Answers other bots",
  app_tools: "Uses app tools",
  dm: "Answers direct messages",
  effort: "Effort",
  fast: "Fast mode",
  id: "ID",
  instructions: "Directions",
  keywords: "Answers keywords",
  memory: "Uses bot memory",
  memory_in_rooms: "Memory in channels",
  memory_scope: "Memory for",
  mention: "Answers mentions",
  platform_history: "Reads platform history",
  receive_only: "Only reads",
  replied: "Answers replies",
  soul: "Personality",
  user_profile: "Uses your profile",
};

/** The fields of a bot's automatic learning, as its settings call them. */
const LEARNING: Readonly<Record<string, string>> = {
  memory: "Learn memories",
  dream: "Dream",
  dream_hour: "Dream hour",
  dream_zone: "Dream time zone",
  skills: "Learn skills",
  skill_steps: "Tool steps before a skill review",
  auto_enable: "Turn on new skills",
};

/** What a bot may do in a channel on its own, where the key says too little. */
const GRANTED: Readonly<Record<string, string>> = {
  history: "read history",
};

function permissionRules(
  value: Json | undefined,
  botOf: (value: Json | undefined) => string,
): string | null {
  const bots = fieldsOf(value);
  if (bots === null) return value === undefined ? null : "Invalid permissions";
  const entries = Object.entries(bots).map(([bot, rules]) => {
    const ruleFields = fieldsOf(rules);
    const listedRules =
      ruleFields === null
        ? `invalid value ${words(rules) ?? "See the exact request"}`
        : Object.entries(ruleFields)
            .map(([rule, allowed]) =>
              typeof allowed === "boolean"
                ? `${rule} ${allowed ? "allow" : "deny"}`
                : `${rule} = ${words(allowed) ?? "See the exact request"}`,
            )
            .join(", ");
    return `${botOf(BigInt(/^[0-9]+$/u.test(bot) ? bot : "0"))}: ${listedRules || "no rules"}`;
  });
  return entries.length === 0 ? "No rules" : entries.join("; ");
}

/** Whom memory and the profile are used for. */
const MEMORY_FOR: Readonly<Record<string, string>> = {
  selected: "for people it names",
  all: "for everyone it answers",
  listed: "for everyone allowed by ID",
};

function fieldName(key: string): string {
  if (Object.hasOwn(NAMES, key)) {
    return NAMES[key] ?? key;
  }
  const words = key.replace(/_/gu, " ").replace(/\bid(s?)$/u, "ID$1");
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
        ? "Empty"
        : value.length > MAX_TEXT
          ? `${value.slice(0, MAX_TEXT)}… (goes on in the exact request)`
          : value;
    case "bigint":
      return value.toString();
    case "boolean":
      return value ? "Yes" : "No";
    default:
      if (value === null) return "None";
      if (!Array.isArray(value)) return null;
      return value.some((item) => typeof item === "object")
        ? null
        : listed(value);
  }
}

function listed(values: readonly Json[]): string {
  if (values.length === 0) return "None";
  const named = values.slice(0, MAX_LISTED).map((item) => words(item) ?? "…");
  const more = values.length - named.length;
  return `${named.join(", ")}${more > 0 ? ` and ${String(more)} more` : ""}`;
}

/** `known[key]`, or the key itself when it is not a known one. */
function named(known: Readonly<Record<string, string>>, key: string): string {
  return Object.hasOwn(known, key) ? (known[key] ?? key) : key;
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
  if (rate === 0n) return "No limit";
  const span =
    minutes === undefined
      ? "in the same time as now"
      : minutes === 1n
        ? "every minute"
        : `every ${words(minutes) ?? "unknown"} minutes`;
  if (rate === undefined) return `Same number of messages, ${span}`;
  return `${words(rate) ?? "unknown"} message${rate === 1n ? "" : "s"} ${span}`;
}

/** Everyone or every channel but some, or only the listed ones. */
function access(
  reader: Reader,
  kind: "rooms" | "users",
  everything: string,
): string | null {
  const all = reader.take(`all_${kind}`);
  const chosen = reader.take(kind);
  const blocked = reader.take(`blocked_${kind}`);
  const parts: string[] = [];
  if (all === true) {
    parts.push(everything);
  } else if (all === false && itemsOf(chosen).length === 0) {
    parts.push("None");
  }
  if (itemsOf(chosen).length > 0) {
    parts.push(
      `${all === true ? "listed but not needed" : "only"} ${listed(itemsOf(chosen))}`,
    );
  } else if (all === undefined && chosen !== undefined) {
    parts.push("none listed");
  }
  if (itemsOf(blocked).length > 0) {
    parts.push(
      `${all === false ? "blocked if opened to all" : "blocked"}: ${listed(itemsOf(blocked))}`,
    );
  } else if (all === undefined && blocked !== undefined) {
    parts.push("none blocked");
  }
  return parts.length === 0 ? null : parts.join("; ");
}

/** What a bot answers, for a config that gives every trigger. */
function triggers(rules: Reader): string {
  const answers = [
    [rules.take("all"), "every message"],
    [rules.take("mention"), "mentions"],
    [rules.take("replied"), "replies to it"],
    [rules.take("dm"), "direct messages"],
  ] as const;
  const keywords = itemsOf(rules.take("keywords"));
  const found: string[] = answers
    .filter(([on]) => on === true)
    .map(([, name]) => name);
  if (keywords.length > 0) {
    found.push(`keywords ${listed(keywords)}`);
  }
  if (rules.take("receive_only") === true) {
    return "Nothing, it only reads";
  }
  return found.length === 0 ? "Nothing" : found.join(", ");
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
  const provider = (Object.keys(PROVIDERS) as Provider[]).find(
    (known) => known === sent["provider"],
  );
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
    provider === undefined ? null : PROVIDERS[provider],
    typeof name === "string" ? name : null,
  ].filter((part) => part !== null);
  if (title.length > 0) {
    rows.push(["Channel", title.join(" · ")]);
  }
  const owner = reader.take("owner");
  if (owner !== undefined) {
    rows.push(["Bot", botOf(owner)]);
  }
  const enabled = reader.take("enabled");
  if (enabled === false || (enabled === true && !whole)) {
    rows.push(["Status", enabled ? "On" : "Off"]);
  }

  // Only people and channels of a platform are let in or kept out.
  const chat = provider === undefined ? null : isChat(provider);
  const given = fieldsOf(reader.take("rules"));
  if (chat !== false) {
    const where = access(reader, "rooms", "every channel the bot can see");
    if (where !== null) rows.push(["Where", where]);
    const who = access(reader, "users", "everyone");
    if (who !== null) rows.push(["Who", who]);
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
      "Action permissions",
      permissionRules(permissions, botOf) ?? "No rules",
    ]);
  }

  const grants = reader.take("grants");
  if (grants !== undefined) {
    const allowed = itemsOf(grants).map((entry) => {
      const { bot, ...can } = fieldsOf(entry) ?? {};
      const actions = Object.entries(can)
        .filter(([, on]) => on === true)
        .map(([action]) => named(GRANTED, action));
      return `${botOf(bot)}: ${actions.length === 0 ? "nothing" : actions.join(", ")}`;
    });
    // No bot acts by itself on an incoming webhook.
    if (allowed.length > 0 || !whole || provider !== "incoming") {
      rows.push([
        "On its own",
        allowed.length === 0 ? "Nothing" : allowed.join("; "),
      ]);
    }
  }

  const start =
    whole && provider !== undefined ? newConfig(provider, "", 0) : null;
  const changed: string[] = [];
  if (given !== null) {
    const rules = new Reader(given);
    if (start !== null && chat === true) {
      rows.push(["Answers", triggers(rules)]);
      rows.push([
        fieldName("platform_history"),
        rules.take("platform_history") === true ? "Yes" : "No",
      ]);
      const appTools = rules.take("app_tools");
      if (appTools !== undefined) {
        rows.push(["App tools", appTools === true ? "On" : "Off"]);
      }
      const memory = rules.take("memory") === true;
      const profile = rules.take("user_profile") === true;
      const scope = rules.take("memory_scope");
      // The people allowed by ID get it wherever they are answered.
      const inRooms =
        rules.take("memory_in_rooms") === true || scope === "listed";
      const users = itemsOf(rules.take("memory_users"));
      const what = memory
        ? profile
          ? "Memory and your profile"
          : "Memory"
        : profile
          ? "Your profile"
          : null;
      rows.push([
        "Memory",
        what === null
          ? "Off"
          : `${what}, ${typeof scope === "string" ? named(MEMORY_FOR, scope) : "unknown"}${scope === "selected" ? ` (${listed(users)})` : ""}${inRooms ? ", also in channels" : ", in direct messages"}`,
      ]);
    }
    for (const [key, value] of rules.rest()) {
      if (start === null) {
        rows.push([fieldName(key), words(value) ?? "See the exact request"]);
      } else if (!same(value, start.rules[key as keyof typeof start.rules])) {
        changed.push(fieldName(key).toLowerCase());
      }
    }
  }

  const rooms = Object.keys(fieldsOf(reader.take("overrides")) ?? {});
  if (rooms.length > 0) {
    rows.push(["Own rules in", listed(rooms)]);
  }
  const directions = reader.take("instructions");
  if (directions !== undefined && (directions !== "" || !whole)) {
    rows.push(["Directions", words(directions) ?? "See the exact request"]);
  }
  for (const [name, key] of [
    ["Limit in total", "rate"],
    ["Limit per person", "user_rate"],
  ] as const) {
    const rate = reader.take(key);
    const minutes = reader.take(`${key}_minutes`);
    if (rate === undefined && minutes === undefined) continue;
    // No limit is where a whole config starts: the rest says so.
    if (whole && rate === 0n) continue;
    rows.push([name, limitText(rate, minutes)]);
  }
  for (const [key, value] of reader.rest()) {
    if (start === null) {
      rows.push([fieldName(key), words(value) ?? "See the exact request"]);
    } else if (!same(value, start[key as keyof typeof start])) {
      changed.push(fieldName(key).toLowerCase());
    }
  }
  if (start !== null) {
    rows.push([
      "The rest",
      changed.length === 0
        ? "Croffle’s defaults"
        : `Not the defaults: ${changed.join(", ")}`,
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
      ? (labels.get(Number(value)) ?? `Unknown bot (ID ${value.toString()})`)
      : "Unknown bot";
  const nodeOf = (value: Json) =>
    displayLabels(nodes, nodeLabel).get(Number(value)) ??
    `Unknown node (ID ${words(value) ?? ""})`;

  const rows: (readonly [string, string])[] = [];
  const cautions: string[] = [];
  const reader = new Reader(body);
  // The title says what it does; the revision only guards against a clash.
  const kind = reader.take(op === "login" ? "action" : "op");
  const revision = reader.take("revision");

  if (op === "revoke_device" && id !== undefined) {
    rows.push([
      "Device",
      displayLabels(devices, deviceName).get(id) ??
        `Unknown device (ID ${String(id)})`,
    ]);
    if (BigInt(id) === deviceId) {
      cautions.push("This is the device you are using now.");
    }
    const linked = devices.find((device) => device.linked_device_id === id);
    if (linked !== undefined) {
      const name = displayLabels(devices, deviceName).get(linked.id);
      cautions.push(`Its node, ${name ?? deviceName(linked)}, is removed too.`);
    }
  } else if (id !== undefined) {
    rows.push(["Node", nodeOf(BigInt(id))]);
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
        rows.push(["Bot", botOf(value)]);
        break;
      case "bot_ids":
      case "members":
        rows.push([
          "Bots",
          value === null
            ? "All bots, including new ones"
            : itemsOf(value).length === 0
              ? "No bots"
              : itemsOf(value).map(botOf).join(", "),
        ]);
        break;
      case "node_id":
        rows.push(["Node", value === null ? "None" : nodeOf(value)]);
        break;
      case "session_id":
      case "chat_id":
        rows.push([
          "Chat",
          tree?.chats.find((room) => room.id === Number(value))?.title ??
            `Unknown chat (ID ${words(value) ?? ""})`,
        ]);
        break;
      case "url":
        rows.push(["Address", words(value) ?? "See the exact request"]);
        break;
      case "stdio": {
        const { command, args } = fieldsOf(value) ?? {};
        rows.push([
          "Command",
          commandText({
            command: typeof command === "string" ? command : "",
            args: itemsOf(args).map((arg) => words(arg) ?? ""),
          }),
        ]);
        break;
      }
      case "scopes":
        rows.push([
          "Allows",
          typeof value === "bigint"
            ? SCOPES.filter(({ bit }) => (Number(value) & bit) !== 0)
                .map(({ label }) => label)
                .join(", ") || "Nothing"
            : itemsOf(value)
                .map((scope) =>
                  typeof scope === "string"
                    ? named(scopeLabels, scope)
                    : "Unknown",
                )
                .join("; ") || "Nothing",
        ]);
        break;
      case "approvals": {
        const policy: Fields = fieldsOf(value) ?? {};
        const modes = Object.entries(policy);
        for (const [name, mode] of [
          ["Runs alone", "auto"],
          ["Asks first", "manual"],
        ] as const) {
          const kinds = modes
            .filter(([, set]) => set === mode)
            .map(([action]) => named(APPROVAL_LABELS, action));
          if (kinds.length > 0) rows.push([name, kinds.join(", ")]);
        }
        break;
      }
      case "learning":
        for (const [name, set] of Object.entries(fieldsOf(value) ?? {})) {
          rows.push([
            named(LEARNING, name),
            words(set) ?? "See the exact request",
          ]);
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
                : "See the exact request",
        ]);
        break;
      }
      case "steps":
        rows.push([
          "Models",
          itemsOf(value)
            .map((step) => {
              const { model, account_id: account } = fieldsOf(step) ?? {};
              return `${typeof model === "string" && model !== "" ? model : "Auto"}${typeof account === "bigint" ? ` (account ID ${account.toString()})` : ""}`;
            })
            .join(", then "),
        ]);
        break;
      default:
        rows.push([fieldName(key), words(value) ?? "See the exact request"]);
    }
  }
  if (
    op === "change_mcp" &&
    (kind === "add" || kind === "update") &&
    body["node_id"] === undefined
  ) {
    rows.push(["Called from", "This engine"]);
  }
  return { rows, cautions };
}
