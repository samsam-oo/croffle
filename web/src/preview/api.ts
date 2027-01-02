import { withMode } from "../features/ai/approvalPolicy";
import {
  closedConfig,
  isChat,
  newConfig,
  secretsProblem,
  withOwner,
  type ChannelConfig,
} from "../features/settings/channels";
import {
  COMPOSIO_PERSONAL,
  isUserKey,
  type ExistingAccount,
  type Organization,
  type Profile,
} from "../features/settings/integrations";
import type {
  Browse,
  Change,
  Item,
  VaultOverview,
} from "../features/vault/api";
import { aiState, saveBotAi } from "./ai";
import { archived } from "./archived";
import { inbox } from "./inbox";
import { jobs } from "./jobs";
import { MANAGED, MANAGER, NODE_TOKEN, managedChats } from "./manage";
import { drawing, uploadSlowly } from "./asks";
import { imageOf } from "./media";
import { nodeUpdate } from "./nodes";
import { messageAt } from "./rooms";
import { installFixtureRpc } from "./rpc";
import { schedules } from "./schedules";
import { botProfile, skills } from "./skills";
import { usage } from "./usage";
import { work } from "./work";

/**
 * Static stand-in for the engine's JSON API inside the DEV design preview
 * frame: Settings reads fixed AI account, approval, and integration
 * answers, made-up token use (see usage.ts), and each signed-in account's
 * made-up model list. The bots' model orders (see ai.ts), what they learn and
 * may do, the helper model, the MCP servers with their changes, and the
 * Composio For You profiles (see
 * `USER_KEYS`) and existing app accounts added stay until the frame reloads,
 * as do the schedules (see schedules.ts), the skills with the bots' profiles
 * (see skills.ts), what became of the background commands (see jobs.ts), the
 * changes the AI asked for (see
 * manage.ts) once approved, and the Inbox with the people in it (see inbox.ts);
 * every other request is refused with `503 {"error":"unavailable"}`. Never
 * calls the real `fetch`.
 * The model names are synthetic: real ones only ever come from the CLI.
 */

/** Whether chats of apps and bots start hidden, until the frame reloads. */
let hideByDefault = false;
function hiddenChats(body: BodyInit | null | undefined): unknown {
  if (typeof body === "string") {
    hideByDefault = (JSON.parse(body) as { by_default: boolean }).by_default;
  }
  return { by_default: hideByDefault };
}

/** Settings choices in the DEV frame only, reset by a reload. */
const enabledPreferences: Record<string, boolean> = {
  "/api/chat/auto-organize": true,
  "/api/notifications/security": false,
};

function enabledPreference(
  method: string,
  path: string,
  body: BodyInit | null | undefined,
): unknown {
  if (method === "POST") {
    if (typeof body !== "string") return refusal(400, "invalid");
    const value: unknown = JSON.parse(body);
    if (
      value === null ||
      typeof value !== "object" ||
      !("enabled" in value) ||
      typeof value.enabled !== "boolean"
    )
      return refusal(400, "invalid");
    enabledPreferences[path] = value.enabled;
  } else if (method !== "GET") {
    return undefined;
  }
  return { enabled: enabledPreferences[path] };
}

const alertChoices = {
  important: true,
  replies: true,
  scheduled: true,
  phone_after: 3,
  chats: {} as Record<string, "always" | "muted">,
};

/** Device alert preferences, including the per-chat controls elsewhere in UI. */
function alerts(method: string, body: BodyInit | null | undefined): unknown {
  if (method === "POST") {
    if (typeof body !== "string") return refusal(400, "invalid");
    const change = JSON.parse(body) as {
      important?: boolean;
      replies?: boolean;
      scheduled?: boolean;
      phone_after?: number;
      chat?: string;
      mode?: "always" | "muted" | "default";
    };
    for (const key of ["important", "replies", "scheduled"] as const) {
      if (typeof change[key] === "boolean") alertChoices[key] = change[key];
    }
    if (
      change.phone_after !== undefined &&
      [1, 3, 5, 10].includes(change.phone_after)
    ) {
      alertChoices.phone_after = change.phone_after;
    }
    if (change.chat !== undefined) {
      if (change.mode === "default")
        Reflect.deleteProperty(alertChoices.chats, change.chat);
      else if (change.mode === "always" || change.mode === "muted")
        alertChoices.chats[change.chat] = change.mode;
    }
  } else if (method !== "GET") {
    return undefined;
  }
  return alertChoices;
}

/** Ideas last a day. */
const IDEAS_END = Date.now() + 20 * 60 * 60_000;

/** What each signed-in account's CLI reports; others are unavailable. */
const MODELS: Readonly<Record<number, unknown>> = {
  1: {
    models: [
      {
        id: "sample-large",
        label: "Sample Large",
        efforts: ["low", "medium", "high", "xhigh"],
        fast: true,
        default: true,
      },
      {
        id: "sample-small",
        label: "Sample Small",
        efforts: ["low", "medium"],
        fast: false,
        default: false,
      },
    ],
  },
  3: {
    models: [
      {
        id: "sample-quick",
        label: "Sample Quick",
        efforts: [],
        fast: false,
        default: true,
      },
      {
        id: "sample-deep",
        label: "Sample Deep",
        efforts: ["low", "medium", "high", "max"],
        fast: false,
        default: false,
      },
    ],
  },
};
const DEFAULT_APPROVALS = withMode("auto");
/** The manager has pending `/manage` requests; its saved policy asks first. */
const policies = new Map<number, unknown>([
  [
    MANAGER,
    {
      ...DEFAULT_APPROVALS,
      mcp_setup: "manual",
      manage: "manual",
      commands: "manual",
      computer: "manual",
      soul: "manual",
    },
  ],
  [2, withMode("manual")],
]);
/** Every bot's approval policy, bots created here included. */
function approvals() {
  return {
    bots: aiState().bots.map(({ bot_id: id }) => ({
      bot_id: id,
      approvals: policies.get(id) ?? DEFAULT_APPROVALS,
    })),
  };
}
function saveApprovals(body: BodyInit | null | undefined): unknown {
  if (typeof body !== "string") {
    return undefined;
  }
  const { bot_id: id, approvals: chosen } = JSON.parse(body) as {
    bot_id: number;
    approvals: unknown;
  };
  policies.set(id, chosen);
  return { ok: true };
}
/** Each bot's asking mode, as last saved until the frame reloads. */
const asking = new Map<number, unknown>([[2, "collaborative"]]);
/** Every bot's asking mode; Balanced for one nobody changed. */
function askingModes() {
  return {
    bots: aiState().bots.map(({ bot_id: id }) => ({
      bot_id: id,
      mode: asking.get(id) ?? "balanced",
    })),
  };
}
/** The answers each bot remembers, the newest first. */
const answers = new Map<number, readonly object[]>();
function answersOf(bot: number): readonly { readonly id: string }[] {
  let kept = answers.get(bot);
  if (kept === undefined) {
    const given: readonly (readonly [string, unknown, number])[] = [
      ["1박에 얼마까지 괜찮아요?", "15만 원까지", 2],
      ["보고서는 어떤 형식으로 받을까요?", "표 먼저, 설명은 세 줄 이내로", 4],
      ["회의는 언제가 편해요?", "오후 2시 이후", 11],
      ["코드 리뷰는 어떤 순서로 할까요?", ["안전", "속도", "읽기 쉬움"], 13],
      ["메일을 보내기 전에 확인할까요?", true, 15],
      ["한 번에 몇 개까지 보여 드릴까요?", 7.5, 20],
      ["점심 약속은 어느 동네가 좋아요?", "성수동", 24],
      ["번역문의 말투는 어떻게 할까요?", "해요체", 31],
      ["발표 자료의 색은요?", "흰 바탕에 검은 글자", 33],
      ["주간 보고는 언제 받을까요?", "금요일 오전", 40],
      ["항공권은 경유도 괜찮아요?", false, 52],
      ["사진은 어디에 모을까요?", "‘여행’ 폴더", 400],
    ];
    kept = given.map(([question, answer, days], index) => ({
      id: String(bot * 100 + index).padStart(84, "0"),
      topic: "",
      question,
      answer,
      saved_at_ms: Date.now() - days * 24 * 60 * 60_000,
      session_id: null,
    }));
    answers.set(bot, kept);
  }
  return kept as readonly { readonly id: string }[];
}
function listAnswers(body: BodyInit | null | undefined): unknown {
  if (typeof body !== "string") return undefined;
  const { bot_id, limit, before } = JSON.parse(body) as {
    bot_id: number;
    limit: number;
    before?: string;
  };
  const all = answersOf(bot_id);
  const from =
    before === undefined ? 0 : all.findIndex((a) => a.id === before) + 1;
  const page = all.slice(from, from + limit);
  return {
    answers: page,
    total: all.length,
    next: from + limit < all.length ? page.at(-1)?.id : null,
  };
}
function deleteAnswer(body: BodyInit | null | undefined): unknown {
  if (typeof body !== "string") return undefined;
  const { bot_id, id } = JSON.parse(body) as { bot_id: number; id: string };
  answers.set(
    bot_id,
    answersOf(bot_id).filter((answer) => answer.id !== id),
  );
  return { ok: true };
}
function saveAsking(body: BodyInit | null | undefined): unknown {
  if (typeof body !== "string") {
    return undefined;
  }
  const { bot_id: id, mode } = JSON.parse(body) as {
    bot_id: number;
    /** Left out when the bot's remembered answers are forgotten instead. */
    mode?: unknown;
  };
  if (mode === undefined) answers.set(id, []);
  else asking.set(id, mode);
  return { ok: true };
}
/** Which accounts make each bot's pictures, likewise. */
const images = new Map<number, unknown>([
  [2, { mode: "chosen", accounts: [4, 1] }],
  [3, { mode: "chosen", accounts: [] }],
  [4, { mode: "off" }],
]);
/** Every bot's image accounts; Automatic for one nobody changed. */
function imageAccounts() {
  return {
    bots: aiState().bots.map(({ bot_id: id }) => ({
      bot_id: id,
      images: images.get(id) ?? { mode: "auto" },
    })),
  };
}
function saveImages(body: BodyInit | null | undefined): unknown {
  if (typeof body !== "string") {
    return undefined;
  }
  const { bot_id: id, images: chosen } = JSON.parse(body) as {
    bot_id: number;
    images: unknown;
  };
  images.set(id, chosen);
  return { ok: true };
}
/** What each bot learns, as last saved until the frame reloads. */
const learning = new Map<number, unknown>();
/** What every bot learns; one nobody changed learns everything. */
function learningChoices() {
  return {
    bots: aiState().bots.map(({ bot_id: id }) => ({
      bot_id: id,
      learning: learning.get(id) ?? {
        memory: true,
        dream: true,
        dream_hour: 3,
        dream_zone: "UTC",
        skills: true,
        skill_steps: 10,
        auto_enable: true,
      },
    })),
  };
}
function saveLearning(body: BodyInit | null | undefined): unknown {
  if (typeof body !== "string") {
    return undefined;
  }
  const { bot_id: id, learning: chosen } = JSON.parse(body) as {
    bot_id: number;
    learning: unknown;
  };
  learning.set(id, chosen);
  return { ok: true };
}
/** What each bot may do in the app, as last saved until the frame reloads. */
const permissions = new Map<number, { manage: boolean }>();
/** Revoking the manager's permission permanently denies its pending requests. */
let revoked = false;
/** Every bot may manage croffle unless the user turned it off. */
function permissionChoices() {
  return {
    bots: aiState().bots.map(({ bot_id: id }) => ({
      bot_id: id,
      permissions: permissions.get(id) ?? { manage: true },
    })),
  };
}
function savePermissions(body: BodyInit | null | undefined): unknown {
  if (typeof body !== "string") {
    return undefined;
  }
  const { bot_id: id, permissions: chosen } = JSON.parse(body) as {
    bot_id: number;
    permissions: { manage: boolean };
  };
  permissions.set(id, chosen);
  revoked ||= id === MANAGER && !chosen.manage;
  return { ok: true };
}
interface PreviewMcpServer {
  id: string;
  name: string;
  /** Left out when the node runs the command in `stdio` instead. */
  url?: string;
  stdio?: { command: string; args?: readonly string[] };
  bot_ids: readonly number[] | null;
  /** The node that calls it; left out when the engine does. */
  node_id?: number;
}

/**
 * Registered MCP servers: one for a single bot, one for every bot, one for
 * none, then two called by the online node of fixtures.ts, the second with a
 * command, one by its other node, and one by a node that was revoked. The
 * engine's endpoints are reserved example names. Kept, with changes, until
 * the frame reloads.
 */
let mcpServers: readonly PreviewMcpServer[] = [
  {
    id: "0f1e2d3c4b5a69788796a5b4c3d2e1f0",
    name: "Docs search",
    url: "https://mcp.example.com/mcp",
    bot_ids: [1],
  },
  {
    id: "a1b2c3d4e5f60718293a4b5c6d7e8f90",
    name: "Issue tracker",
    url: "https://tools.example.org/v1/mcp",
    bot_ids: null,
  },
  {
    id: "5c4b3a2918f7e6d5c4b3a29180f7e6d5",
    name: "Lab sensors",
    url: "http://sensors.example.net:8080/mcp",
    bot_ids: [],
  },
  {
    id: "6d5c4b3a2918f7e6d5c4b3a29180f7e6",
    name: "Figma",
    url: "http://127.0.0.1:3845/mcp",
    bot_ids: [1],
    node_id: 2,
  },
  {
    id: "9a8f7e6d5c4b3a2918f7e6d5c4b3a291",
    name: "Design files",
    stdio: {
      command: "npx",
      args: [
        "-y",
        "@modelcontextprotocol/server-filesystem",
        "/Users/juniper/Design files",
      ],
    },
    bot_ids: [1, 2],
    node_id: 2,
  },
  {
    id: "7e6d5c4b3a2918f7e6d5c4b3a29180f7",
    name: "Build logs",
    stdio: { command: "/usr/local/bin/build-logs", args: ["--read-only"] },
    bot_ids: null,
    node_id: 7,
  },
  {
    id: "8f7e6d5c4b3a2918f7e6d5c4b3a29180",
    name: "Old laptop files",
    stdio: {
      command: "npx",
      args: [
        "-y",
        "@modelcontextprotocol/server-filesystem",
        "/Users/juniper/Documents",
      ],
    },
    bot_ids: [2],
    node_id: 8,
  },
];
/** How many servers were added, for the ID of the next one. */
let mcpAdded = 0;

/** The sign-ins that are not `none`, by server. */
const mcpSignIns = new Map([
  ["0f1e2d3c4b5a69788796a5b4c3d2e1f0", "connected"],
  ["a1b2c3d4e5f60718293a4b5c6d7e8f90", "reconnect"],
]);

/** Answers the MCP server and sign-in routes as the engine does. */
function mcp(
  method: string,
  path: string,
  body: BodyInit | null | undefined,
): unknown {
  if (method === "GET") {
    if (path === "/api/mcp") return { servers: mcpServers };
    if (path === "/api/mcp/oauth") {
      return {
        enabled: true,
        redirect_uri: "https://engine.example.com/api/mcp/oauth/callback",
        servers: mcpServers.map(({ id }) => ({
          id,
          status: mcpSignIns.get(id) ?? "none",
          pending: false,
          outcome: null,
        })),
      };
    }
    return undefined;
  }
  if (method !== "POST" || path !== "/api/mcp" || typeof body !== "string") {
    return undefined;
  }
  const change = JSON.parse(body) as { op: string } & PreviewMcpServer;
  switch (change.op) {
    case "add":
    case "update": {
      const { id, name, url, stdio, node_id: nodeId } = change;
      const known = mcpServers.find((entry) => entry.id === id);
      if (
        (url === undefined) === (stdio === undefined) ||
        (stdio !== undefined && nodeId === undefined) ||
        (change.op === "update" && known === undefined)
      ) {
        return refusal(400, "invalid");
      }
      const lower = name.toLowerCase();
      if (
        mcpServers.some(
          (entry) => entry !== known && entry.name.toLowerCase() === lower,
        )
      ) {
        return refusal(409, "conflict");
      }
      if (known === undefined) mcpAdded += 1;
      const next: PreviewMcpServer = {
        id: known?.id ?? String(mcpAdded).padStart(32, "0"),
        name,
        ...(url === undefined ? {} : { url }),
        ...(stdio === undefined
          ? {}
          : { stdio: { command: stdio.command, args: stdio.args ?? [] } }),
        bot_ids: known === undefined ? change.bot_ids : known.bot_ids,
        ...(nodeId === undefined ? {} : { node_id: nodeId }),
      };
      if (known === undefined) {
        mcpServers = [...mcpServers, next];
        break;
      }
      mcpServers = mcpServers.map((entry) => (entry === known ? next : entry));
      const at = ({ url, stdio, node_id }: PreviewMcpServer) =>
        JSON.stringify([url, stdio?.command, stdio?.args, node_id]);
      if (at(known) !== at(next)) mcpSignIns.delete(known.id);
      break;
    }
    case "assign":
      mcpServers = mcpServers.map((entry) =>
        entry.id === change.id ? { ...entry, bot_ids: change.bot_ids } : entry,
      );
      break;
    case "remove":
      mcpServers = mcpServers.filter(({ id }) => id !== change.id);
      break;
    default:
      return undefined;
  }
  return { servers: mcpServers };
}
interface PreviewAccount {
  id: string;
  profile_id: string;
  app: string;
  label: string;
  identity: string | null;
  status: string;
  bot_ids: readonly number[] | null;
  imported?: boolean;
}

/**
 * Three Composio projects: three accounts of one app, one that needs a new
 * sign-in, one the provider still holds, and a project without any.
 */
const INTEGRATIONS = {
  enabled: true,
  profiles: [
    {
      id: "1a2b3c4d5e6f708192a3b4c5d6e7f809",
      name: "Acme",
      provider: "composio",
    },
    {
      id: "9f8e7d6c5b4a39281706f5e4d3c2b1a0",
      name: "Home",
      provider: "composio",
    },
    {
      id: "5d6c7b8a9f0e1d2c3b4a59687f6e5d4c",
      name: "New project",
      provider: "composio",
    },
  ],
  accounts: [
    {
      id: "app_00112233445566778899aabbccddeeff",
      profile_id: "1a2b3c4d5e6f708192a3b4c5d6e7f809",
      app: "gmail",
      label: "Work",
      identity: "designer@example.com",
      status: "connected",
      bot_ids: [1, 2],
    },
    {
      id: "app_112233445566778899aabbccddeeff00",
      profile_id: "9f8e7d6c5b4a39281706f5e4d3c2b1a0",
      app: "gmail",
      label: "Personal",
      identity: "designer@example.net",
      status: "connected",
      bot_ids: [1],
    },
    {
      id: "app_445566778899aabbccddeeff00112233",
      profile_id: "9f8e7d6c5b4a39281706f5e4d3c2b1a0",
      app: "gmail",
      label: "Newsletters",
      identity: "newsletters@example.net",
      status: "connected",
      bot_ids: [1],
    },
    {
      id: "app_2233445566778899aabbccddeeff0011",
      profile_id: "1a2b3c4d5e6f708192a3b4c5d6e7f809",
      app: "github",
      label: "Studio",
      identity: null,
      status: "reconnect",
      bot_ids: null,
    },
    {
      id: "app_33445566778899aabbccddeeff001122",
      profile_id: "9f8e7d6c5b4a39281706f5e4d3c2b1a0",
      app: "googlecalendar",
      label: "Old",
      identity: "designer@example.org",
      status: "revocation_failed",
      bot_ids: [],
    },
  ],
};

/**
 * The sign-ins each project already has, by profile and page: Acme's on two
 * pages, one without an identity, one in use here, and one turned off; Home's
 * one that asks for its user ID and one that expired. New project has none.
 */
const EXISTING: Readonly<
  Record<string, readonly (readonly ExistingAccount[])[]>
> = {
  "1a2b3c4d5e6f708192a3b4c5d6e7f809": [
    [
      {
        id: "ca_preview_slack",
        app: "slack",
        identity: "designer@example.com",
        alias: "team-slack",
        needs_user_id: false,
      },
      {
        id: "ca_preview_work",
        app: "gmail",
        identity: "designer@example.com",
        alias: null,
        needs_user_id: false,
        reason: "added",
      },
      {
        id: "ca_preview_notion",
        app: "notion",
        identity: null,
        alias: "notion_brave-otter",
        needs_user_id: false,
      },
    ],
    [
      {
        id: "ca_preview_gmail",
        app: "gmail",
        identity: "support@example.com",
        alias: null,
        needs_user_id: false,
      },
      {
        id: "ca_preview_calendar",
        app: "googlecalendar",
        identity: "events@example.com",
        alias: null,
        needs_user_id: false,
        reason: "disabled",
      },
    ],
  ],
  "9f8e7d6c5b4a39281706f5e4d3c2b1a0": [
    [
      {
        id: "ca_preview_drive",
        app: "googledrive",
        identity: "family@example.net",
        alias: "googledrive_quiet-harbor",
        needs_user_id: true,
      },
      {
        id: "ca_preview_github",
        app: "github",
        identity: null,
        alias: "github_calm-fox",
        needs_user_id: false,
        reason: "expired",
      },
    ],
  ],
};
/** The person's own sign-ins in Composio For You, for every such profile. */
const PERSONAL: readonly (readonly ExistingAccount[])[] = [
  [
    {
      id: "ca_preview_my_gmail",
      app: "gmail",
      identity: "me@example.com",
      alias: "gmail_sunny-lake",
      needs_user_id: false,
    },
    {
      id: "ca_preview_my_notion",
      app: "notion",
      identity: null,
      alias: "notion_quick-heron",
      needs_user_id: false,
    },
    {
      id: "ca_preview_my_slack",
      app: "slack",
      identity: "me@example.com",
      alias: null,
      needs_user_id: false,
      reason: "expired",
    },
  ],
];
/**
 * The made-up user API keys that add a Composio For You profile, with their
 * organizations: the first adds it at once, the second asks which one first.
 * Any other `uak_` key is refused.
 */
const USER_KEYS: Readonly<Record<string, readonly Organization[]>> = {
  uak_preview_one: [{ id: "org_preview_northwind", name: "Northwind" }],
  uak_preview_many: [
    { id: "org_preview_northwind", name: "Northwind" },
    { id: "org_preview_studio", name: "Studio Pine" },
  ],
};
/** The apps every project can connect; the sign-in itself is refused. */
const APPS = [
  { slug: "github", name: "GitHub" },
  { slug: "gmail", name: "Gmail" },
  { slug: "googlecalendar", name: "Google Calendar" },
  { slug: "googledrive", name: "Google Drive" },
  { slug: "notion", name: "Notion" },
  { slug: "slack", name: "Slack" },
];

const INTEGRATIONS_PATH = "/api/integrations";
/** The profiles, with the ones added until the frame reloads. */
let profiles: readonly Profile[] = INTEGRATIONS.profiles;
/** The accounts, with the existing ones added until the frame reloads. */
let accounts: readonly PreviewAccount[] = INTEGRATIONS.accounts;
/** The provider IDs of the existing ones added. */
const added = new Set<string>();

/** The engine's refusal of a request, with its error code. */
function refusal(status: number, error: string): Response {
  return new Response(JSON.stringify({ error }), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

/** Adds a Composio For You profile, or asks which organization to use. */
function addPersonal(name: string, key: string, orgId?: string): unknown {
  const organizations = USER_KEYS[key];
  if (
    organizations === undefined ||
    (orgId !== undefined && !organizations.some(({ id }) => id === orgId))
  ) {
    return refusal(400, "invalid");
  }
  const lower = name.toLowerCase();
  if (profiles.some((profile) => profile.name.toLowerCase() === lower)) {
    return refusal(409, "conflict");
  }
  if (orgId === undefined && organizations.length > 1) {
    return { organizations };
  }
  const id = String(profiles.length + 1).padStart(32, "0");
  profiles = [...profiles, { id, name, provider: COMPOSIO_PERSONAL }];
  return { id };
}

/**
 * Answers the profiles and accounts, the apps and existing accounts of a
 * profile, and adds a Composio For You profile or an existing account, as the
 * engine does.
 */
function integrations(
  method: string,
  body: BodyInit | null | undefined,
): unknown {
  if (method === "GET") {
    return { ...INTEGRATIONS, profiles, accounts };
  }
  if (method !== "POST" || typeof body !== "string") {
    return undefined;
  }
  const change = JSON.parse(body) as {
    op: string;
    name?: string;
    api_key?: string;
    org_id?: string;
    profile_id?: string;
    search?: string;
    cursor?: string | null;
    id?: string;
    user_id?: string | null;
    label?: string;
    bot_ids?: readonly number[] | null;
  };
  if (change.op === "add_profile") {
    const key = change.api_key ?? "";
    return isUserKey(key)
      ? addPersonal(change.name ?? "", key, change.org_id)
      : undefined;
  }
  const profileId = change.profile_id ?? "";
  if (change.op === "apps") {
    const search = (change.search ?? "").toLowerCase();
    return {
      apps: APPS.filter(({ name }) => name.toLowerCase().includes(search)),
      next_cursor: null,
    };
  }
  const personal = profiles.some(
    ({ id, provider }) => id === profileId && provider === COMPOSIO_PERSONAL,
  );
  const pages = personal ? PERSONAL : (EXISTING[profileId] ?? []);
  if (change.op === "existing") {
    const page = Number(change.cursor ?? 0);
    return {
      accounts: (pages[page] ?? []).map((account) =>
        added.has(account.id) ? { ...account, reason: "added" } : account,
      ),
      next_cursor: page + 1 < pages.length ? String(page + 1) : null,
    };
  }
  if (change.op !== "import") {
    return undefined;
  }
  const found = pages.flat().find(({ id }) => id === change.id);
  if (
    found === undefined ||
    found.reason !== undefined ||
    added.has(found.id) ||
    (found.needs_user_id && (change.user_id ?? "") === "") ||
    change.label === undefined ||
    change.bot_ids === undefined
  ) {
    return undefined;
  }
  const id = `app_${String(added.size + 1).padStart(32, "0")}`;
  added.add(found.id);
  accounts = [
    ...accounts,
    {
      id,
      profile_id: profileId,
      app: found.app,
      label: change.label,
      identity: found.identity,
      status: "connected",
      bot_ids: change.bot_ids,
      imported: true,
    },
  ];
  return { id };
}

interface PreviewConnection {
  id: string;
  revision: number;
  sponsor: number;
  identity: string;
  status: string;
  config: ChannelConfig;
}

/** The ID every made-up connection starts with, then its number. */
const CONNECTION = "c4a11e10000000000000000000000000";
const connectionId = (index: number) =>
  CONNECTION.slice(0, -2) + String(index).padStart(2, "0");

/**
 * Channel connections in every state: an open Discord bot with migrated
 * settings and rules of its own in one channel, a refused Slack bot
 * open to no one, a hook, an outgoing webhook turned off, and a Slack bot as
 * they are added now. Kept, with changes, until the frame reloads.
 */
const teamConfig = newConfig("discord", "Team server", 1);

let connections: readonly PreviewConnection[] = [
  {
    id: connectionId(1),
    revision: 4,
    sponsor: 1,
    identity: "100000000000000001",
    status: "connected",
    config: {
      ...teamConfig,
      rooms: ["200000000000000001", "200000000000000002"],
      users: ["300000000000000001"],
      roles: ["400000000000000001"],
      grants: [
        { bot: 1, send: true, react: true, history: true },
        { bot: 2, send: true, react: false, history: false },
      ],
      permissions: {
        "1": { "messages.delete": false },
        "2": { "files.upload": true },
      },
      rules: {
        ...teamConfig.rules,
        reply: "thread",
        threads: "after_mention",
      },
      overrides: {
        "200000000000000002": {
          ...teamConfig.rules,
          keywords: ["deploy", "incident"],
        },
      },
    },
  },
  {
    id: connectionId(2),
    revision: 1,
    sponsor: 1,
    identity: "U0EXAMPLE1",
    status: "error",
    config: closedConfig("slack", "Design workspace", 2),
  },
  {
    id: connectionId(3),
    revision: 2,
    sponsor: 1,
    identity: "",
    status: "connected",
    config: {
      ...newConfig("incoming", "Issue events", 1),
      instructions: "Summarize each new issue and suggest a priority.",
    },
  },
  {
    id: connectionId(4),
    revision: 1,
    sponsor: 1,
    identity: "",
    status: "disabled",
    config: { ...newConfig("outgoing", "Status page", 3), enabled: false },
  },
  {
    id: connectionId(5),
    revision: 3,
    sponsor: 1,
    identity: "U0EXAMPLE2",
    status: "connected",
    config: {
      ...newConfig("slack", "Company workspace", 1),
      blocked_rooms: ["C0EXAMPLE1"],
    },
  },
];

/** Answers the channels after the change a POST asks for, as the engine does. */
function channels(method: string, body: BodyInit | null | undefined): unknown {
  if (method === "POST" && typeof body === "string") {
    const change = JSON.parse(body) as {
      op: string;
      id?: string;
      config?: ChannelConfig;
      message?: { mentioned: boolean; id: string };
    };
    const { config } = change;
    if (change.op === "test") {
      return change.message?.mentioned === true
        ? { action: "respond", reason: "mention", thread: change.message.id }
        : { action: "ignore", reason: "unmatched", thread: null };
    }
    if (change.op === "remove") {
      connections = connections.filter(({ id }) => id !== change.id);
    } else if (config !== undefined) {
      const status = config.enabled ? "connected" : "disabled";
      connections =
        change.id === undefined
          ? [
              ...connections,
              {
                id: connectionId((Date.now() % 90) + 10),
                revision: 1,
                sponsor: 1,
                identity: isChat(config.provider) ? "100000000000000009" : "",
                status,
                config,
              },
            ]
          : connections.map((entry) =>
              entry.id === change.id
                ? {
                    ...entry,
                    revision: entry.revision + 1,
                    status,
                    config:
                      config.owner === entry.config.owner
                        ? config
                        : withOwner(config, config.owner),
                  }
                : entry,
            );
    }
  }
  return { enabled: true, connections };
}

/**
 * Answers the exact request of an approval the AI waits on, or makes its
 * change and only then logs how it went, as the engine does. Private values
 * are only checked for their form, never kept, and the sample node token is
 * in the answer alone, never in the chat.
 */
function manage(body: BodyInit | null | undefined): unknown {
  if (typeof body !== "string") {
    return undefined;
  }
  const {
    approval_id: id,
    action,
    values = {},
  } = JSON.parse(body) as {
    approval_id: number;
    action: string;
    values?: Readonly<Record<string, string>>;
  };
  const change = MANAGED.find((known) => known.id === id);
  const chats = managedChats();
  if (revoked || change === undefined || chats?.waiting(id) !== true) {
    return refusal(409, "conflict");
  }
  const { request, fields } = change;
  if (action === "review") {
    return { request, fields };
  }
  const given = Object.keys(values);
  if (
    action !== "approve" ||
    given.length !== fields.length ||
    !fields.every((field) => given.includes(field))
  ) {
    return refusal(400, "invalid");
  }
  if (request.op === "pair_node") {
    chats.settle(id, null);
    return { ok: true, private: { token: NODE_TOKEN } };
  }
  const post = JSON.stringify(request.body);
  let made: unknown;
  if (request.op === "change_mcp") {
    made = mcp("POST", "/api/mcp", post);
  } else {
    const { token = "", app_token = "" } = values;
    made =
      secretsProblem(request.body.config.provider, { token, app_token }) ===
      null
        ? channels("POST", post)
        : refusal(400, "invalid");
  }
  if (made instanceof Response) {
    chats.settle(id, made.status === 409 ? "conflict" : "invalid");
    return made;
  }
  chats.settle(id, null);
  return { ok: true };
}

const HELPER = "/api/ai/helper";
/** The helper model, as last saved until the frame reloads; Automatic. */
let helper: unknown = { account_id: null, model: "" };

/** Answers the helper model, after saving the one a POST names. */
function helperModel(method: string, body: BodyInit | null | undefined) {
  if (method === "POST" && typeof body === "string") {
    helper = JSON.parse(body);
  }
  return helper;
}

/** The model list of the account a models request names, if any. */
function modelsFor(body: BodyInit | null | undefined): unknown {
  if (typeof body !== "string") {
    return undefined;
  }
  const { account_id: accountId } = JSON.parse(body) as {
    account_id?: unknown;
  };
  return typeof accountId === "number" ? MODELS[accountId] : undefined;
}

/** Answers the AI routes; undefined for one the preview refuses. */
function ai(
  method: string,
  path: string,
  body: BodyInit | null | undefined,
): unknown {
  switch (`${method} ${path}`) {
    case "GET /api/ai":
      return aiState();
    case "GET /api/ai/approvals":
      return approvals();
    case "POST /api/ai/approvals":
      return saveApprovals(body);
    case "GET /api/ai/asking":
      return askingModes();
    case "POST /api/ai/asking/answers":
      return listAnswers(body);
    case "POST /api/ai/asking/answers/delete":
      return deleteAnswer(body);
    case "POST /api/ai/asking":
      return saveAsking(body);
    case "GET /api/ai/images":
      return imageAccounts();
    case "POST /api/ai/images":
      return saveImages(body);
    case "GET /api/ai/dreams":
      return {
        bots: [
          {
            bot_id: 1,
            ideas: [
              "Check every Friday whether the old snapshots can go, and list what would be deleted.",
              "Send the backup report before the Monday standup.",
            ],
            expires_at_ms: IDEAS_END,
          },
        ],
      };
    case "GET /api/ai/learning":
      return learningChoices();
    case "POST /api/ai/learning":
      return saveLearning(body);
    case "GET /api/ai/permissions":
      return permissionChoices();
    case "POST /api/ai/permissions":
      return savePermissions(body);
    case "POST /api/ai/models":
      return modelsFor(body);
    case "POST /api/ai/settings": {
      const saved = saveBotAi(body);
      return saved === null ? refusal(409, "conflict") : saved;
    }
    default:
      return path === HELPER ? helperModel(method, body) : undefined;
  }
}

const workVaults = [
  {
    id: "a".repeat(26),
    label: "Engineering",
    items: [
      {
        id: "b".repeat(26),
        label: "Staging dashboard",
        username: "qa@example.com",
        version: 4,
        website_editable: true,
      },
      {
        id: "c".repeat(26),
        label: "Cloud console",
        username: "cloud-admin",
        version: 7,
        website_editable: true,
      },
      {
        id: "d".repeat(26),
        label: "Build reports",
        username: "builds@example.com",
        version: 1,
      },
    ],
  },
  {
    id: "e".repeat(26),
    label: "Operations",
    items: [
      {
        id: "f".repeat(26),
        label: "Support inbox",
        username: "support@example.com",
        version: 2,
        website_editable: true,
      },
    ],
  },
];

const dashlaneVaults = [
  {
    id: "dashlane",
    label: "Dashlane",
    items: [
      { id: "11111111-2222-4333-8444-AAAAAAAAAAAA", label: "Example team" },
    ],
  },
];

const workFields = [
  { id: "username", label: "Username", kind: "text" },
  { id: "password", label: "Password", kind: "password" },
  { id: "otp", label: "One-time code", kind: "otp" },
];
const editableWorkFields = workFields.map((field) =>
  field.kind === "otp" ? field : { ...field, editable: true },
);

function browseCatalog(
  browse: Browse,
  vaults: typeof workVaults | typeof dashlaneVaults,
) {
  if (browse.action === "test") return { entries: [] };
  if (browse.action === "vaults")
    return { entries: vaults.map(({ id, label }) => ({ id, label })) };
  const vault = vaults.find(({ id }) => id === browse.vault);
  if (!vault) return undefined;
  if (browse.action === "items") return { entries: vault.items };
  if (vault.items.some(({ id }) => id === browse.item))
    return { entries: vaults === workVaults ? editableWorkFields : workFields };
  return undefined;
}

function applyWorkAccess(item: Item, bots: Item["bots"]) {
  item.bots = item.origin || item.desktop ? bots : [];
  item.approval = item.bots?.length === 0 ? "ask" : "auto";
}

function changeVault(
  vault: VaultOverview,
  body: BodyInit | null | undefined,
): unknown {
  if (typeof body !== "string") return undefined;
  const change = JSON.parse(body) as
    | Change
    | {
        op: "browse_provider";
        id: string;
        epoch: number;
        browse: Browse;
      };
  if (change.op === "lock" || change.op === "unlock") {
    if (change.op === "unlock" && change.epoch !== vault.epoch)
      return refusal(409, "conflict");
    vault.locked = change.op === "lock";
    vault.epoch++;
    return vault;
  }
  if (change.op === "delete_item") {
    vault.items = vault.items.filter((item) => item.id !== change.id);
    return vault;
  }
  if (change.op === "revoke_trusted_site") {
    vault.trusted_sites = (vault.trusted_sites ?? []).filter(
      ({ id }) => id !== change.id,
    );
    return vault;
  }
  if (vault.locked || !("epoch" in change) || change.epoch !== vault.epoch)
    return refusal(409, "conflict");
  if (change.op === "edit_provider_item") {
    const { edit } = change;
    const item = workVaults
      .find(({ id }) => id === edit.vault)
      ?.items.find(({ id }) => id === edit.item);
    if (
      !vault.providers.some(
        ({ id, kind }) => id === change.id && kind === "op",
      ) ||
      item?.version !== edit.version
    )
      return refusal(409, "conflict");
    // Simulate a new revision without retaining or reflecting any user input.
    item.version++;
    return vault;
  }
  if (change.op === "browse_provider") {
    const provider = vault.providers.find(({ id }) => id === change.id);
    if (!provider || vault.provider_states[provider.id] === "failed")
      return refusal(503, "unavailable");
    return browseCatalog(
      change.browse,
      provider.kind === "dcli" ? dashlaneVaults : workVaults,
    );
  }
  if (
    change.op === "save_provider" &&
    Object.keys(change.values).length === 0
  ) {
    const provider = vault.providers.find(
      ({ id }) => id === change.provider.id,
    );
    if (!provider) return undefined;
    provider.name = change.provider.name;
    provider.bots = change.provider.bots;
    if (provider.kind === "op") {
      for (const item of vault.items) {
        if (item.provider === provider.id) applyWorkAccess(item, provider.bots);
      }
    }
    return vault;
  }
  return undefined;
}

/**
 * Installs the memory-only RPC and fetch fixtures before any preview UI.
 * No request or socket in this DEV frame reaches a real engine.
 */
export function installFixtureApi(): void {
  // The preview never stores credentials or references.
  const options = new URLSearchParams(window.location.search);
  const catalog = options.get("vault");
  const dashlane: VaultOverview["available"][number] = {
    kind: "dcli",
    node: null,
    fields: [{ id: "token", label: "Service device keys", kind: "api_key" }],
  };
  const login = [
    { id: "username", label: "Email", kind: "email" },
    { id: "password", label: "Password", kind: "password" },
  ] as const;
  const vault: VaultOverview = {
    locked: options.has("locked"),
    epoch: 3,
    key_version: 2,
    protected_bots: [2],
    provider_states: {
      "work-provider": "untested",
      "team-provider": catalog === "partial" ? "failed" : "untested",
    },
    items: [
      {
        id: "work",
        name: "Work email",
        origin: "https://example.com",
        fields: [...login],
        bots: [2],
        approval: "auto",
        desktop: false,
        expires_at: null,
        provider: "work-provider",
      },
      {
        id: "personal",
        name: "Personal email",
        origin: "https://example.com",
        fields: [...login],
        bots: [2],
        approval: "ask",
        desktop: false,
        expires_at: null,
        provider: null,
      },
      {
        id: "ssh",
        name: "Deployment key",
        origin: "",
        fields: [{ id: "key", label: "Private key", kind: "ssh_key" }],
        bots: [2],
        approval: "auto",
        desktop: true,
        expires_at: null,
        provider: null,
      },
    ],
    providers: [
      {
        id: "work-provider",
        name: "Work",
        kind: "op",
        node: null,
        bots: [2],
        fields: [
          { id: "token", label: "Service account token", kind: "concealed" },
        ],
      },
      {
        ...dashlane,
        id: "team-provider",
        name: "Team",
        bots: [2],
      },
    ],
    trusted_sites: [
      {
        id: "trusted-live",
        bot: 2,
        origin: "https://sso.example.org",
        name: "Example team · team@example.com",
        source: "1Password",
      },
      {
        id: "trusted-saved",
        bot: 2,
        origin: "https://login.example.net:8443",
        name: "Work email",
        source: "https://example.com",
      },
    ],
    available: [
      {
        kind: "op",
        node: null,
        fields: [
          { id: "token", label: "Service account token", kind: "concealed" },
        ],
      },
      dashlane,
    ],
    activity: [
      {
        at: Math.floor(Date.now() / 1000),
        bot: 2,
        origin: "https://example.com",
        outcome: "submitted",
      },
      {
        at: Math.floor(Date.now() / 1000) - 60,
        bot: 2,
        origin: "desktop",
        outcome: "submitted",
      },
    ],
  };
  if (catalog === "empty") {
    vault.providers = [];
    vault.items = [];
    vault.trusted_sites = [];
    vault.provider_states = {};
  } else if (catalog === "dcli") {
    vault.providers = vault.providers.filter(({ kind }) => kind === "dcli");
    vault.items = vault.items.filter(({ provider }) => provider === null);
    vault.available = [dashlane];
    delete vault.provider_states["work-provider"];
  }
  const mode = options.get("secret");
  function liveLogin(id: string, name: string, kind = "op"): Item {
    return {
      id: `${kind}:${id}`,
      name: `${name} · ${kind === "dcli" ? "Team" : `${id}@example.com`}`,
      origin: "https://example.com",
      fields: [{ ...login[0], label: "Username" }, login[1]],
      bots: [2],
      approval: "ask",
      desktop: false,
      expires_at: null,
      provider: kind === "dcli" ? "team-provider" : "work-provider",
    };
  }
  // `secret=account…` proposes an account; the suffix picks the lookup's answer.
  const proposes = mode?.startsWith("account") ?? false;
  const requests =
    mode !== null
      ? [
          {
            id: "preview",
            session: 2,
            bot: 2,
            title: "Sign in",
            origin: "https://example.com",
            ...(proposes ? { account: "alex@example.com" } : {}),
            ...(options.has("direct")
              ? { direct: true, next_steps: true }
              : {}),
            fields: login
              .filter(({ id }) => mode !== "account-name" || id === "username")
              .map((field, index) => ({
                ...field,
                ...(options.has("direct")
                  ? {
                      target: `@fill:${String(index + 1)}`,
                      input_type: field.kind,
                      input_name: field.id,
                    }
                  : { target: field.id }),
              })),
            allow_save: mode !== "once",
            live_logins_unavailable:
              mode === "op-unavailable" || mode === "partial" || undefined,
            get items(): Item[] {
              if (mode === "dcli" || mode === "partial")
                return [liveLogin("team", "Example team", "dcli")];
              if (mode === "mixed")
                return [
                  ...vault.items.filter((item) => item.id === "personal"),
                  liveLogin("team", "Example team"),
                  liveLogin("team", "Example team", "dcli"),
                ];
              if (mode === "op" || mode === "op-many") {
                const account = liveLogin("team", "Example team");
                return mode === "op"
                  ? [account]
                  : [account, liveLogin("admin", "Example administrator")];
              }
              if (mode === "op-mixed")
                return [
                  ...vault.items.filter((item) => item.id === "personal"),
                  liveLogin("team", "Example team"),
                ];
              return mode === "match" || mode === "account-saved"
                ? vault.items.filter(
                    (item) =>
                      (item.id === "work" || item.id === "personal") &&
                      item.origin === this.origin &&
                      (item.bots === null || item.bots.includes(this.bot)),
                  )
                : [];
            },
          },
        ]
      : [];
  /** Answers a login lookup only; the preview submits nothing. */
  async function lookUp(body: RequestInit["body"]) {
    if (!requests.length || typeof body !== "string")
      return refusal(503, "unavailable");
    const { action } = JSON.parse(body) as { action: string };
    if (action !== "other_logins") return refusal(503, "unavailable");
    // Long enough to see the card wait.
    await new Promise((resolve) => window.setTimeout(resolve, 1500));
    if (mode === "account-error") return refusal(503, "unavailable");
    const exact = liveLogin("alex", "Example");
    const elsewhere = { ...liveLogin("alex", "Example team"), origin: "" };
    return Response.json({
      items:
        mode === "account-none" || mode === "account-partial"
          ? []
          : mode === "account-many"
            ? [exact, liveLogin("alex.admin", "Example administrator")]
            : mode === "account-other" || !proposes
              ? [elsewhere]
              : [exact],
      unavailable: mode === "account-partial",
    });
  }
  window.fetch = (input, init) => {
    const url = new URL(
      input instanceof Request ? input.url : input,
      window.location.href,
    );
    const method = init?.method ?? "GET";
    if (
      url.origin === window.location.origin &&
      method === "POST" &&
      url.pathname === "/api/vault/requests"
    )
      return lookUp(init?.body);
    if (
      url.origin === window.location.origin &&
      (Object.hasOwn(enabledPreferences, url.pathname) ||
        url.pathname === "/api/inbox/alerts" ||
        (method === "POST" && url.pathname === "/api/chat/archived"))
    ) {
      const result = Object.hasOwn(enabledPreferences, url.pathname)
        ? enabledPreference(method, url.pathname, init?.body)
        : url.pathname === "/api/inbox/alerts"
          ? alerts(method, init?.body)
          : archived(init?.body);
      return Promise.resolve(
        result instanceof Response
          ? result
          : result === undefined
            ? refusal(503, "unavailable")
            : Response.json(result),
      );
    }
    if (method === "POST" && url.pathname === "/api/chat/images") {
      return init?.body instanceof Blob
        ? uploadSlowly(init.body)
        : Promise.resolve(Response.json({ error: "invalid" }, { status: 400 }));
    }
    const image = /^\/api\/chat\/images\/(\d+)\/(\d+)$/u.exec(url.pathname);
    const pictured =
      image === null ? undefined : messageAt(BigInt(image[1] ?? 0));
    const drawn =
      image === null ? undefined : drawing(image[1] ?? "", Number(image[2]));
    if (drawn !== undefined) return drawn;
    if (pictured !== undefined) return imageOf(pictured, Number(image?.[2]));
    // The list asks for it while the preview is still mounting.
    if (url.origin === window.location.origin && url.pathname === "/api/inbox")
      return Promise.resolve().then(() =>
        Response.json(inbox(method, url.pathname, init)),
      );
    const found =
      url.origin !== window.location.origin
        ? undefined
        : method === "POST" && url.pathname === "/api/vault"
          ? changeVault(vault, init?.body)
          : method === "GET" && url.pathname === "/api/vault"
            ? vault
            : method === "GET" && url.pathname === "/api/vault/requests"
              ? { requests }
              : url.pathname.startsWith("/api/ai")
                ? ai(method, url.pathname, init?.body)
                : url.pathname.startsWith("/api/mcp")
                  ? mcp(method, url.pathname, init?.body)
                  : url.pathname === "/api/channels"
                    ? channels(method, init?.body)
                    : url.pathname === INTEGRATIONS_PATH
                      ? integrations(method, init?.body)
                      : url.pathname === "/api/usage"
                        ? usage(method, url.searchParams)
                        : url.pathname === "/api/skills"
                          ? skills(init?.body)
                          : url.pathname === "/api/bots/profile"
                            ? botProfile(init?.body)
                            : url.pathname === "/api/schedules"
                              ? schedules(method, init?.body)
                              : url.pathname.startsWith("/api/acp/")
                                ? work(url.pathname, init?.body)
                                : url.pathname.startsWith("/api/nodes/")
                                  ? nodeUpdate(method, url.pathname)
                                  : url.pathname.startsWith("/api/jobs")
                                    ? jobs(
                                        method,
                                        url.pathname,
                                        url.searchParams,
                                      )
                                    : method === "POST" &&
                                        url.pathname === "/api/manage"
                                      ? manage(init?.body)
                                      : url.pathname === "/api/chat/hidden"
                                        ? hiddenChats(init?.body)
                                        : inbox(method, url.pathname, init);
    return Promise.resolve(
      found === undefined
        ? refusal(503, "unavailable")
        : found instanceof Response
          ? found
          : new Response(JSON.stringify(found), {
              headers: { "Content-Type": "application/json" },
            }),
    );
  };
  installFixtureRpc(window.fetch.bind(window));
}
