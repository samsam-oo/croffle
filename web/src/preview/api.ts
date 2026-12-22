import {
  defaultRules,
  isChat,
  newConfig,
  withOwner,
  type ChannelConfig,
} from "../features/settings/channels";
import type { ExistingAccount } from "../features/settings/integrations";
import { HELD } from "./fixtures";

/**
 * Static stand-in for the engine's JSON API inside the DEV design preview
 * frame: Settings reads fixed AI, approval, MCP server, integration, and
 * OLLO answers, and each signed-in account's made-up model list; the Weekly
 * report chat reads and answers one Gmail account choice, and the helper
 * model and the existing app accounts added stay until the frame reloads;
 * every other request is refused with `503 {"error":"unavailable"}`. Never
 * calls the real `fetch`. The model names are synthetic: real ones only ever
 * come from the CLI.
 */
const AI = {
  accounts: [
    {
      id: 1,
      provider: "codex",
      label: "Work",
      status: "signed_in",
      last_check: 1_797_638_400,
      account_label: "designer@example.com",
    },
    {
      id: 2,
      provider: "claude",
      label: "Personal",
      status: "signed_out",
      last_check: null,
      account_label: null,
    },
    {
      id: 3,
      provider: "claude",
      label: "Studio",
      status: "signed_in",
      last_check: 1_797_638_400,
      account_label: null,
    },
  ],
  bots: [
    // Mixed providers, and the same account again with a smaller model.
    {
      bot_id: 1,
      steps: [
        {
          provider: "codex",
          account_id: 1,
          model: "sample-large",
          effort: "high",
          fast: true,
        },
        {
          provider: "claude",
          account_id: 3,
          model: "sample-deep",
          effort: "max",
        },
        { provider: "codex", account_id: 1, model: "sample-small" },
      ],
    },
    // Its only account is signed out.
    {
      bot_id: 2,
      steps: [{ provider: "claude", account_id: 2, model: "" }],
    },
    // No AI connected yet: the unbound Auto step.
    ...[3, 4, 5, 6].map((id) => ({
      bot_id: id,
      steps: [{ provider: null, account_id: null, model: "" }],
    })),
  ],
};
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
/** Every approval of one policy on the same mode. */
function uniform(mode: "auto" | "manual") {
  return {
    commands: mode,
    computer: mode,
    channels: mode,
    soul: mode,
    skills: mode,
    schedules: mode,
    bots: mode,
  };
}
/** Each bot's approval policy: mixed, all manual, then the default Auto. */
const APPROVALS = {
  bots: [
    {
      bot_id: 1,
      approvals: {
        ...uniform("auto"),
        commands: "manual",
        computer: "manual",
        soul: "manual",
      },
    },
    { bot_id: 2, approvals: uniform("manual") },
    ...[3, 4, 5, 6].map((id) => ({ bot_id: id, approvals: uniform("auto") })),
  ],
};
/**
 * Registered MCP servers: one for a single bot, one for every bot, one for
 * none. The endpoints are reserved example names.
 */
const MCP = {
  servers: [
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
  ],
};
const MCP_OAUTH = {
  enabled: true,
  redirect_uri: "https://engine.example.com/api/mcp/oauth/callback",
  servers: [
    {
      id: "0f1e2d3c4b5a69788796a5b4c3d2e1f0",
      status: "connected",
      pending: false,
      outcome: null,
    },
    {
      id: "a1b2c3d4e5f60718293a4b5c6d7e8f90",
      status: "reconnect",
      pending: false,
      outcome: null,
    },
    {
      id: "5c4b3a2918f7e6d5c4b3a29180f7e6d5",
      status: "none",
      pending: false,
      outcome: null,
    },
  ],
};
interface PreviewAccount {
  id: string;
  profile_id: string;
  app: string;
  label: string;
  identity: string | null;
  status: string;
  bot_ids: readonly number[] | null;
  confirm_bot_ids: readonly number[];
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
      confirm_bot_ids: [],
    },
    {
      id: "app_112233445566778899aabbccddeeff00",
      profile_id: "9f8e7d6c5b4a39281706f5e4d3c2b1a0",
      app: "gmail",
      label: "Personal",
      identity: "designer@example.net",
      status: "connected",
      bot_ids: [1],
      confirm_bot_ids: [],
    },
    {
      id: "app_445566778899aabbccddeeff00112233",
      profile_id: "9f8e7d6c5b4a39281706f5e4d3c2b1a0",
      app: "gmail",
      label: "Newsletters",
      identity: "newsletters@example.net",
      status: "connected",
      bot_ids: [1],
      confirm_bot_ids: [],
    },
    {
      id: "app_2233445566778899aabbccddeeff0011",
      profile_id: "1a2b3c4d5e6f708192a3b4c5d6e7f809",
      app: "github",
      label: "Studio",
      identity: null,
      status: "reconnect",
      bot_ids: null,
      confirm_bot_ids: [],
    },
    {
      id: "app_33445566778899aabbccddeeff001122",
      profile_id: "9f8e7d6c5b4a39281706f5e4d3c2b1a0",
      app: "googlecalendar",
      label: "Old",
      identity: "designer@example.org",
      status: "revocation_failed",
      bot_ids: [],
      confirm_bot_ids: [],
    },
  ],
};
/** Juniper's Gmail accounts in `INTEGRATIONS`, for a search that only reads. */
const CHOICE = {
  id: "preview-gmail-choice",
  session_id: HELD.sessionId,
  bot_id: HELD.botId,
  turn: HELD.turn,
  app: "gmail",
  suggested: "app_00112233445566778899aabbccddeeff",
  multiple: true,
  selected: [] as readonly string[],
  denied: false,
  accounts: INTEGRATIONS.accounts
    .filter(
      (account) =>
        account.app === "gmail" &&
        (account.bot_ids?.includes(HELD.botId) ?? true),
    )
    .map((account) => ({
      id: account.id,
      label: account.label,
      identity: account.identity,
      profile:
        INTEGRATIONS.profiles.find(
          (profile) => profile.id === account.profile_id,
        )?.name ?? "",
      provider: "composio",
    })),
};
/**
 * The sign-ins each project already has, by profile and page: Acme's on two
 * pages, one without an identity, and Home's one that asks for its user ID.
 * New project has none.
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
    ],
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
/** The accounts, with the existing ones added until the frame reloads. */
let accounts: readonly PreviewAccount[] = INTEGRATIONS.accounts;
/** The provider IDs of the existing ones added. */
const added = new Set<string>();

/**
 * Answers the profiles and accounts, the apps and existing accounts of a
 * profile, and adds an existing account, as the engine does.
 */
function integrations(
  method: string,
  body: BodyInit | null | undefined,
): unknown {
  if (method === "GET") {
    return { ...INTEGRATIONS, accounts };
  }
  if (method !== "POST" || typeof body !== "string") {
    return undefined;
  }
  const change = JSON.parse(body) as {
    op: string;
    profile_id?: string;
    search?: string;
    cursor?: string | null;
    id?: string;
    user_id?: string | null;
    label?: string;
    bot_ids?: readonly number[] | null;
  };
  const profileId = change.profile_id ?? "";
  if (change.op === "apps") {
    const search = (change.search ?? "").toLowerCase();
    return {
      apps: APPS.filter(({ name }) => name.toLowerCase().includes(search)),
      next_cursor: null,
    };
  }
  const pages = EXISTING[profileId] ?? [];
  if (change.op === "existing") {
    const page = Number(change.cursor ?? 0);
    return {
      accounts: (pages[page] ?? []).filter(({ id }) => !added.has(id)),
      next_cursor: page + 1 < pages.length ? String(page + 1) : null,
    };
  }
  if (change.op !== "import") {
    return undefined;
  }
  const found = pages.flat().find(({ id }) => id === change.id);
  if (
    found === undefined ||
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
      confirm_bot_ids: [],
      imported: true,
    },
  ];
  return { id };
}

const CHOICES = "/api/integrations/choices";
/** The sample choice with its answer, kept until the frame reloads. */
let choice = CHOICE;

/** Answers the sample choice as the engine does. */
function answer(body: BodyInit | null | undefined): unknown {
  if (typeof body !== "string") {
    return undefined;
  }
  const { selected } = JSON.parse(body) as { selected: readonly string[] };
  choice = { ...choice, selected, denied: selected.length === 0 };
  return { ok: true };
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
 * Channel connections in every state: a Discord bot in use with rules of its
 * own in one channel, a refused Slack bot open to no one, a hook, and an
 * outgoing webhook turned off. Kept, with changes, until the frame reloads.
 */
let connections: readonly PreviewConnection[] = [
  {
    id: connectionId(1),
    revision: 4,
    sponsor: 1,
    identity: "100000000000000001",
    status: "connected",
    config: {
      ...newConfig("discord", "Team server", 1),
      rooms: ["200000000000000001", "200000000000000002"],
      users: ["300000000000000001"],
      roles: ["400000000000000001"],
      grants: [
        { bot: 1, send: true, react: true, read: true },
        { bot: 2, send: true, react: false, read: false },
      ],
      rules: {
        ...defaultRules(),
        receive_only: false,
        reply: "thread",
        threads: "after_mention",
        memory: true,
      },
      overrides: {
        "200000000000000002": {
          ...defaultRules(),
          receive_only: false,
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
    config: newConfig("slack", "Design workspace", 2),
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

const STATIC: Readonly<Record<string, unknown>> = {
  "/api/ai": AI,
  "/api/ai/approvals": APPROVALS,
  "/api/mcp": MCP,
  "/api/mcp/oauth": MCP_OAUTH,
  "/api/hosted": { configured: false, logged_in: false },
};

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

/** Replaces `fetch` in this frame; call before any app UI. */
export function installFixtureApi(): void {
  window.fetch = (input, init) => {
    const url = new URL(
      input instanceof Request ? input.url : input,
      window.location.href,
    );
    const method = init?.method ?? "GET";
    const found =
      url.origin !== window.location.origin
        ? undefined
        : url.pathname === HELPER
          ? helperModel(method, init?.body)
          : url.pathname === "/api/channels"
            ? channels(method, init?.body)
            : url.pathname === INTEGRATIONS_PATH
              ? integrations(method, init?.body)
              : method === "GET"
                ? url.pathname === CHOICES
                  ? { choices: [choice] }
                  : STATIC[url.pathname]
                : method === "POST" && url.pathname === "/api/ai/models"
                  ? modelsFor(init?.body)
                  : method === "POST" && url.pathname === CHOICES
                    ? answer(init?.body)
                    : undefined;
    return Promise.resolve(
      new Response(JSON.stringify(found ?? { error: "unavailable" }), {
        status: found === undefined ? 503 : 200,
        headers: { "Content-Type": "application/json" },
      }),
    );
  };
}
