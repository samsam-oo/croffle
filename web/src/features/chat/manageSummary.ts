/**
 * One of the AI's `/manage` requests in words, for a decision without
 * reading its JSON. Whatever these words leave out is named, so no setting
 * goes unnoticed; the exact request is there beside them.
 */
import { APPROVAL_LABELS } from "../ai/approvalPolicy";
import type { Engine } from "../connection";
import type { Json } from "../connection/http";
import { botLabels, displayLabels } from "../labels";
import { nodeLabel } from "../screen/nodeLabel";
import { SCOPES } from "../screen/scopes";
import { audienceText } from "../settings/ChannelAccess";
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

export interface Summary {
  readonly rows: readonly (readonly [name: string, value: string])[];
  /** What to know about these very settings before approving them. */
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
  rate: "Messages a minute",
  receive_only: "Only reads",
  replied: "Answers replies",
  soul: "Personality",
  user_profile: "Uses your profile",
  user_rate: "Per person a minute",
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

/** A channel connection: the whole of a new one, or what a change gives. */
function channel(
  sent: Fields,
  whole: boolean,
  botOf: (value: Json | undefined) => string,
): Summary {
  const rows: [string, string][] = [];
  const cautions: string[] = [];
  const provider = (Object.keys(PROVIDERS) as Provider[]).find(
    (known) => known === sent["provider"],
  );
  // What a whole config leaves out, the engine takes as closed and off.
  const config: Fields =
    whole && provider !== undefined
      ? {
          ...jsonOf({ ...closedConfig(provider, "", 0), enabled: false }),
          ...sent,
          rules: { ...jsonOf(defaultRules()), ...fieldsOf(sent["rules"]) },
        }
      : sent;
  const reader = new Reader(config);
  reader.take("provider");
  if (provider === "discord" || provider === "slack") {
    cautions.push(
      "The answering bot defaults to all typed and raw API actions within its provider scopes; explicit permission rules, including denies, override that. Raw API also requires all_rooms and no blocked_rooms. Existing app-tools and history opt-outs remain in force.",
    );
  }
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
  const everywhere = config["all_rooms"];
  const everyone = config["all_users"];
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
    if (everyone === true) {
      cautions.push(
        // A change leaves out what it keeps, which may be open too.
        (provider !== undefined && isChat(provider)
          ? audienceText(
              provider,
              {
                all_rooms: everywhere !== false,
                all_users: true,
                dm: given?.["dm"] !== false,
              },
              owner === undefined ? "the bot" : botOf(owner),
            )
          : null) ??
          "Everyone who can reach the bot there can use its AI account.",
      );
    }
  }

  const permissions = reader.take("permissions");
  if (permissions !== undefined) {
    rows.push([
      "Action permissions",
      permissionRules(permissions, botOf) ?? "No rules",
    ]);
    if (!whole) {
      cautions.push(
        "This patch merges permission rules: omitted bots and keys keep their stored values; false explicitly denies a matching action.",
      );
    }
    const botRules = fieldsOf(permissions) ?? {};
    const ruleNames = Object.values(botRules).flatMap((rules) =>
      Object.keys(fieldsOf(rules) ?? {}),
    );
    if (ruleNames.some((rule) => rule === "*" || rule.endsWith(".*"))) {
      cautions.push(
        "Permission matching uses an exact key first, then the longest .* prefix, then *; * includes raw API actions unless a more specific rule denies them.",
      );
    }
    if (ruleNames.some((rule) => rule === "api.*" || rule.startsWith("api."))) {
      cautions.push(
        "Raw bot API rules can expose the bot token’s full platform scope, including non-channel reads and admin or moderator actions. People allowed to reach this connection can request them; they follow the configured Channels approval mode, so Automatic can run them without another prompt. To restrict raw API, deny api.* and any narrower API rules too.",
      );
    }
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

  const overrides = fieldsOf(reader.take("overrides"));
  if (
    [given, ...Object.values(overrides ?? {}).map(fieldsOf)].some(
      (rules) => rules?.["platform_history"] === true,
    ) ||
    itemsOf(grants).some((entry) => fieldsOf(entry)?.["history"] === true)
  ) {
    cautions.push(
      "Older messages, even from before the connection, can be looked up there and sent to your AI provider.",
    );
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
    const shares =
      given["memory"] === true ||
      given["user_profile"] === true ||
      (!whole && given["memory_scope"] !== undefined);
    if (given["app_tools"] === true) {
      cautions.push(
        "The bot can use available screens, read files, take control, and run commands, subject to node scopes and approvals.",
      );
    }
    if (shares || given["memory_in_rooms"] === true) {
      cautions.push(
        whole && given["memory_scope"] === "all"
          ? "Everyone allowed to reach this bot may ask for private details from its memory or profile."
          : whole
            ? "People named by the memory or profile settings may ask for private details."
            : // A change that leaves out for whom may meet a stored wider choice.
              "The stored memory/profile audience may include everyone allowed to reach this bot, who may ask it for private details.",
      );
    }
    if (given["answer_bots"] === true) {
      cautions.push("It also answers other bots and webhooks.");
    }
    for (const [key, value] of rules.rest()) {
      if (start === null) {
        rows.push([fieldName(key), words(value) ?? "See the exact request"]);
      } else if (!same(value, start.rules[key as keyof typeof start.rules])) {
        changed.push(fieldName(key).toLowerCase());
      }
    }
  }

  const rooms = Object.keys(overrides ?? {});
  if (rooms.length > 0) {
    rows.push(["Own rules in", listed(rooms)]);
    cautions.push(
      "Some channels have rules of their own. Check them in the exact request.",
    );
  }
  const directions = reader.take("instructions");
  if (directions !== undefined && (directions !== "" || !whole)) {
    rows.push(["Directions", words(directions) ?? "See the exact request"]);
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
  return { rows, cautions };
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
  }: Pick<Engine, "bots" | "nodes" | "devices" | "deviceId" | "tree">,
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
  reader.take("revision");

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
      cautions.push(
        `The node set up on it, ${name ?? deviceName(linked)}, stops and is removed too.`,
      );
    }
  } else if (id !== undefined) {
    rows.push(["Node", nodeOf(BigInt(id))]);
  }

  const config = fieldsOf(reader.take("config"));
  if (config !== null) {
    const found = channel(config, kind === "save", botOf);
    rows.push(...found.rows);
    cautions.push(...found.cautions);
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
        if (policy["computer"] === "auto") {
          cautions.push(
            "Computer use on Auto lets the bot use signed-in accounts and fill or submit automatic Vault items without asking. In private direct chats it can also fill or submit the only matching login from a connection you grant it. Site scripts can read values filled on the page.",
          );
        }
        if (policy["mcp_setup"] === "auto") {
          cautions.push(
            "With MCP setup on Auto, a bot that may manage croffle can add MCP servers without asking you, even for itself from Discord or Slack. In your app chats it can also choose which bots use those servers and view and rename connected app accounts without asking you.",
          );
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
