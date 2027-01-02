import { create } from "@bufbuild/protobuf";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { useState } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { setLocale, t } from "../../i18n";
import { accountLink } from "../../test/links";
import { openOptions, pickOption } from "../../test/select";
import type { ApprovalMode, ApprovalPolicy } from "../ai/approvalPolicy";
import type {
  Bot,
  ChatRoom,
  ChatTree,
  Device,
  NodeInfo,
  TreeChange,
} from "../connection";
import { RequestError } from "../connection/http";
import type { PeopleApi, User } from "../people/types";
import { useTheme } from "../theme/useTheme";
import { AppearancePage } from "./AppearancePage";
import {
  closedConfig,
  isChat,
  noGrant,
  type ChannelConfig,
  type Connection,
} from "./channels";
import { settingsRevisions } from "./revisions";
import { SettingsDialog } from "./SettingsDialog";
import { TelemetryNotice } from "./TelemetryNotice";
import { useNotifications } from "./useNotifications";
import { useTelemetry } from "./useTelemetry";

/** Not a real key; only proves which device the requests belong to. */
const KEY = "fake-device-key-for-tests-only";

interface Call {
  method: string;
  path: string;
  body: unknown;
}

/** An in-memory engine for the telemetry routes and what the pages read. */
const server = {
  telemetry: null as {
    enabled: boolean;
    asked: boolean;
    configured: boolean;
  } | null,
  /** Settled before a telemetry choice is answered, when set. */
  hold: null as Promise<void> | null,
  /** Telemetry choices still to refuse with a server error. */
  failures: 0,
  autoOrganize: true,
  securityAlerts: false,
  /** What GET /api/ai answers: accounts and each bot's model order. */
  ai: { accounts: [] as unknown[], bots: [] as unknown[] },
  /** What GET /api/ai/approvals answers: each bot's approval policy. */
  approvals: { bots: [] as { bot_id: number; approvals: unknown }[] },
  /** What GET /api/ai/asking answers: each bot's asking mode. */
  asking: { bots: [] as unknown[] },
  /** What GET /api/ai/learning answers: what each bot learns. */
  learning: { bots: [] as unknown[] },
  /** What GET /api/ai/permissions answers: what each bot may do in the app. */
  permissions: { bots: [] as unknown[] },
  /** A deletion can be held or refused before a retry. */
  deletion: null as Promise<Response> | null,
  /** What GET /api/federation answers; an applied policy replaces it. */
  federation: {} as Record<string, unknown>,
  /** Refusals of the next federation policies, in order. */
  refuseFederation: [] as Response[],
  /** The apps POST /api/connect answers, by bot. */
  grants: new Map<number, unknown[]>(),
  /** What GET /api/channels answers; a save replaces a config. */
  channels: [] as Connection[],
  /** Refuses every channel change while set. */
  refuseChannels: false,
  calls: [] as Call[],
};

function json(status: number, value: unknown): Response {
  return new Response(JSON.stringify(value), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

async function handle(path: string, init: RequestInit): Promise<Response> {
  const headers = new Headers(init.headers);
  if (headers.get("Authorization") !== `Bearer ${KEY}` || path.includes(KEY)) {
    return json(401, { error: "unauthorized" });
  }
  const method = init.method ?? "GET";
  // The app only sends JSON objects.
  const body =
    typeof init.body === "string"
      ? (JSON.parse(init.body) as Record<string, unknown>)
      : null;
  server.calls.push({ method, path, body });
  const route = `${method} ${path}`;
  if (route.includes("/api/telemetry") && server.telemetry === null) {
    return new Response("Not Found", { status: 404 });
  }
  const telemetry = server.telemetry ?? {
    enabled: false,
    asked: false,
    configured: false,
  };
  switch (route) {
    case "GET /api/chat/auto-organize":
      return json(200, { enabled: server.autoOrganize });
    case "POST /api/chat/auto-organize":
      server.autoOrganize = body?.["enabled"] === true;
      return json(200, { enabled: server.autoOrganize });
    case "GET /api/notifications/security":
      return json(200, { enabled: server.securityAlerts });
    case "POST /api/notifications/security":
      server.securityAlerts = body?.["enabled"] === true;
      return json(200, { enabled: server.securityAlerts });
    case "POST /api/chat/archived":
      return json(200, { chats: [], next: null });
    case "GET /api/inbox/alerts":
      return json(200, {
        important: true,
        replies: true,
        scheduled: false,
        phone_after: 3,
        chats: {},
      });
    case "GET /api/links":
      return json(200, { links: [] });
    case "GET /api/telemetry":
      return json(200, telemetry);
    case "GET /api/federation":
      return json(200, server.federation);
    case "POST /api/federation": {
      const refusal = server.refuseFederation.shift();
      if (refusal !== undefined) return refusal;
      const { enabled, domain, allowed, blocked } = body ?? {};
      server.federation = { enabled, domain, allowed, blocked };
      return json(200, server.federation);
    }
    case "POST /api/telemetry": {
      await server.hold;
      if (server.failures > 0) {
        server.failures -= 1;
        return json(500, { error: "internal" });
      }
      if (body?.["first"] !== true || !telemetry.asked) {
        server.telemetry = {
          ...telemetry,
          enabled: body?.["enabled"] === true,
          asked: true,
        };
      }
      return json(200, server.telemetry);
    }
    case "POST /api/telemetry/report":
      return json(200, { sent: telemetry.enabled });
    case "GET /api/vault":
      return json(200, {
        locked: false,
        epoch: 0,
        key_version: 1,
        provider_states: {},
        protected_bots: [],
        items: [],
        providers: [],
        activity: [],
        available: [],
      });
    case "POST /api/bots/profile":
      return body?.["op"] === "proxy"
        ? json(200, { server: "", username: "", has_password: false })
        : json(400, { error: "invalid" });
    case "POST /api/bots/delete":
      return server.deletion ?? json(200, { ok: true });
    case "GET /api/ai":
      return json(200, server.ai);
    case "GET /api/ai/approvals":
      return json(200, server.approvals);
    case "POST /api/ai/approvals":
      // Kept, as the app reads the policies again after each write.
      server.approvals = {
        bots: server.approvals.bots.map((entry) =>
          entry.bot_id === body?.["bot_id"]
            ? { bot_id: entry.bot_id, approvals: body["approvals"] }
            : entry,
        ),
      };
      return json(200, { ok: true });
    case "GET /api/channels":
      return json(200, { enabled: true, connections: server.channels });
    case "POST /api/channels":
      return saveChannel(body);
    case "GET /api/ai/asking":
      return json(200, server.asking);
    case "POST /api/ai/asking/answers":
      return json(200, { answers: [], total: 0, next: null });
    case "GET /api/ai/images":
      return json(200, {
        bots: server.approvals.bots.map(({ bot_id: id }) => ({
          bot_id: id,
          images: { mode: "auto" },
        })),
      });
    case "GET /api/ai/dreams":
      return json(200, { bots: [] });
    case "GET /api/ai/learning":
      return json(200, server.learning);
    case "GET /api/ai/permissions":
      return json(200, server.permissions);
    case "GET /api/ai/helper":
      return json(200, { account_id: null, model: "" });
    case "GET /api/mcp":
      return json(200, { servers: [] });
    case "GET /api/mcp/oauth":
      return json(200, {
        enabled: true,
        redirect_uri: "https://engine.example.com/api/mcp/oauth/callback",
        servers: [],
      });
    case "GET /api/integrations":
      return json(200, { enabled: true, profiles: [], accounts: [] });
    case "POST /api/connect":
      return isConnectRead(body)
        ? json(200, {
            url: "https://engine.example.com/mcp",
            grants: server.grants.get(body.bot_id) ?? [],
            items: [],
          })
        : json(400, { error: "invalid" });
    default:
      return json(404, { error: "not_found" });
  }
}

/** Stores a changed config, unless another change came first. */
function saveChannel(body: Record<string, unknown> | null): Response {
  const stored = server.channels.find(({ id }) => id === body?.["id"]);
  if (
    server.refuseChannels ||
    body?.["op"] !== "save" ||
    stored === undefined
  ) {
    return json(400, { error: "invalid" });
  }
  if (stored.revision !== body["revision"]) {
    return json(409, { error: "conflict" });
  }
  server.channels = server.channels.map((entry) =>
    entry === stored
      ? {
          ...entry,
          config: body["config"] as ChannelConfig,
          revision: entry.revision + 1,
        }
      : entry,
  );
  return json(200, { enabled: true, connections: server.channels });
}

function reports(): unknown[] {
  return server.calls
    .filter((call) => call.path === "/api/telemetry/report")
    .map((call) => call.body);
}

/** Whether `body` only reads a bot's connected apps: exactly `op` "get". */
function isConnectRead(
  body: unknown,
): body is { readonly op: "get"; readonly bot_id: number } {
  return (
    typeof body === "object" &&
    body !== null &&
    Object.keys(body).length === 2 &&
    "op" in body &&
    body.op === "get" &&
    "bot_id" in body &&
    typeof body.bot_id === "number"
  );
}

/** Every POST except the engine's read-only queries. */
function writes(): Call[] {
  return server.calls.filter(
    (call) =>
      call.method === "POST" &&
      call.path !== "/api/chat/archived" &&
      call.path !== "/api/ai/asking/answers" &&
      !(
        call.path === "/api/bots/profile" &&
        (call.body as Record<string, unknown> | null)?.["op"] === "proxy"
      ) &&
      !(call.path === "/api/connect" && isConnectRead(call.body)),
  );
}

function choices(): unknown[] {
  return server.calls
    .filter((call) => call.method === "POST" && call.path === "/api/telemetry")
    .map((call) => call.body);
}

function crash() {
  act(() => {
    window.dispatchEvent(
      new ErrorEvent("error", { message: "secret detail at line 7" }),
    );
    window.dispatchEvent(new Event("unhandledrejection"));
  });
}

/** This browser is device 7, beside a node and a phone. */
const DEVICES: readonly Device[] = [
  {
    id: 7,
    kind: "device",
    paired_at: 1_767_225_600_000,
    last_ip: "192.0.2.7",
    client: "Chrome on macOS",
    last_connected_at: 1_767_229_200_000,
  },
  {
    id: 8,
    kind: "node",
    hostname: "studio.local",
    paired_at: 1_767_225_600_000,
    last_ip: "2001:db8::8",
    client: null,
    last_connected_at: 1_767_229_200_000,
  },
  {
    id: 9,
    kind: "device",
    paired_at: 1_767_139_200_000,
    last_ip: "198.51.100.9",
    client: "Safari on iPhone",
    last_connected_at: 1_767_190_000_000,
  },
];

const revoked: number[] = [];

function Harness({
  revision = 0n,
  people = null,
  bots = [],
  botId,
  tree,
  changeTree,
  online = true,
  nodes = [],
  engineKey = KEY,
  channelsRevision = 0n,
}: {
  readonly nodes?: readonly NodeInfo[];
  readonly people?: PeopleApi | null;
  /** Empty until the device's stored key is read. */
  readonly engineKey?: string;
  readonly revision?: bigint;
  readonly channelsRevision?: bigint;
  readonly bots?: readonly Bot[];
  /** The bot the chat shows. */
  readonly botId?: number;
  readonly tree?: ChatTree;
  readonly changeTree?: (change: TreeChange) => Promise<number>;
  readonly online?: boolean;
}) {
  const telemetry = useTelemetry(KEY, true, revision);
  const notifications = useNotifications(KEY, true);
  const { choice, chooseTheme } = useTheme();
  return (
    <>
      <TelemetryNotice telemetry={telemetry} />
      <SettingsDialog
        telemetry={telemetry}
        people={people}
        notifications={notifications}
        engineKey={engineKey}
        bots={bots}
        aiRevision={0n}
        approvalsRevision={0n}
        askingRevision={0n}
        learningRevision={0n}
        imagesRevision={0n}
        permissionsRevision={0n}
        mcpRevision={0n}
        integrationsRevision={0n}
        channelsRevision={channelsRevision}
        botId={botId}
        theme={choice}
        onChooseTheme={chooseTheme}
        nodesEngine={{
          status: online ? "online" : "offline",
          error: null,
          key: KEY,
          nodes,
          devices: DEVICES,
          grant: vi.fn(),
          revoke: vi.fn(),
        }}
        deviceProps={{
          devices: DEVICES,
          currentId: 7,
          onRevoke: (id) => {
            revoked.push(id);
          },
          disabled: false,
        }}
        tree={tree}
        changeTree={changeTree}
        online={online}
      />
    </>
  );
}

function question() {
  return screen.findByRole("region", {
    name: "Share usage and crash reports?",
  });
}

/** Opens Settings, then the page with this rail name when given. */
async function openSettings(user: UserEvent, page?: string) {
  await user.click(screen.getByRole("button", { name: "Settings" }));
  const dialog = await screen.findByRole("region", { name: "Settings" });
  if (page !== undefined) {
    await user.click(within(dialog).getByRole("button", { name: page }));
  }
  return dialog;
}

function uniform(mode: ApprovalMode): ApprovalPolicy {
  return {
    commands: mode,
    mcp: mode,
    mcp_setup: mode,
    computer: mode,
    channels: mode,
    soul: mode,
    skills: mode,
    schedules: mode,
    bots: mode,
    manage: mode,
  };
}

/** Searches Settings for `words` in place of what was searched before. */
async function searchFor(user: UserEvent, dialog: HTMLElement, words: string) {
  const search = within(dialog).getByRole("searchbox", {
    name: "Search settings",
  });
  await user.clear(search);
  await user.paste(words);
}

/** The sidebar or phone's list of settings. */
function sections(dialog: HTMLElement) {
  return within(dialog).getByRole("navigation", { name: "Settings sections" });
}

/** The first step of Bot settings: every bot, one row each. */
function botsList(dialog: HTMLElement) {
  return within(dialog).getByRole("list", { name: "Bots" });
}

/** Opens a bot's settings from the list of bots, on either layout. */
async function openBot(user: UserEvent, name: string) {
  const dialog = await openSettings(user, "Bot settings");
  await chooseBot(user, dialog, name);
  return dialog;
}

/** Goes to the list of bots, from a bot's page or any other, and opens one. */
async function chooseBot(user: UserEvent, dialog: HTMLElement, name: string) {
  const all = within(dialog).queryByRole("button", { name: "All bots" });
  if (all !== null) await user.click(all);
  else if (within(dialog).queryByRole("list", { name: "Bots" }) === null) {
    await user.click(
      within(sections(dialog)).getByRole("button", { name: "Bot settings" }),
    );
  }
  await user.click(within(botsList(dialog)).getByRole("button", { name }));
  await within(dialog).findByRole("region", { name });
}

/** A tab of the bot's page, by its whole name. */
function botTab(dialog: HTMLElement, name: string) {
  return within(
    within(dialog).getByRole("tablist", { name: "Bot settings" }),
  ).getByRole("tab", { name });
}

/** Chooses a tab of the bot's page; returns what it shows. */
async function openTab(user: UserEvent, dialog: HTMLElement, name: string) {
  await user.click(botTab(dialog, name));
  expect(botTab(dialog, name)).toHaveAttribute("aria-selected", "true");
  return within(dialog).getByRole("tabpanel", { name });
}

/** One unbound step: the model order of a bot not yet connected. */
const UNBOUND = { provider: null, account_id: null, model: "" };

const BOTS: readonly Bot[] = [
  { id: 1, name: "Helper", sessionId: 11n },
  { id: 2, name: "Second", sessionId: 12n },
];

function reportsSwitch() {
  return screen.findByRole("switch", { name: "Send usage and crash reports" });
}

beforeEach(() => {
  server.telemetry = { enabled: true, asked: false, configured: true };
  server.hold = null;
  server.failures = 0;
  server.autoOrganize = true;
  server.securityAlerts = false;
  server.ai = { accounts: [], bots: [] };
  server.approvals = { bots: [] };
  server.learning = { bots: [] };
  server.permissions = { bots: [] };
  server.deletion = null;
  server.federation = {
    enabled: false,
    domain: "",
    allowed: [],
    blocked: ["blocked.example.com"],
  };
  server.refuseFederation = [];
  server.grants.clear();
  server.channels = [];
  server.refuseChannels = false;
  server.calls = [];
  revoked.length = 0;
  localStorage.clear();
  vi.stubGlobal(
    "fetch",
    vi.fn((path: string, init: RequestInit) => handle(path, init)),
  );
});

describe("first-use question", () => {
  it("starts checked and reports nothing before the answer", async () => {
    render(<Harness />);

    const notice = await question();
    expect(
      within(notice).getByRole("checkbox", {
        name: "Send usage and crash reports",
      }),
    ).toBeChecked();
    crash();
    await act(() => Promise.resolve());
    expect(reports()).toEqual([]);
  });

  it("keeps reports on, then sends only fixed kinds", async () => {
    const user = userEvent.setup();
    render(<Harness />);

    await user.click(
      within(await question()).getByRole("button", { name: "Save choice" }),
    );

    expect(choices()).toEqual([{ enabled: true, first: true }]);
    await waitFor(() => {
      expect(reports()).toEqual([{ kind: "app_open" }]);
    });
    expect(
      screen.queryByRole("region", { name: "Share usage and crash reports?" }),
    ).not.toBeInTheDocument();

    crash();
    crash();
    await waitFor(() => {
      expect(reports()).toEqual([{ kind: "app_open" }, { kind: "app_crash" }]);
    });
    expect(JSON.stringify(server.calls)).not.toContain("secret");
  });

  it("opts out without sending anything", async () => {
    const user = userEvent.setup();
    render(<Harness />);

    const notice = await question();
    await user.click(within(notice).getByRole("checkbox"));
    await user.click(
      within(notice).getByRole("button", { name: "Save choice" }),
    );

    expect(choices()).toEqual([{ enabled: false, first: true }]);
    await waitFor(() => {
      expect(
        screen.queryByRole("region", {
          name: "Share usage and crash reports?",
        }),
      ).not.toBeInTheDocument();
    });
    crash();
    await act(() => Promise.resolve());
    expect(reports()).toEqual([]);
  });

  it("never overrides an answer another device gave meanwhile", async () => {
    const user = userEvent.setup();
    render(<Harness />);

    const notice = await question();
    server.telemetry = { enabled: false, asked: true, configured: true };
    await user.click(
      within(notice).getByRole("button", { name: "Save choice" }),
    );

    await waitFor(() => {
      expect(
        screen.queryByRole("region", {
          name: "Share usage and crash reports?",
        }),
      ).not.toBeInTheDocument();
    });
    expect(server.telemetry).toEqual({
      enabled: false,
      asked: true,
      configured: true,
    });
    await openSettings(user);
    expect(await reportsSwitch()).not.toBeChecked();
    crash();
    await act(() => Promise.resolve());
    expect(reports()).toEqual([]);
  });

  it("stays out of the way when the engine has no telemetry routes", async () => {
    server.telemetry = null;
    const user = userEvent.setup();
    render(<Harness />);

    const dialog = await openSettings(user);
    expect(
      await within(dialog).findByText("Not available from this engine."),
    ).toBeInTheDocument();
    expect(await reportsSwitch()).toBeDisabled();
    expect(
      screen.queryByRole("region", { name: "Share usage and crash reports?" }),
    ).not.toBeInTheDocument();
    crash();
    expect(reports()).toEqual([]);
  });
});

describe("settings", () => {
  it("stops crash reports at once when opting out later", async () => {
    server.telemetry = { enabled: true, asked: true, configured: true };
    const user = userEvent.setup();
    render(<Harness />);
    await waitFor(() => {
      expect(reports()).toEqual([{ kind: "app_open" }]);
    });

    let release: () => void = () => undefined;
    server.hold = new Promise<void>((resolve) => {
      release = resolve;
    });
    await openSettings(user);
    const toggle = await reportsSwitch();
    await waitFor(() => {
      expect(toggle).toBeChecked();
    });
    await user.click(toggle);

    // The engine has not answered yet.
    expect(toggle).not.toBeChecked();
    crash();
    release();
    await waitFor(() => {
      expect(choices()).toEqual([{ enabled: false }]);
    });
    expect(server.telemetry).toMatchObject({ enabled: false });
    expect(reports()).toEqual([{ kind: "app_open" }]);
  });

  it("follows an opt-out from another tab", async () => {
    server.telemetry = { enabled: true, asked: true, configured: true };
    render(<Harness />);
    await waitFor(() => {
      expect(reports()).toEqual([{ kind: "app_open" }]);
    });

    server.telemetry = { enabled: false, asked: true, configured: true };
    const other = new BroadcastChannel("croffle-telemetry");
    other.postMessage(false);
    other.close();
    await waitFor(() => {
      expect(
        server.calls.filter((call) => call.path === "/api/telemetry"),
      ).toHaveLength(2);
    });
    crash();
    await act(() => Promise.resolve());
    expect(reports()).toEqual([{ kind: "app_open" }]);
  });

  it("follows an opt-out from another device", async () => {
    server.telemetry = { enabled: true, asked: true, configured: true };
    const { rerender } = render(<Harness />);
    await waitFor(() => {
      expect(reports()).toEqual([{ kind: "app_open" }]);
    });

    server.telemetry = { enabled: false, asked: true, configured: true };
    rerender(<Harness revision={9n} />);
    await waitFor(() => {
      expect(
        server.calls.filter((call) => call.path === "/api/telemetry"),
      ).toHaveLength(2);
    });
    crash();
    await act(() => Promise.resolve());
    expect(reports()).toEqual([{ kind: "app_open" }]);
  });

  it("tracks the newest telemetry, AI setting, approval policy, asking mode, learning, permission, and AI run changes", () => {
    const event = (cursor: bigint, kind: string, text: string) =>
      create(EventSchema, { cursor, kind, text, actorId: 1n });

    expect(
      settingsRevisions([
        event(1n, "settings_changed", "telemetry"),
        event(2n, "settings_changed", "bot.4.ai"),
        event(3n, "settings_changed", "channels"),
        event(4n, "user", "telemetry"),
        event(5n, "settings_changed", "ai.default"),
        event(6n, "settings_changed", "bot.x.ai"),
        event(7n, "ai_failed", "unauthorized"),
        event(8n, "ai_fallback", "claude:4"),
        event(9n, "assistant", "ai_failed"),
        event(10n, "settings_changed", "bot.4.approvals"),
        event(11n, "settings_changed", "bot.x.approvals"),
        event(12n, "settings_changed", "bot.4.approvals.extra"),
        event(13n, "user", "bot.5.approvals"),
        event(14n, "settings_changed", "bot.4.learning"),
        event(15n, "settings_changed", "bot.x.learning"),
        event(16n, "settings_changed", "bot.4.learning.extra"),
        event(17n, "user", "bot.5.learning"),
        event(18n, "settings_changed", "bot.4.asking"),
        event(19n, "settings_changed", "bot.x.asking"),
        event(20n, "settings_changed", "bot.4.asking.extra"),
        event(21n, "user", "bot.5.asking"),
        event(22n, "settings_changed", "bot.4.permissions"),
        event(23n, "settings_changed", "bot.x.permissions"),
        event(24n, "settings_changed", "bot.4.permissions.extra"),
        event(25n, "user", "bot.5.permissions"),
        event(26n, "settings_changed", "bot.4.images"),
        event(27n, "settings_changed", "bot.4.images.extra"),
      ]),
    ).toEqual({
      images: 26n,
      telemetry: 1n,
      ai: 5n,
      aiRuns: 8n,
      approvals: 10n,
      asking: 18n,
      learning: 14n,
      permissions: 22n,
      mcp: 0n,
      integrations: 0n,
      channels: 0n,
    });
    // A policy change is not a model order change, nor the other way round.
    expect(
      settingsRevisions([
        event(1n, "settings_changed", "bot.2.approvals"),
        event(2n, "settings_changed", "bot.2.ai"),
      ]),
    ).toEqual({
      images: 0n,
      telemetry: 0n,
      ai: 2n,
      aiRuns: 0n,
      approvals: 1n,
      asking: 0n,
      learning: 0n,
      permissions: 0n,
      mcp: 0n,
      integrations: 0n,
      channels: 0n,
    });
    expect(settingsRevisions([])).toEqual({
      images: 0n,
      telemetry: 0n,
      ai: 0n,
      aiRuns: 0n,
      approvals: 0n,
      asking: 0n,
      learning: 0n,
      permissions: 0n,
      mcp: 0n,
      integrations: 0n,
      channels: 0n,
    });
  });

  it("offers tab alerts over HTTP without registering for push", async () => {
    const user = userEvent.setup();
    render(<Harness />);
    const dialog = await openSettings(user, "Notifications");
    const alerts = within(
      within(dialog).getByRole("region", { name: "Notifications" }),
    );
    expect(alerts.getByText(/while this tab is open/)).toBeVisible();
    expect(
      alerts.getByRole("switch", {
        name: "Notify this device",
      }),
    ).not.toBeChecked();
    expect(
      await alerts.findByRole("switch", {
        name: "Security · key-read alerts",
      }),
    ).not.toBeChecked();
    expect(
      server.calls
        .filter((call) => call.path.startsWith("/api/notifications"))
        .map(({ method, path }) => ({ method, path })),
    ).toEqual([{ method: "GET", path: "/api/notifications/security" }]);
  });

  it("retries a failed report choice from the setting", async () => {
    server.telemetry = { enabled: true, asked: true, configured: true };
    server.failures = 1;
    const user = userEvent.setup();
    render(<Harness />);
    await openSettings(user);
    const toggle = await reportsSwitch();
    await waitFor(() => {
      expect(toggle).toBeChecked();
    });

    await user.click(toggle);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Could not save the choice.",
    );
    await user.click(screen.getByRole("button", { name: "Try again" }));

    await waitFor(() => {
      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    });
    expect(choices()).toEqual([{ enabled: false }, { enabled: false }]);
    expect(server.telemetry).toMatchObject({ enabled: false });
    expect(toggle).not.toBeChecked();
  });
});

describe("server membership", () => {
  function directory(role: User["role"]): PeopleApi {
    const me = {
      id: "self",
      username: "river",
      name: "River",
      role,
      avatar: "",
      status: "",
      suspended: false,
    };
    const guest: User = {
      ...me,
      id: "guest",
      username: "sky",
      name: "Sky",
      role: "member",
    };
    const admin: User = {
      ...me,
      id: "admin",
      username: "ash",
      name: "Ash",
      role: "admin",
    };
    return {
      accounts: {
        me,
        members: role === "member" ? [] : [me, guest, admin],
        can_invite: role !== "member",
      },
      contacts: [],
      busy: false,
      account: vi.fn<PeopleApi["account"]>().mockResolvedValue({}),
      roster: vi.fn(),
      social: vi.fn(),
    };
  }

  it("keeps administration and room invitations out of member settings and search", async () => {
    const user = userEvent.setup();
    render(<Harness people={directory("member")} />);
    const dialog = await openSettings(user, "Devices");
    expect(
      within(dialog).queryByRole("button", { name: "Members" }),
    ).toBeNull();
    expect(within(dialog).queryByText("Administration")).toBeNull();
    await searchFor(user, dialog, "invite member");
    expect(
      within(dialog).getByText("No settings match “invite member”."),
    ).toBeVisible();
    for (const query of ["invitation", "초대", "join room", "federation"]) {
      await searchFor(user, dialog, query);
      expect(
        within(dialog).getByText(`No settings match “${query}”.`),
      ).toBeVisible();
    }
  });

  it("applies the address and both domain lists atomically and keeps the domain editable", async () => {
    const user = userEvent.setup();
    const view = render(<Harness people={directory("admin")} />);
    const dialog = await openSettings(user);
    await searchFor(user, dialog, "blocked domains");
    expect(
      within(dialog).getByText("Administration › Federation"),
    ).toBeVisible();
    await user.keyboard("{Enter}");
    expect(window.location.pathname).toBe(
      "/settings/federation/items/federation",
    );
    const toggle = await screen.findByRole("switch", {
      name: "Enable federation",
    });
    const page = within(screen.getByRole("region", { name: "Federation" }));
    expect(page.queryByRole("textbox")).toBeNull();
    expect(page.queryByRole("button", { name: "Apply policy" })).toBeNull();
    await user.click(toggle);
    const domain = page.getByRole("textbox", { name: "Public domain" });
    const access = page.getByRole("button", { name: /^Domain access/u });
    expect(access).toHaveAccessibleName("Domain access 1 blocked");
    expect(page.queryByRole("textbox", { name: "Allowed domains" })).toBeNull();
    const apply = page.getByRole("button", { name: "Apply policy" });
    await user.type(domain, "https://chat.example.com");
    await user.click(apply);
    expect(page.getByRole("alert")).toHaveTextContent(/lowercase domain/u);
    await user.clear(domain);
    await user.type(domain, "chat.example.com");
    await user.click(access);
    const blocked = page.getByRole("textbox", { name: "Blocked domains" });
    expect(blocked).toHaveValue("blocked.example.com");
    await user.type(
      page.getByRole("textbox", { name: "Allowed domains" }),
      "one.example.com{Enter}two.example.com",
    );
    await user.type(blocked, "{Enter}two.example.com");
    expect(writes()).toEqual([]);
    await user.click(apply);
    expect(await page.findByRole("status")).toHaveTextContent("Saved");
    expect(access).toHaveAccessibleName("Domain access 2 allowed · 2 blocked");
    expect(access).toHaveAttribute("aria-expanded", "false");
    expect(writes()).toEqual([
      {
        path: "/api/federation",
        method: "POST",
        body: {
          enabled: true,
          domain: "chat.example.com",
          allowed: ["one.example.com", "two.example.com"],
          blocked: ["blocked.example.com", "two.example.com"],
        },
      },
    ]);
    expect(domain).toBeEnabled();
    expect(domain).toHaveValue("chat.example.com");
    expect(page.queryByRole("button", { name: "Apply policy" })).toBeNull();
    await user.click(toggle);
    await user.click(page.getByRole("button", { name: "Apply policy" }));
    expect(await page.findByRole("status")).toHaveTextContent("Saved");
    expect(toggle).not.toBeChecked();
    expect(writes().at(-1)?.body).toEqual({
      enabled: false,
      domain: "chat.example.com",
      allowed: ["one.example.com", "two.example.com"],
      blocked: ["blocked.example.com", "two.example.com"],
    });
    expect(domain).toBeEnabled();
    view.rerender(<Harness people={directory("member")} />);
    expect(domain).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Federation" })).toBeNull();
    expect(window.location.pathname).not.toContain("/settings/federation");
  });

  /** Opens Federation with an activated domain and types another one. */
  async function changeDomain(user: UserEvent, enabled = true) {
    server.federation = {
      enabled,
      domain: "old.example.com",
      allowed: [],
      blocked: [],
    };
    render(<Harness people={directory("owner")} />);
    await openSettings(user, "Federation");
    const domain = await screen.findByRole("textbox", {
      name: "Public domain",
    });
    expect(domain).toHaveValue("old.example.com");
    await user.clear(domain);
    await user.type(domain, "new.example.com");
    await user.click(screen.getByRole("button", { name: "Apply policy" }));
    return domain;
  }
  const changed = {
    enabled: true,
    domain: "new.example.com",
    allowed: [],
    blocked: [],
    from: "old.example.com",
  };

  it.each([true, false])(
    "changes the domain without a question when nothing is lost (enabled: %s)",
    async (enabled) => {
      const domain = await changeDomain(userEvent.setup(), enabled);
      expect(await screen.findByText("Saved")).toBeVisible();
      expect(screen.queryByText("Change the domain?")).toBeNull();
      expect(domain).toHaveValue("new.example.com");
      expect(writes().map(({ body }) => body)).toEqual([
        { ...changed, enabled },
      ]);
    },
  );

  it("asks before a new domain ends relations, and cancelling changes nothing", async () => {
    const user = userEvent.setup();
    const inUse = (friends: number, requests: number, chats: number) =>
      json(409, { error: "domain_in_use", friends, requests, chats });
    server.refuseFederation = [inUse(3, 0, 2), inUse(1, 1, 0)];
    const domain = await changeDomain(user);
    const question = { name: "Change the domain?" };
    let dialog = await screen.findByRole("dialog", question);
    expect(dialog).toHaveAccessibleDescription(
      "3 friends on other servers must be added again and 2 shared chats close. Messages stay.",
    );
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog", question)).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(domain).toHaveValue("new.example.com");

    await user.click(screen.getByRole("button", { name: "Apply policy" }));
    dialog = await screen.findByRole("dialog", question);
    expect(dialog).toHaveAccessibleDescription(
      "1 friend on another server must be added again and 1 friend request is withdrawn.",
    );
    expect(writes().map(({ body }) => body)).toEqual([changed, changed]);
    await user.click(
      within(dialog).getByRole("button", { name: "Change domain" }),
    );
    expect(await screen.findByText("Saved")).toBeVisible();
    expect(screen.queryByRole("dialog", question)).toBeNull();
    expect(writes().at(-1)?.body).toEqual({ ...changed, confirm: true });
    expect(screen.queryByRole("button", { name: "Apply policy" })).toBeNull();
  });

  it.each([
    [409, "conflict", /changed elsewhere\. Reopen Federation/u],
    [403, "forbidden", /Only an owner or admin/u],
    [503, "unavailable", /Could not confirm the change/u],
  ])(
    "keeps the typed domain when the engine answers %i",
    async (status, code, message) => {
      server.refuseFederation = [json(status, { error: code })];
      const domain = await changeDomain(userEvent.setup());
      expect(await screen.findByRole("alert")).toHaveTextContent(message);
      expect(screen.queryByText("Change the domain?")).toBeNull();
      expect(domain).toHaveValue("new.example.com");
    },
  );

  it("discards a first activation cancelled before applying", async () => {
    const user = userEvent.setup();
    render(<Harness people={directory("owner")} />);
    await openSettings(user, "Federation");
    const toggle = await screen.findByRole("switch", {
      name: "Enable federation",
    });
    await user.click(toggle);
    await user.type(
      screen.getByRole("textbox", { name: "Public domain" }),
      "draft.example.com",
    );
    await user.click(toggle);
    expect(screen.queryByRole("button", { name: "Apply policy" })).toBeNull();
    expect(
      screen.queryByRole("button", { name: /^Domain access/u }),
    ).toBeNull();
    await user.click(toggle);
    expect(screen.getByRole("textbox", { name: "Public domain" })).toHaveValue(
      "",
    );
    expect(writes()).toEqual([]);
  });

  it("lets a member find device pairing without issuing a link until they ask", async () => {
    const user = userEvent.setup();
    const member = directory("member");
    const token = "ab".repeat(32);
    vi.mocked(member.account).mockResolvedValueOnce({
      token,
      link: accountLink(),
    });
    render(<Harness people={member} />);
    const dialog = await openSettings(user, "Devices");
    const settings = within(dialog);
    const action = { name: "Pair another device" };
    expect(settings.getByRole("button", action)).toBeVisible();

    await user.click(settings.getByRole("button", { name: "General" }));
    await searchFor(user, dialog, "pair another device");
    await user.keyboard("{Enter}");
    expect(
      await settings.findByRole("region", { name: "Devices" }),
    ).toBeVisible();
    const pair = settings.getByRole("button", action);
    expect(pair).toBeVisible();
    expect(member.account).not.toHaveBeenCalled();

    await user.click(pair);
    expect(member.account).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Create link" }));
    const qr = await screen.findByRole("img", {
      name: "Device pairing QR code",
    });
    const link = screen.getByRole("textbox", { name: "Pairing link" });
    expect(qr).toBeVisible();
    expect(screen.getByRole("heading", { name: /@river/u })).toBeVisible();
    expect(link).toHaveValue(`${window.location.origin}/#pair=${token}`);
    expect(member.account).toHaveBeenCalledExactlyOnceWith({
      op: "pair",
      expiry: "5m",
      reusable: false,
    });
    expect(window.location.href).not.toContain(token);
    expect(
      JSON.stringify([window.history.state, localStorage, sessionStorage]),
    ).not.toContain(token);

    await user.click(screen.getByRole("button", { name: "Done" }));
    expect(qr).not.toBeInTheDocument();
    expect(link).not.toBeInTheDocument();
    expect(settings.getByRole("button", action)).toBeEnabled();
    expect(revoked).toEqual([]);
    expect(writes()).toEqual([]);
  });

  it("offers a member invitation as a link without a device pairing QR", async () => {
    const user = userEvent.setup();
    const owner = directory("owner");
    const token = "e".repeat(64);
    vi.mocked(owner.account).mockResolvedValueOnce({
      token,
      link: accountLink({ kind: "invite" }),
    });
    render(<Harness people={owner} />);
    const dialog = await openSettings(user, "Members");
    await user.click(
      within(dialog).getByRole("button", { name: "Invite member" }),
    );
    const invite = within(
      await screen.findByRole("dialog", { name: "Invite member" }),
    );
    await user.click(invite.getByRole("button", { name: "Create link" }));
    expect(
      await invite.findByRole("textbox", { name: "Invitation link" }),
    ).toHaveValue(`${window.location.origin}/#pair=${token}`);
    expect(invite.queryByRole("img")).toBeNull();
    expect(invite.queryByText(/Scan QR code/u)).toBeNull();
    expect(owner.account).toHaveBeenCalledWith({
      op: "invite",
      expiry: "5m",
      reusable: false,
    });
  });

  it("drops a pending transfer when the owner's role changes", async () => {
    const user = userEvent.setup();
    const owner = directory("owner");
    const view = render(<Harness people={owner} />);
    const dialog = await openSettings(user);
    await searchFor(user, dialog, "invite member");
    expect(within(dialog).getByText("Administration › Members")).toBeVisible();
    await searchFor(user, dialog, "transfer ownership");
    await user.keyboard("{Enter}");
    expect(window.location.pathname).toBe("/settings/members/items/members");
    await user.click(
      within(dialog).getByRole("button", { name: "Manage @sky" }),
    );
    await user.click(
      screen.getByRole("button", { name: "Transfer ownership" }),
    );
    expect(screen.getByRole("button", { name: "Cancel" })).toHaveFocus();
    view.rerender(<Harness people={directory("admin")} />);
    expect(
      screen.queryByRole("button", { name: "Transfer ownership" }),
    ).toBeNull();
    expect(
      screen.getByRole("button", { name: "Suspend account" }),
    ).toBeVisible();
    await user.keyboard("{Escape}");
    expect(
      within(dialog).queryByRole("button", { name: "Manage @ash" }),
    ).toBeNull();
    expect(owner.account).not.toHaveBeenCalled();
  });

  it.each(["members", "federation"])(
    "checks access on a phone link to %s and returns ordinary members to the list",
    async (section) => {
      vi.stubGlobal("matchMedia", (media: string) => ({
        matches: false,
        media,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }));
      window.history.replaceState(null, "", `/settings/${section}`);
      const view = render(<Harness />);
      expect(await screen.findByText("Checking access…")).toBeVisible();
      expect(screen.queryByText("Administration")).toBeNull();
      expect(
        screen.queryByRole("button", { name: "Invite member" }),
      ).toBeNull();
      view.rerender(<Harness people={directory("member")} />);
      expect(
        await screen.findByRole("button", { name: "Devices" }),
      ).toBeVisible();
      expect(screen.queryByRole("button", { name: "Members" })).toBeNull();
      expect(screen.queryByRole("button", { name: "Federation" })).toBeNull();
      expect(server.calls.some((call) => call.path === "/api/federation")).toBe(
        false,
      );
      expect(window.location.pathname).toBe("/settings");
    },
  );
});

describe("settings pages", () => {
  it("groups preferences, chats, AI and bots, and connections in the settings rail", async () => {
    const user = userEvent.setup();
    render(<Harness bots={BOTS} />);
    const dialog = await openSettings(user);
    const nav = within(sections(dialog));
    expect(
      nav.getAllByRole("heading").map((heading) => heading.textContent),
    ).toEqual(["Preferences", "Chats", "AI and bots", "Connections"]);
    expect(nav.getAllByRole("button")).toEqual(
      [
        "General",
        "Notifications",
        "Shortcuts",
        "Archived chats",
        "Hidden chats",
        "Bot settings",
        "Skill management",
        "AI Accounts",
        "Usage",
        "Schedules",
        "Integrations",
        "Nodes",
        "Devices",
        "Issued links",
        "Channels",
        "Vault",
      ].map((name) => nav.getByRole("button", { name })),
    );

    const general = within(
      within(dialog).getByRole("region", { name: "General" }),
    );
    expect(general.getAllByRole("region")).toEqual(
      ["Appearance", "Chat organization", "Privacy"].map((name) =>
        general.getByRole("region", { name }),
      ),
    );
    await user.click(nav.getByRole("button", { name: "Integrations" }));
    const integrations = within(
      within(dialog).getByRole("region", { name: "Integrations" }),
    );
    expect(integrations.getAllByRole("region")).toEqual(
      ["Apps", "MCP servers", "App provider"].map((name) =>
        integrations.getByRole("region", { name }),
      ),
    );
    expect(writes()).toEqual([]);
  });

  it("opens on General and switches the theme for this browser", async () => {
    const user = userEvent.setup();
    const view = render(<Harness />);
    let dialog = await openSettings(user);

    let page = within(dialog).getByRole("region", { name: "Appearance" });
    expect(
      within(dialog).getByRole("button", { name: "General" }),
    ).toHaveAttribute("aria-current", "page");
    let light = within(page).getByRole("button", { name: "Light" });
    let dark = within(page).getByRole("button", { name: "Dark" });
    expect(
      within(page).getByRole("button", { name: "System" }),
    ).toHaveAttribute("aria-pressed", "true");
    expect(light).toHaveAttribute("aria-pressed", "false");
    expect(dark).toHaveAttribute("aria-pressed", "false");

    await user.click(dark);
    expect(document.documentElement).toHaveClass("dark");
    expect(dark).toHaveAttribute("aria-pressed", "true");
    expect(light).toHaveAttribute("aria-pressed", "false");

    // Choosing the shown theme again keeps it.
    await user.click(dark);
    expect(document.documentElement).toHaveClass("dark");

    // A reload keeps the chosen theme, and Settings open on its page.
    view.unmount();
    document.documentElement.classList.remove("dark");
    render(<Harness />);
    expect(document.documentElement).toHaveClass("dark");
    dialog = await screen.findByRole("region", { name: "Settings" });
    page = within(dialog).getByRole("region", { name: "Appearance" });
    light = within(page).getByRole("button", { name: "Light" });
    dark = within(page).getByRole("button", { name: "Dark" });
    expect(dark).toHaveAttribute("aria-pressed", "true");

    await user.click(light);
    expect(document.documentElement).not.toHaveClass("dark");
    expect(light).toHaveAttribute("aria-pressed", "true");
  });

  it.each([
    {
      browser: "ko-KR",
      explicit: "en",
      resolved: "ko",
      language: "한국어",
    },
    {
      browser: "fr-FR",
      explicit: "ko",
      resolved: "en",
      language: "English",
    },
  ] as const)(
    "labels System with the $browser browser language, not explicit $explicit",
    async ({ browser, explicit, resolved, language }) => {
      const browserLanguage = vi
        .spyOn(navigator, "language", "get")
        .mockReturnValue(browser);
      try {
        await act(() => setLocale(explicit));
        const user = userEvent.setup();
        render(<AppearancePage theme="system" onChooseTheme={vi.fn()} />);
        const select = screen.getByRole("combobox", {
          name: t("settings.language"),
        });
        const systemLabel = `${t("settings.language.system")} · ${language}`;
        const options = await openOptions(user, select);
        expect(
          options.find((option) => option.textContent === systemLabel),
        ).toHaveAttribute("aria-selected", "false");

        await pickOption(user, select, systemLabel);
        await waitFor(() => {
          expect(document.documentElement).toHaveAttribute("lang", resolved);
          expect(select).toHaveTextContent(
            `${t("settings.language.system")} · ${language}`,
          );
        });
      } finally {
        browserLanguage.mockRestore();
        await act(() => setLocale("en"));
      }
    },
  );

  it("finds a setting from the keyboard and opens its page", async () => {
    server.telemetry = { enabled: true, asked: true, configured: true };
    const user = userEvent.setup();
    render(<Harness />);
    const dialog = await openSettings(user);

    await user.keyboard("{Control>}f{/Control}");
    const search = within(dialog).getByRole("searchbox", {
      name: "Search settings",
    });
    expect(search).toHaveFocus();
    await user.type(search, "telemetry");
    expect(
      within(dialog).getByRole("button", { name: "Usage and crash reports" }),
    ).toBeInTheDocument();
    await user.keyboard("{Enter}");

    expect(
      await within(dialog).findByRole("region", { name: "Privacy" }),
    ).toBeInTheDocument();
    const toggle = await reportsSwitch();
    await waitFor(() => {
      expect(toggle).toHaveFocus();
    });
    expect(document.getElementById("reports")).toHaveAttribute(
      "data-settings-highlight",
    );
  });

  it("reveals a setting once the sections above it have loaded too", async () => {
    let answer: () => void = () => undefined;
    const held = new Promise<void>((resolve) => {
      answer = resolve;
    });
    vi.stubGlobal(
      "fetch",
      vi.fn(async (path: string, init: RequestInit) => {
        if (path === "/api/integrations") await held;
        return handle(path, init);
      }),
    );
    const user = userEvent.setup();
    render(<Harness />);
    const dialog = await openSettings(user);
    await user.type(
      within(dialog).getByRole("searchbox", { name: "Search settings" }),
      "mcp servers",
    );
    await user.click(
      within(dialog).getByRole("button", { name: "MCP servers" }),
    );

    const mcp = await within(dialog).findByRole("region", {
      name: "MCP servers",
    });
    await waitFor(() => {
      expect(mcp).not.toHaveAttribute("aria-busy");
    });
    expect(mcp).not.toHaveAttribute("data-settings-highlight");

    answer();
    await waitFor(() => {
      expect(mcp).toHaveAttribute("data-settings-highlight");
    });
  });

  it("finds settings by their other names", async () => {
    const user = userEvent.setup();
    render(<Harness />);
    const dialog = await openSettings(user);
    const search = within(dialog).getByRole("searchbox", {
      name: "Search settings",
    });

    await user.type(search, "dark mode");
    expect(
      within(dialog).getByRole("button", { name: "Theme" }),
    ).toBeInTheDocument();

    await user.clear(search);
    await user.type(search, "revoke");
    await user.click(
      within(dialog).getByRole("button", { name: "Paired devices" }),
    );
    expect(
      await within(dialog).findByRole("region", { name: "Devices" }),
    ).toBeInTheDocument();
    await waitFor(() => {
      expect(document.getElementById("devices")).toHaveAttribute(
        "data-settings-highlight",
      );
    });
  });

  it.each([
    "provider",
    "model",
    "default model",
    "fallback",
    "model order",
    "effort",
    "reasoning",
    "fast",
  ])("finds only the whole model order by “%s”", async (words) => {
    const user = userEvent.setup();
    render(<Harness bots={BOTS} />);
    const dialog = await openSettings(user);
    await searchFor(user, dialog, words);

    // One entry for the whole order: no separate provider or default model.
    expect(
      within(dialog).getAllByRole("button", {
        name: /^(?:Model order|Provider|Default model|Account order)$/u,
      }),
    ).toEqual([within(dialog).getByRole("button", { name: "Model order" })]);
  });

  it.each([
    [
      "the first account",
      [{ provider: "codex", account_id: 3, model: "fake-codex-alpha" }],
      "Account 1: Work (Codex)",
    ],
    [
      "the account to choose for the unbound step",
      [{ provider: null, account_id: null, model: "" }],
      "Account 1: Choose an account",
    ],
  ] as const)(
    "opens the model order from a search and focuses %s",
    async (_case, steps, name) => {
      server.ai = {
        accounts: [
          {
            id: 3,
            provider: "codex",
            label: "Work",
            status: "signed_in",
            last_check: null,
            account_label: null,
          },
        ],
        bots: [{ bot_id: 1, steps }],
      };
      const user = userEvent.setup();
      render(<Harness bots={[{ id: 1, name: "Helper", sessionId: 11n }]} />);
      const dialog = await openSettings(user);
      await searchFor(user, dialog, "model order");
      await user.keyboard("{Enter}");

      // The page opens on the chat's bot, here the only one.
      expect(
        await within(dialog).findByRole("region", { name: "Helper" }),
      ).toBeInTheDocument();
      const target = await within(dialog).findByRole("button", { name });
      await waitFor(() => {
        expect(target).toHaveFocus();
      });
      expect(document.getElementById("order")).toHaveAttribute(
        "data-settings-highlight",
      );
    },
  );

  it("opens the chat's bot, or else the first, from a search for approvals or the model order", async () => {
    server.ai = {
      accounts: [],
      bots: [1, 2].map((id) => ({ bot_id: id, steps: [UNBOUND] })),
    };
    server.approvals = {
      bots: [
        { bot_id: 1, approvals: uniform("auto") },
        { bot_id: 2, approvals: { ...uniform("auto"), mcp_setup: "manual" } },
      ],
    };
    const user = userEvent.setup();
    const view = render(<Harness bots={BOTS} botId={2} />);
    let dialog = await openSettings(user);
    let search = within(dialog).getByRole("searchbox", {
      name: "Search settings",
    });

    await user.type(search, "approval mode");
    await user.click(within(dialog).getByRole("button", { name: "Approvals" }));
    expect(
      await within(dialog).findByRole("region", { name: "Second" }),
    ).toBeInTheDocument();
    const mode = await within(dialog).findByRole("combobox", {
      name: "Approval mode",
    });
    expect(mode.textContent).toBe("Custom");
    await waitFor(() => {
      expect(mode).toHaveFocus();
    });
    expect(botTab(dialog, "Access")).toHaveAttribute("aria-selected", "true");
    expect(document.getElementById("approvals")).toHaveAttribute(
      "data-settings-highlight",
    );

    // Clearing search keeps the page of the bot it opened.
    await user.clear(search);
    expect(
      within(dialog).getByRole("region", { name: "Second" }),
    ).toBeVisible();
    await chooseBot(user, dialog, "Helper");
    expect(
      await within(dialog).findByRole("region", { name: "Helper" }),
    ).toBeInTheDocument();
    expect(botTab(dialog, "General")).toHaveAttribute("aria-selected", "true");
    await openTab(user, dialog, "Access");
    await waitFor(() => {
      expect(
        within(dialog).getByRole("combobox", { name: "Approval mode" })
          .textContent,
      ).toBe("Auto");
    });

    // A chat whose bot is gone opens the first bot instead.
    await user.click(within(dialog).getByRole("button", { name: "Close" }));
    view.rerender(<Harness bots={BOTS} botId={9} />);
    dialog = await openSettings(user);
    search = within(dialog).getByRole("searchbox", { name: "Search settings" });
    await user.type(search, "model order{Enter}");
    expect(
      await within(dialog).findByRole("region", { name: "Helper" }),
    ).toBeInTheDocument();
    const target = await within(dialog).findByRole("button", {
      name: "Account 1: Choose an account",
    });
    await waitFor(() => {
      expect(target).toHaveFocus();
    });
    expect(document.getElementById("order")).toHaveAttribute(
      "data-settings-highlight",
    );
    // Nothing was written by searching or browsing.
    expect(writes()).toEqual([]);
  });

  it("opens what the chat's bot learns from a search, on its first switch", async () => {
    server.learning = {
      bots: [1, 2].map((id) => ({
        bot_id: id,
        learning: {
          memory: id === 1,
          dream: true,
          dream_hour: 3,
          dream_zone: "UTC",
          skills: true,
          skill_steps: 10,
          auto_enable: true,
        },
      })),
    };
    const user = userEvent.setup();
    render(<Harness bots={BOTS} botId={2} />);
    const dialog = await openSettings(user);
    for (const words of [
      "memories",
      "learn skills",
      "tool steps",
      "dream hour",
      "time zone",
      "ideas",
    ]) {
      await searchFor(user, dialog, words);
      expect(
        within(dialog).getByRole("button", { name: "Automatic learning" }),
      ).toBeInTheDocument();
    }
    await user.click(
      within(dialog).getByRole("button", { name: "Automatic learning" }),
    );

    const page = await within(dialog).findByRole("region", { name: "Second" });
    const memories = await within(page).findByRole("switch", {
      name: "Learn memories",
    });
    await waitFor(() => {
      expect(memories).toHaveFocus();
    });
    expect(memories).not.toBeChecked();
    expect(window.location.pathname).toBe("/settings/bot-settings/2/learning");
    expect(writes()).toEqual([]);
  });

  it("opens whether the chat's bot may manage croffle from a search, on its switch", async () => {
    server.permissions = {
      bots: [1, 2].map((id) => ({
        bot_id: id,
        permissions: { manage: id === 1 },
      })),
    };
    const user = userEvent.setup();
    render(<Harness bots={BOTS} botId={2} />);
    const dialog = await openSettings(user);
    await user.type(
      within(dialog).getByRole("searchbox", { name: "Search settings" }),
      "manage croffle",
    );
    await user.click(
      within(dialog).getByRole("button", { name: "Permissions" }),
    );

    const page = await within(dialog).findByRole("region", { name: "Second" });
    const manage = await within(page).findByRole("switch", {
      name: "Manage Croffle",
    });
    await waitFor(() => {
      expect(manage).toHaveFocus();
    });
    expect(manage).not.toBeChecked();
    expect(window.location.pathname).toBe(
      "/settings/bot-settings/2/permissions",
    );
    expect(writes()).toEqual([]);
  });

  it("opens the connected apps of the chat's bot from a search, and each other bot's own", async () => {
    server.ai = {
      accounts: [],
      bots: [1, 2].map((id) => ({ bot_id: id, steps: [UNBOUND] })),
    };
    for (const id of [1, 2]) {
      server.grants.set(id, [
        {
          id,
          client_name: `App of bot ${String(id)}`,
          scopes: [],
          allowed_scopes: [],
          last_used_ms: null,
        },
      ]);
    }
    const user = userEvent.setup();
    render(<Harness bots={BOTS} botId={2} />);
    const dialog = await openSettings(user);
    const search = within(dialog).getByRole("searchbox", {
      name: "Search settings",
    });
    await user.type(search, "connected apps");
    await user.click(
      within(dialog).getByRole("button", { name: "Connected apps" }),
    );

    const page = await within(dialog).findByRole("region", { name: "Second" });
    expect(
      await within(page).findByText("https://engine.example.com/mcp"),
    ).toBeInTheDocument();
    const apps = within(page).getByRole("region", { name: "Connected apps" });
    await waitFor(() => {
      expect(apps).toHaveAttribute("data-settings-highlight");
    });
    expect(apps).toContainElement(document.activeElement as HTMLElement);
    expect(within(apps).getByText("App of bot 2")).toBeInTheDocument();

    await user.clear(search);
    await chooseBot(user, dialog, "Helper");
    await openTab(user, dialog, "Apps");
    expect(await within(dialog).findByText("App of bot 1")).toBeInTheDocument();
    expect(within(dialog).queryByText("App of bot 2")).not.toBeInTheDocument();
    expect(
      server.calls
        .filter((call) => call.path === "/api/connect")
        .map((call) => call.body),
    ).toEqual([
      { op: "get", bot_id: 2 },
      { op: "get", bot_id: 1 },
    ]);
    expect(writes()).toEqual([]);
  });

  it("lists the bots first and opens each one's page from there", async () => {
    server.ai = {
      accounts: [],
      bots: [1, 2].map((id) => ({ bot_id: id, steps: [UNBOUND] })),
    };
    const user = userEvent.setup();
    render(<Harness bots={BOTS} botId={1} />);
    const dialog = await openSettings(user, "Bot settings");
    // The chat's bot is not chosen for the user.
    expect(window.location.pathname).toBe("/settings/bot-settings");
    expect(within(dialog).queryByRole("tablist")).not.toBeInTheDocument();
    const list = botsList(dialog);
    const second = within(list).getByRole("button", { name: "Second" });
    expect(within(list).getAllByRole("button")).toEqual([
      within(list).getByRole("button", { name: "Helper" }),
      second,
    ]);
    await waitFor(() => {
      expect(second).toHaveAccessibleDescription("Auto");
    });

    // A bot opens its settings in four tabs that each show only their own
    // parts, in order.
    await user.click(second);
    const page = await within(dialog).findByRole("region", { name: "Second" });
    expect(
      within(
        within(page).getByRole("tablist", { name: "Bot settings" }),
      ).getAllByRole("tab"),
    ).toEqual(
      ["General", "Access", "Channels", "Apps"].map((name) =>
        botTab(dialog, name),
      ),
    );
    expect(botTab(dialog, "General")).toHaveAttribute("aria-selected", "true");
    const general = within(page).getByRole("tabpanel", { name: "General" });
    const shown: readonly (readonly [string, readonly string[]])[] = [
      ["Access", ["Approvals", "Permissions"]],
      ["Channels", ["Channel permissions"]],
      ["Apps", ["Connected apps"]],
      [
        "General",
        [
          "Model order",
          "Image generation",
          "How often it asks back",
          "Remembered answers",
          "Automatic learning",
          "Browser proxy",
          "Delete bot",
        ],
      ],
    ];
    for (const [name, parts] of shown) {
      const panel = await openTab(user, dialog, name);
      expect(within(page).getAllByRole("tabpanel")).toEqual([panel]);
      expect(within(panel).getAllByRole("region")).toEqual(
        parts.map((part) => within(panel).getByRole("region", { name: part })),
      );
    }
    expect(general).toBeVisible();
    expect(dialog.querySelectorAll('[data-slot="settings-page"]')).toHaveLength(
      1,
    );

    // Another bot is chosen from the list, which says where the user was.
    await user.click(within(dialog).getByRole("button", { name: "All bots" }));
    expect(window.location.pathname).toBe("/settings/bot-settings");
    expect(
      within(botsList(dialog)).getByRole("button", { name: "Second" }),
    ).toHaveFocus();
    await chooseBot(user, dialog, "Helper");
    expect(
      within(dialog).queryByRole("region", { name: "Second" }),
    ).not.toBeInTheDocument();

    // Browsing wrote nothing.
    expect(writes()).toEqual([]);
  });

  it("tells the bots in the list apart by model, account, and channels, and searches all of it", async () => {
    server.ai = {
      accounts: [
        {
          id: 3,
          provider: "claude",
          label: "Work",
          status: "signed_in",
          last_check: null,
          account_label: null,
        },
      ],
      bots: [
        {
          bot_id: 1,
          steps: [{ provider: "claude", account_id: 3, model: "" }],
        },
        { bot_id: 2, steps: [UNBOUND] },
      ],
    };
    const user = userEvent.setup();
    render(<Harness bots={BOTS} />);
    const dialog = await openSettings(user, "Bot settings");
    const list = botsList(dialog);
    const helper = within(list).getByRole("button", { name: "Helper" });
    await waitFor(() => {
      expect(helper).toHaveAccessibleDescription("Claude Code · Work");
    });

    const search = within(dialog).getByRole("searchbox", {
      name: "Search bots",
    });
    await user.type(search, "wORK");
    expect(within(list).getAllByRole("button")).toEqual([helper]);
    await user.type(search, " nothing");
    expect(
      within(dialog).getByText("No bots match your search."),
    ).toBeVisible();
    expect(writes()).toEqual([]);
  });

  it("lists even one bot, and says when there are none", async () => {
    const user = userEvent.setup();
    const view = render(
      <Harness bots={[{ id: 1, name: "Helper", sessionId: 11n }]} botId={1} />,
    );
    let dialog = await openSettings(user, "Bot settings");
    const list = botsList(dialog);
    expect(within(list).getAllByRole("button")).toEqual([
      within(list).getByRole("button", { name: "Helper" }),
    ]);

    // Settings is still open after a reload.
    view.unmount();
    render(<Harness />);
    dialog = await screen.findByRole("region", { name: "Settings" });
    expect(within(dialog).queryByRole("list", { name: "Bots" })).toBeNull();
    expect(within(dialog).getByText("No bots yet.")).toBeVisible();

    // No search leads to a bot's settings either.
    for (const words of [
      "model order",
      "approval mode",
      "asking mode",
      "learning",
      "manage croffle",
      "channel permissions",
      "delete bot",
    ]) {
      await searchFor(user, dialog, words);
      expect(
        within(dialog).queryByRole("button", {
          name: /^(?:Model order|Approvals|Permissions|Channel permissions|Asking|Automatic learning|Delete bot)$/u,
        }),
      ).not.toBeInTheDocument();
    }
  });

  it("tells bots with the same name apart by their order", async () => {
    const twins: Bot[] = [
      { id: 3, name: "Helper", sessionId: 13n },
      { id: 5, name: "Helper", sessionId: 15n },
    ];
    const user = userEvent.setup();
    render(<Harness bots={twins} />);
    const dialog = await openSettings(user, "Bot settings");
    const list = botsList(dialog);

    const first = within(list).getByRole("button", { name: "Helper (1)" });
    const second = within(list).getByRole("button", { name: "Helper (2)" });
    expect(within(list).getAllByRole("button")).toEqual([first, second]);

    await user.click(second);
    await within(dialog).findByRole("region", { name: "Helper (2)" });
    await openTab(user, dialog, "Apps");
    // The page is that of the chosen bot, not of its twin.
    await waitFor(() => {
      expect(
        server.calls
          .filter((call) => call.path === "/api/connect")
          .map((call) => call.body),
      ).toEqual([{ op: "get", bot_id: 5 }]);
    });
  });

  it("walks the grouped pages with arrow keys", async () => {
    const user = userEvent.setup();
    render(<Harness bots={BOTS} />);
    const dialog = await openSettings(user);
    const nav = within(sections(dialog));
    await user.click(nav.getByRole("button", { name: "Bot settings" }));
    await user.keyboard("{ArrowDown}");
    expect(nav.getByRole("button", { name: "Skill management" })).toHaveFocus();
    await user.keyboard("{ArrowDown}");
    expect(nav.getByRole("button", { name: "AI Accounts" })).toHaveFocus();
    await user.keyboard("{ArrowDown}");
    expect(nav.getByRole("button", { name: "Usage" })).toHaveFocus();
    await user.keyboard("{ArrowDown}");
    expect(nav.getByRole("button", { name: "Schedules" })).toHaveFocus();
    await user.keyboard("{ArrowDown}");
    expect(nav.getByRole("button", { name: "Integrations" })).toHaveFocus();
    await user.keyboard("{ArrowDown}{Enter}");
    expect(
      await within(dialog).findByRole("region", { name: "Nodes" }),
    ).toBeVisible();
    expect(writes()).toEqual([]);
  });

  it("opens the list of bots from the Bot settings search result", async () => {
    const user = userEvent.setup();
    render(<Harness bots={BOTS} botId={2} />);
    const dialog = await openSettings(user);
    await searchFor(user, dialog, "bots");
    await user.click(
      within(
        within(dialog).getByRole("list", { name: "Search results" }),
      ).getByRole("button", { name: "Bot settings" }),
    );
    expect(botsList(dialog)).toBeVisible();
    expect(window.location.pathname).toBe("/settings/bot-settings");
    expect(writes()).toEqual([]);
  });

  it("opens any bot from search on phones and returns by the list of bots", async () => {
    vi.stubGlobal("matchMedia", (media: string) => ({
      matches: false,
      media,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }));
    const user = userEvent.setup();
    const bots = Array.from({ length: 7 }, (_, index) => ({
      id: index + 1,
      name: `Bot ${String(index + 1)}`,
      sessionId: BigInt(index + 11),
    }));
    render(<Harness bots={bots} />);
    const dialog = await openSettings(user);
    expect(
      within(sections(dialog)).getByRole("button", { name: "Bot settings" }),
    ).toBeVisible();
    await searchFor(user, dialog, "Bot 6");
    await user.keyboard("{Enter}");
    expect(
      await within(dialog).findByRole("region", { name: "Bot 6" }),
    ).toBeInTheDocument();

    // Back leads to the list of bots first, and from there to Settings.
    expect(
      within(dialog).queryByRole("button", { name: "Back to settings" }),
    ).toBeNull();
    await user.click(within(dialog).getByRole("button", { name: "All bots" }));
    expect(window.location.pathname).toBe("/settings/bot-settings");
    expect(
      within(botsList(dialog)).getByRole("button", { name: "Bot 6" }),
    ).toHaveFocus();
    await user.click(
      within(dialog).getByRole("button", { name: "Back to settings" }),
    );
    await waitFor(() => {
      expect(
        within(sections(dialog)).getByRole("button", { name: "Bot settings" }),
      ).toHaveFocus();
    });
    expect(window.location.pathname).toBe("/settings");
    expect(
      within(sections(dialog)).getByRole("button", { name: "Bot settings" }),
    ).not.toHaveAttribute("aria-current");
    expect(screen.getByRole("region", { name: "Settings" })).toBeVisible();
  });

  it("closes a model's account or effort choices with Escape and keeps Settings open", async () => {
    server.ai = {
      accounts: [
        {
          id: 3,
          provider: "codex",
          label: "Work",
          status: "signed_in",
          last_check: null,
          account_label: null,
        },
      ],
      bots: [
        {
          bot_id: 1,
          steps: [
            {
              provider: "codex",
              account_id: 3,
              model: "fake-codex-alpha",
              effort: "high",
            },
          ],
        },
      ],
    };
    const user = userEvent.setup();
    render(<Harness bots={[{ id: 1, name: "Helper", sessionId: 11n }]} />);
    const dialog = await openBot(user, "Helper");

    for (const [opener, group, choice] of [
      ["Account 1: Work (Codex)", "Account 1", "Work (Codex)"],
      ["Effort 1 High effort", "Effort 1", "High"],
    ] as const) {
      const button = await within(dialog).findByRole("button", {
        name: opener,
      });
      await user.click(button);
      expect(button).toHaveAttribute("aria-expanded", "true");
      const choices = within(dialog).getByRole("group", { name: group });
      expect(
        within(choices).getByRole("button", { name: choice }),
      ).toHaveAttribute("aria-pressed", "true");

      await user.keyboard("{Escape}");
      expect(
        within(dialog).queryByRole("group", { name: group }),
      ).not.toBeInTheDocument();
      expect(button).toHaveFocus();
      expect(button).toHaveAttribute("aria-expanded", "false");
      expect(screen.getByRole("region", { name: "Settings" })).toBeVisible();
    }
    // Nothing was chosen, so nothing was written.
    expect(
      server.calls.filter((call) => call.path === "/api/ai/settings"),
    ).toEqual([]);

    // Escape with nothing open still closes Settings.
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(
        screen.queryByRole("region", { name: "Settings" }),
      ).not.toBeInTheDocument();
    });
  });

  it("closes a model's account choices from a walked choice or a press inside Settings, keeping Settings open", async () => {
    server.ai = {
      accounts: [
        {
          id: 3,
          provider: "codex",
          label: "Work",
          status: "signed_in",
          last_check: null,
          account_label: null,
        },
      ],
      bots: [
        {
          bot_id: 1,
          steps: [{ provider: "codex", account_id: 3, model: "" }],
        },
      ],
    };
    const user = userEvent.setup();
    render(<Harness bots={[{ id: 1, name: "Helper", sessionId: 11n }]} />);
    const dialog = await openBot(user, "Helper");
    const button = await within(dialog).findByRole("button", {
      name: "Account 1: Work (Codex)",
    });

    // Escape on a choice the arrows reached closes only the choices.
    await user.click(button);
    await user.keyboard("{ArrowDown}");
    expect(
      within(
        within(dialog).getByRole("group", { name: "Account 1" }),
      ).getByRole("button", { name: "All Codex accounts" }),
    ).toHaveFocus();
    await user.keyboard("{Escape}");
    expect(
      within(dialog).queryByRole("group", { name: "Account 1" }),
    ).not.toBeInTheDocument();
    expect(button).toHaveFocus();
    expect(screen.getByRole("region", { name: "Settings" })).toBeVisible();

    // A press elsewhere in Settings closes only the choices.
    await user.click(button);
    await user.click(within(dialog).getByRole("region", { name: "Helper" }));
    expect(
      within(dialog).queryByRole("group", { name: "Account 1" }),
    ).not.toBeInTheDocument();
    expect(button).toHaveAttribute("aria-expanded", "false");
    expect(screen.getByRole("region", { name: "Settings" })).toBeVisible();
    // Nothing was chosen, so nothing was written.
    expect(
      server.calls.filter((call) => call.path === "/api/ai/settings"),
    ).toEqual([]);
  });

  it("opens the list with the shortcut, which leaves an open page alone", async () => {
    const user = userEvent.setup();
    render(<Harness />);
    expect(
      screen.getByRole("button", { name: "Settings" }),
    ).toHaveAccessibleDescription("Ctrl+,");

    await user.keyboard("{Control>},{/Control}");
    const dialog = await screen.findByRole("region", { name: "Settings" });
    await user.click(within(dialog).getByRole("button", { name: "Devices" }));
    expect(window.location.pathname).toBe("/settings/devices");

    await user.keyboard("{Control>},{/Control}");
    expect(dialog).toBeVisible();
    expect(window.location.pathname).toBe("/settings/devices");
  });

  it("revokes a device only after confirming", async () => {
    const user = userEvent.setup();
    render(<Harness />);
    const dialog = await openSettings(user, "Devices");

    expect(
      within(dialog).getByRole("button", { name: "Devices" }),
    ).toHaveAccessibleDescription("3");
    const list = within(dialog).getByRole("list", { name: "Paired devices" });
    expect(within(list).getAllByRole("listitem")).toHaveLength(3);
    expect(within(list).getByText("This device")).toBeInTheDocument();
    expect(within(list).getByText("Safari on iPhone")).toBeInTheDocument();
    expect(within(list).getByText("198.51.100.9")).toBeInTheDocument();
    expect(
      within(list).queryByRole("button", { name: /^Revoke/ }),
    ).not.toBeInTheDocument();

    const node = within(list).getByRole("button", { name: /^studio\.local/ });
    await user.click(node);
    expect(node).toHaveAttribute("aria-expanded", "true");
    await user.click(
      within(list).getByRole("button", { name: "Revoke studio.local" }),
    );
    let confirm = screen.getByRole("dialog", { name: "Revoke studio.local?" });
    await user.click(within(confirm).getByRole("button", { name: "Cancel" }));
    expect(revoked).toEqual([]);
    expect(screen.getByRole("region", { name: "Settings" })).toBeVisible();

    const own = within(list).getByRole("button", {
      name: /^Chrome on macOS/,
    });
    await user.click(own);
    expect(own).toHaveAccessibleName(
      /^Chrome on macOS.*This device.*192\.0\.2\.7/,
    );
    expect(node).toHaveAttribute("aria-expanded", "false");
    await user.click(
      within(list).getByRole("button", { name: "Revoke Chrome on macOS" }),
    );
    confirm = screen.getByRole("dialog", { name: "Revoke Chrome on macOS?" });
    expect(within(confirm).getByText("This device")).toBeVisible();
    await user.click(within(confirm).getByRole("button", { name: "Revoke" }));
    expect(revoked).toEqual([7]);
  });

  it("counts the nodes and offers no shortcut while none is pending", async () => {
    const user = userEvent.setup();
    render(
      <Harness
        nodes={[{ id: 8, hostname: "studio.local", scopes: 7, online: true }]}
      />,
    );
    expect(
      screen.queryByRole("button", { name: /pending node/ }),
    ).not.toBeInTheDocument();
    const dialog = await openSettings(user, "Nodes");
    expect(
      within(dialog).getByRole("button", { name: "Nodes" }),
    ).toHaveAccessibleDescription("1");
    expect(
      within(dialog).getByRole("group", { name: "studio.local" }),
    ).toHaveTextContent("Approved");
  });

  it("opens the pending nodes at once on phones, and Settings as usual", async () => {
    vi.stubGlobal("matchMedia", (media: string) => ({
      matches: false,
      media,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }));
    const user = userEvent.setup();
    render(
      <Harness
        nodes={[
          { id: 8, scopes: 0, online: true },
          { id: 10, scopes: 0, online: false },
          { id: 11, scopes: 7, online: true },
        ]}
      />,
    );

    await user.click(screen.getByRole("button", { name: "2 pending nodes" }));
    let dialog = await screen.findByRole("region", { name: "Settings" });
    expect(
      within(dialog).getByRole("heading", { name: "Nodes" }),
    ).toHaveFocus();
    const nodes = within(dialog).getByRole("region", {
      name: "Pending approval",
    });
    const entries = within(nodes).getAllByRole("listitem");
    for (const entry of entries) {
      await user.click(within(entry).getByRole("button", { expanded: false }));
    }
    const reviews = within(dialog).getAllByRole("button", { name: "Review" });
    expect(reviews).toHaveLength(2);
    // The list itself approves nothing: that waits in the review.
    expect(
      screen.queryByRole("button", { name: "Approve node" }),
    ).not.toBeInTheDocument();
    const [opener] = reviews;
    if (opener === undefined) throw new Error("no Review button");
    await user.click(opener);
    const review = await screen.findByRole("dialog", {
      name: /^Review access · /,
    });
    expect(window.location.pathname).toBe("/settings/nodes/8/scopes");
    expect(
      within(review).getByRole("button", { name: "Approve node" }),
    ).toBeEnabled();
    await user.click(within(review).getByRole("button", { name: "Close" }));
    await waitFor(() => {
      expect(review).not.toBeInTheDocument();
      expect(opener).toHaveFocus();
    });
    expect(window.location.pathname).toBe("/settings/nodes");
    expect(screen.getByRole("region", { name: "Settings" })).toBe(dialog);

    await user.click(
      within(dialog).getByRole("button", { name: "Back to settings" }),
    );
    const entry = within(dialog).getByRole("button", { name: "Nodes" });
    expect(entry).toHaveFocus();
    expect(entry).not.toHaveAttribute("aria-current");

    // The Settings button still starts on the list, not on that page.
    await user.keyboard("{Escape}");
    expect(dialog).not.toBeInTheDocument();
    dialog = await openSettings(user);
    expect(
      within(dialog).queryByRole("region", { name: "Nodes" }),
    ).not.toBeInTheDocument();
  });
});

describe("deleting a bot", () => {
  it("names the selected twin, focuses Cancel, and writes only after confirmation", async () => {
    const user = userEvent.setup();
    const twins = BOTS.map((bot) => ({ ...bot, name: "Helper" }));
    render(<Harness bots={twins} botId={1} />);
    const settings = await openBot(user, "Helper (2)");
    const trigger = within(settings).getByRole("button", {
      name: "Delete bot",
    });
    await user.click(trigger);
    const confirmation = await screen.findByRole("dialog", {
      name: "Delete Helper (2)?",
    });
    expect(confirmation).toHaveAccessibleDescription(/every private chat/u);
    const cancel = within(confirmation).getByRole("button", { name: "Cancel" });
    expect(cancel).toHaveFocus();
    await user.click(cancel);
    await waitFor(() => {
      expect(trigger).toHaveFocus();
    });
    expect(writes()).toEqual([]);

    await user.click(trigger);
    const dialog = await screen.findByRole("dialog", {
      name: "Delete Helper (2)?",
    });
    const entries = window.history.length;
    await user.click(
      within(dialog).getByRole("button", { name: "Delete bot" }),
    );
    expect(
      await within(settings).findByRole("region", { name: "Bot settings" }),
    ).toBeVisible();
    expect(window.location.pathname).toBe("/settings/bot-settings");
    expect(window.history.length).toBe(entries);
    expect(writes()).toEqual([
      { method: "POST", path: "/api/bots/delete", body: { bot_id: 2 } },
    ]);
  });

  it("holds the confirmation through a pending request and explains conflicts before retry", async () => {
    const user = userEvent.setup();
    let finish: (response: Response) => void = () => undefined;
    server.deletion = new Promise<Response>((resolve) => {
      finish = resolve;
    });
    render(<Harness bots={BOTS} />);
    const settings = await openBot(user, "Second");
    await user.click(
      within(settings).getByRole("button", { name: "Delete bot" }),
    );
    const dialog = await screen.findByRole("dialog", {
      name: "Delete Second?",
    });
    const confirm = within(dialog).getByRole("button", { name: "Delete bot" });
    await user.click(confirm);
    expect(confirm).toBeDisabled();
    expect(confirm).toHaveTextContent("Deleting…");
    expect(
      within(dialog).getByRole("button", { name: "Cancel" }),
    ).toBeDisabled();
    await user.keyboard("{Escape}");
    expect(dialog).toBeVisible();
    finish(json(409, { error: "conflict" }));
    const problem = await within(dialog).findByRole("alert");
    expect(problem).toHaveTextContent(/busy.*Settings → Channels/u);
    expect(window.location.pathname).toBe("/settings/bot-settings/2");
    expect(confirm).toBeEnabled();
    expect(writes()).toHaveLength(1);

    server.deletion = null;
    await user.click(confirm);
    expect(
      await within(settings).findByRole("region", { name: "Bot settings" }),
    ).toBeVisible();
    expect(writes()).toHaveLength(2);
  });

  it("closes a stale confirmation when another device deletes the last bot on a phone", async () => {
    vi.stubGlobal("matchMedia", (media: string) => ({
      matches: false,
      media,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }));
    const user = userEvent.setup();
    const tree = { folders: [], chats: [] };
    const view = render(<Harness bots={BOTS.slice(0, 1)} tree={tree} />);
    const settings = await openBot(user, "Helper");
    await user.click(
      within(settings).getByRole("button", { name: "Delete bot" }),
    );
    const dialog = await screen.findByRole("dialog", {
      name: "Delete Helper?",
    });
    view.rerender(<Harness bots={[]} tree={tree} />);
    expect(dialog).not.toBeInTheDocument();
    expect(window.location.pathname).toBe("/settings/bot-settings");
    expect(await within(settings).findByText("No bots yet.")).toBeVisible();
    expect(writes()).toEqual([]);
  });
});

describe("a bot's channel permissions", () => {
  function connection(
    index: number,
    provider: ChannelConfig["provider"],
    name: string,
    change: Partial<ChannelConfig> = {},
  ): Connection {
    return {
      id: index.toString(16).padStart(32, "0"),
      revision: 1,
      sponsor: 1,
      identity: isChat(provider) ? "100000000000000001" : "",
      status: "connected",
      config: { ...closedConfig(provider, name, 1), ...change },
    };
  }

  function configOf(name: string): ChannelConfig | undefined {
    return server.channels.find(({ config }) => config.name === name)?.config;
  }

  function channelCalls(): string[] {
    return server.calls
      .filter(({ path }) => path === "/api/channels")
      .map(({ method }) => method);
  }

  /** Opens the Channels tab of the shown bot, once it loaded. */
  async function openChannels(user: UserEvent, dialog: HTMLElement) {
    const tab = await openTab(user, dialog, "Channels");
    const section = within(tab).getByRole("region", {
      name: "Channel permissions",
    });
    await waitFor(() => {
      expect(section).not.toHaveAttribute("aria-busy", "true");
    });
    return within(section);
  }

  /** Goes to Channels → the Discord connection "Team server" → Bots. */
  async function openInChannels(user: UserEvent, dialog: HTMLElement) {
    await user.click(
      within(sections(dialog)).getByRole("button", { name: "Channels" }),
    );
    await user.click(
      await within(dialog).findByRole("button", {
        name: "Open Team server, Discord",
      }),
    );
    await user.click(within(dialog).getByRole("tab", { name: "Bots" }));
    return within(
      within(dialog).getByRole("region", { name: "Bot permissions" }),
    );
  }

  it("denies actions on Discord and Slack for the shown bot only, whatever its approval mode", async () => {
    server.approvals = {
      bots: [1, 2].map((id) => ({ bot_id: id, approvals: uniform("manual") })),
    };
    const helper = { "messages.*": true, "api.*": true };
    const helperGrant = { ...noGrant(1), send: true };
    server.channels = [
      connection(1, "discord", "Team server", {
        permissions: { "1": helper, "2": { "messages.delete": true } },
        grants: [helperGrant],
      }),
      connection(2, "slack", "Design", { owner: 2 }),
      connection(3, "incoming", "Issues"),
      connection(4, "outgoing", "Alerts"),
    ];
    const user = userEvent.setup();
    render(<Harness bots={BOTS} botId={1} />);
    const dialog = await openBot(user, "Second");
    const access = await openTab(user, dialog, "Access");
    const mode = await within(access).findByRole("combobox", {
      name: "Approval mode",
    });
    // Only the list of bots read them; the page waits until their tab is
    // chosen.
    expect(channelCalls()).toEqual(["GET"]);

    // It answers on Design, which shows first with everything allowed.
    const second = await openChannels(user, dialog);
    const choice = second.getByRole("combobox", { name: "Connection" });
    expect(choice).toHaveTextContent("Design · Slack");
    expect(second.getByText("Answers here")).toBeVisible();
    const design = second.getByRole("switch", { name: "Edit messages" });
    expect(design).toBeChecked();
    await user.click(design);
    expect(design).not.toBeChecked();

    // Webhooks have no such permissions.
    const options = await openOptions(user, choice);
    expect(options.map(({ textContent }) => textContent)).toEqual([
      "Team server · Discord",
      "Design · Slack",
    ]);
    await pickOption(user, choice, "Team server · Discord");
    expect(second.getByText("Another bot answers here")).toBeVisible();
    // Only the chosen connection shows, with its own state.
    expect(
      second.getByRole("switch", { name: "Edit messages" }),
    ).not.toBeChecked();
    const remove = second.getByRole("switch", { name: "Delete messages" });
    expect(remove).toBeChecked();
    await user.click(remove);
    expect(remove).not.toBeChecked();

    // A denial can be written down even where nothing allows the action.
    const api = second.getByRole("switch", { name: "Platform API" });
    expect(api).not.toBeChecked();
    await user.click(second.getByRole("button", { name: "Advanced rules" }));
    await pickOption(
      user,
      second.getByRole("combobox", { name: "Rule" }),
      "Deny",
    );
    await user.type(
      second.getByRole("textbox", { name: "Permission key" }),
      "api.*",
    );
    await user.click(second.getByRole("button", { name: "Add rule" }));
    expect(
      second.getByRole("combobox", { name: "Rule for api.*" }),
    ).toHaveTextContent("Deny");
    expect(api).not.toBeChecked();

    // What follows from reading the history does so at once.
    const links = second.getByRole("switch", { name: "Get message links" });
    expect(links).not.toBeChecked();
    await user.click(second.getByRole("switch", { name: "Read history" }));
    expect(links).toBeChecked();

    const permissions = {
      "1": helper,
      "2": { "messages.delete": false, "api.*": false },
    };
    await waitFor(() => {
      expect(configOf("Team server")).toMatchObject({
        permissions,
        grants: [helperGrant, { ...noGrant(2), history: true }],
      });
      expect(configOf("Design")?.permissions).toEqual({
        "2": { "messages.edit": false },
      });
    });
    expect(configOf("Team server")?.permissions).toEqual(permissions);
    expect(configOf("Design")?.grants).toEqual([]);
    expect(new Set(writes().map(({ path }) => path))).toEqual(
      new Set(["/api/channels"]),
    );

    // Running actions without asking lifts no denial.
    const saved = server.channels;
    await openTab(user, dialog, "Access");
    expect(mode).toHaveTextContent("Manual");
    await pickOption(user, mode, "Auto");
    await waitFor(() => {
      expect(writes().at(-1)).toMatchObject({
        path: "/api/ai/approvals",
        body: { bot_id: 2, approvals: uniform("auto") },
      });
    });
    expect(server.channels).toBe(saved);
    await openTab(user, dialog, "Channels");
    // Still on the connection chosen before.
    expect(choice).toHaveTextContent("Team server · Discord");
    expect(remove).not.toBeChecked();
  });

  it("shows each bot's own permissions, the same ones in Channels", async () => {
    server.channels = [
      connection(1, "discord", "Team server", {
        permissions: {
          "1": { "messages.*": true },
          "2": { "messages.delete": false, "api.*": false },
        },
      }),
    ];
    const saved = server.channels;
    const user = userEvent.setup();
    render(<Harness bots={BOTS} botId={1} />);
    const dialog = await openBot(user, "Second");
    const second = await openChannels(user, dialog);
    expect(
      second.getByRole("switch", { name: "Delete messages" }),
    ).not.toBeChecked();
    expect(
      second.getByRole("button", { name: "Reset Delete messages" }),
    ).toBeVisible();

    await chooseBot(user, dialog, "Helper");
    await within(dialog).findByRole("region", { name: "Helper" });
    const theirs = await openChannels(user, dialog);
    expect(
      theirs.getByRole("switch", { name: "Delete messages" }),
    ).toBeChecked();
    // Its prefix rule allows that; the action has none of its own to reset.
    expect(
      theirs.queryByRole("button", { name: "Reset Delete messages" }),
    ).not.toBeInTheDocument();

    // Channels edits the same permissions, from the answering bot on.
    const inverse = await openInChannels(user, dialog);
    const who = inverse.getByRole("combobox", { name: "Bot" });
    expect(who).toHaveTextContent("Helper");
    expect(
      inverse.getByRole("switch", { name: "Delete messages" }),
    ).toBeChecked();
    await pickOption(user, who, "Second");
    expect(
      inverse.getByRole("switch", { name: "Delete messages" }),
    ).not.toBeChecked();
    await user.click(inverse.getByRole("button", { name: "Advanced rules" }));
    expect(
      inverse.getByRole("combobox", { name: "Rule for api.*" }),
    ).toHaveTextContent("Deny");
    expect(
      inverse.queryByRole("combobox", { name: "Rule for messages.*" }),
    ).not.toBeInTheDocument();
    expect(server.channels).toBe(saved);
  });

  it("resets one action to its default and keeps every other rule", async () => {
    server.channels = [
      connection(1, "slack", "Design", {
        permissions: {
          "1": { "messages.delete": false },
          "2": { "messages.delete": true, "messages.pin": true },
        },
      }),
    ];
    const user = userEvent.setup();
    render(<Harness bots={BOTS} botId={1} />);
    const dialog = await openBot(user, "Second");
    const channels = await openChannels(user, dialog);
    // The one connection there is needs no choice.
    expect(channels.getByText("Design · Slack")).toBeVisible();
    expect(
      channels.queryByRole("combobox", { name: "Connection" }),
    ).not.toBeInTheDocument();
    expect(
      channels.queryByRole("button", { name: "Reset Edit messages" }),
    ).not.toBeInTheDocument();

    const remove = channels.getByRole("switch", { name: "Delete messages" });
    expect(remove).toBeChecked();
    await user.click(
      channels.getByRole("button", { name: "Reset Delete messages" }),
    );
    expect(remove).not.toBeChecked();
    await waitFor(() => {
      expect(configOf("Design")?.permissions).toEqual({
        "1": { "messages.delete": false },
        "2": { "messages.pin": true },
      });
    });

    await user.click(
      channels.getByRole("button", { name: "Reset Pin messages" }),
    );
    await waitFor(() => {
      expect(configOf("Design")?.permissions).toEqual({
        "1": { "messages.delete": false },
      });
    });
    expect(
      channels.queryByRole("button", { name: /^Reset /u }),
    ).not.toBeInTheDocument();
  });

  it("offers the file sources only while files may be uploaded", async () => {
    server.channels = [connection(1, "discord", "Team server")];
    const user = userEvent.setup();
    render(<Harness bots={BOTS} botId={1} />);
    const dialog = await openBot(user, "Second");
    const channels = await openChannels(user, dialog);
    const sources = [
      "Read files from nodes",
      "Use chat images and screenshots",
      "Fetch public HTTPS files",
      "Upload text or base64 files",
    ].map((name) => channels.getByRole("switch", { name }));
    for (const source of sources) {
      expect(source).toBeDisabled();
      expect(source).not.toBeChecked();
    }

    await user.click(channels.getByRole("switch", { name: "Upload files" }));
    for (const source of sources) {
      expect(source).toBeEnabled();
      expect(source).toBeChecked();
    }
    await waitFor(() => {
      expect(configOf("Team server")?.permissions).toEqual({
        "2": { "files.upload": true },
      });
    });
  });

  it("carries a refused change over to Channels, where it can be undone", async () => {
    server.channels = [connection(1, "discord", "Team server")];
    server.refuseChannels = true;
    const user = userEvent.setup();
    render(<Harness bots={BOTS} botId={1} />);
    const dialog = await openBot(user, "Second");
    // The engine named no approvals for the bot; its channels still open.
    const channels = await openChannels(user, dialog);
    await user.click(channels.getByRole("switch", { name: "Upload files" }));
    const failure = await channels.findByRole("group", {
      name: "Team server · Discord",
    });
    expect(within(failure).getByRole("alert")).toHaveTextContent(/^Not saved/u);

    // The other tabs say so too.
    await openTab(user, dialog, "General");
    expect(botTab(dialog, "Channels, not saved")).toBeVisible();
    expect(within(dialog).getByText("Not saved: Channels.")).toBeVisible();

    const inverse = await openInChannels(user, dialog);
    await pickOption(
      user,
      inverse.getByRole("combobox", { name: "Bot" }),
      "Second",
    );
    const upload = inverse.getByRole("switch", { name: "Upload files" });
    expect(upload).toBeChecked();
    await user.click(
      within(dialog).getByRole("button", { name: "Undo change" }),
    );
    expect(upload).not.toBeChecked();
    expect(configOf("Team server")?.permissions).toBeUndefined();

    await chooseBot(user, dialog, "Second");
    await within(dialog).findByRole("region", { name: "Second" });
    expect(botTab(dialog, "Channels")).toBeVisible();
  });

  it("keeps a refused change in view beside another connection, to try again", async () => {
    server.channels = [
      connection(1, "discord", "Team server"),
      connection(2, "slack", "Design"),
    ];
    server.refuseChannels = true;
    const user = userEvent.setup();
    render(<Harness bots={BOTS} botId={1} />);
    const dialog = await openBot(user, "Second");
    const channels = await openChannels(user, dialog);
    const choice = channels.getByRole("combobox", { name: "Connection" });
    expect(choice).toHaveTextContent("Team server · Discord");
    await user.click(channels.getByRole("switch", { name: "Pin messages" }));
    await channels.findByRole("alert");

    await pickOption(user, choice, "Design · Slack");
    expect(
      channels.getByRole("switch", { name: "Pin messages" }),
    ).not.toBeChecked();
    const failure = channels.getByRole("group", {
      name: "Team server · Discord",
    });
    expect(within(failure).getByRole("alert")).toHaveTextContent(/^Not saved/u);

    server.refuseChannels = false;
    await user.click(
      within(failure).getByRole("button", { name: "Try again" }),
    );
    await waitFor(() => {
      expect(configOf("Team server")?.permissions).toEqual({
        "2": { "messages.pin": true },
      });
    });
    await waitFor(() => {
      expect(channels.queryByRole("alert")).not.toBeInTheDocument();
    });
    expect(configOf("Design")?.permissions).toBeUndefined();
  });

  it("follows other devices only once shown, and builds on their change", async () => {
    const stored = connection(1, "slack", "Design");
    server.channels = [stored];
    const user = userEvent.setup();
    const view = render(<Harness bots={BOTS} botId={1} />);
    const dialog = await openBot(user, "Second");
    view.rerender(<Harness bots={BOTS} botId={1} channelsRevision={1n} />);

    const channels = await openChannels(user, dialog);
    const pin = channels.getByRole("switch", { name: "Pin messages" });
    expect(pin).not.toBeChecked();
    // The list of bots and the tab read the channels, not the change between.
    expect(channelCalls()).toEqual(["GET", "GET"]);

    server.channels = [
      {
        ...stored,
        revision: 2,
        config: {
          ...stored.config,
          permissions: { "2": { "messages.pin": true } },
        },
      },
    ];
    view.rerender(<Harness bots={BOTS} botId={1} channelsRevision={2n} />);
    await waitFor(() => {
      expect(pin).toBeChecked();
    });
    await user.click(channels.getByRole("switch", { name: "Unpin messages" }));
    await waitFor(() => {
      expect(configOf("Design")?.permissions).toEqual({
        "2": { "messages.pin": true, "messages.unpin": true },
      });
    });
  });

  it("shows what another device changed first instead of the change it replaced", async () => {
    const stored = connection(1, "slack", "Design");
    server.channels = [stored];
    const user = userEvent.setup();
    render(<Harness bots={BOTS} botId={1} />);
    const dialog = await openBot(user, "Second");
    const channels = await openChannels(user, dialog);

    // Nothing told this device yet.
    const theirs = { "2": { "messages.pin": true } };
    server.channels = [
      {
        ...stored,
        revision: 2,
        config: { ...stored.config, permissions: theirs },
      },
    ];
    const edit = channels.getByRole("switch", { name: "Edit messages" });
    await user.click(edit);
    const notice = await channels.findByRole("group", {
      name: "Design · Slack",
    });
    expect(notice).toHaveTextContent(/changed on another device first/u);
    expect(edit).not.toBeChecked();
    expect(
      channels.getByRole("switch", { name: "Pin messages" }),
    ).toBeChecked();
    expect(configOf("Design")?.permissions).toEqual(theirs);

    await user.click(edit);
    await waitFor(() => {
      expect(configOf("Design")?.permissions).toEqual({
        "2": { "messages.pin": true, "messages.edit": true },
      });
    });
  });

  it("keeps a rule being typed while another tab shows", async () => {
    server.channels = [connection(1, "discord", "Team server")];
    const user = userEvent.setup();
    render(<Harness bots={BOTS} botId={1} />);
    const dialog = await openBot(user, "Second");
    const channels = await openChannels(user, dialog);
    await user.click(channels.getByRole("button", { name: "Advanced rules" }));
    const key = channels.getByRole("textbox", { name: "Permission key" });
    await user.type(key, "api.chat");

    await openTab(user, dialog, "General");
    expect(key).not.toBeVisible();
    await openTab(user, dialog, "Channels");
    expect(key).toBeVisible();
    expect(key).toHaveValue("api.chat");
    expect(writes()).toEqual([]);
  });

  it("says when only webhooks are connected", async () => {
    server.channels = [connection(1, "incoming", "Issues")];
    const user = userEvent.setup();
    render(<Harness bots={BOTS} botId={1} />);
    const dialog = await openBot(user, "Second");
    const channels = await openChannels(user, dialog);
    expect(
      channels.getByText("No Discord or Slack connections yet."),
    ).toBeVisible();
    expect(channels.queryByText(/Issues/u)).not.toBeInTheDocument();
    expect(channels.queryByRole("switch")).not.toBeInTheDocument();
  });
});

describe("settings links", () => {
  const changeTree = () => Promise.resolve(0);

  function shownRegion(name: string) {
    return within(screen.getByRole("region", { name: "Settings" })).findByRole(
      "region",
      { name },
    );
  }

  it("opens a linked bot's page once the key and the bots arrive", async () => {
    window.history.replaceState(null, "", "/settings/bot-settings/2");
    const entries = window.history.length;
    const view = render(<Harness engineKey="" changeTree={changeTree} />);
    expect(screen.queryByRole("region", { name: "Settings" })).toBeNull();

    view.rerender(<Harness changeTree={changeTree} />);
    const dialog = await screen.findByRole("region", { name: "Settings" });
    // Not known to be missing yet, neither the bot nor all of them.
    expect(within(dialog).queryByText("No bots yet.")).not.toBeInTheDocument();
    expect(
      within(dialog).queryByText("This page is no longer available."),
    ).not.toBeInTheDocument();

    view.rerender(
      <Harness
        bots={BOTS}
        botId={1}
        changeTree={changeTree}
        tree={{ folders: [], chats: [] }}
      />,
    );
    expect(await shownRegion("Second")).toBeVisible();
    expect(
      within(sections(dialog)).getByRole("button", { name: "Bot settings" }),
    ).toHaveAttribute("aria-current", "page");
    expect(window.location.pathname).toBe("/settings/bot-settings/2");
    expect(window.history.length).toBe(entries);
    expect(writes()).toEqual([]);
  });

  it("shows the list of bots for a link that names only Bot settings", async () => {
    window.history.replaceState(null, "", "/settings/bot-settings");
    render(<Harness bots={BOTS} botId={2} />);
    expect(await shownRegion("Bot settings")).toBeVisible();
    expect(
      botsList(screen.getByRole("region", { name: "Settings" })),
    ).toBeVisible();
    expect(window.location.pathname).toBe("/settings/bot-settings");
  });

  it("returns to the list instead of opening another bot for a removed bot’s link", async () => {
    window.history.replaceState(
      null,
      "",
      "/settings/bot-settings/9/delete-bot",
    );
    const entries = window.history.length;
    render(<Harness bots={BOTS} />);
    expect(await shownRegion("Bot settings")).toBeVisible();
    expect(window.location.pathname).toBe("/settings/bot-settings");
    expect(window.history.length).toBe(entries);
    expect(screen.queryByRole("button", { name: "Delete bot" })).toBeNull();
    expect(writes()).toEqual([]);
  });

  it.each([
    "",
    "unknown",
    "Appearance",
    "appearance/1",
    "appearance/theme",
    "appearance/items",
    "appearance/items/",
    "appearance/items/reports",
    "appearance/items/theme/1",
    "general/items/mcp",
    "general/items/appearance",
    "integrations/items/theme",
    "integrations/items/apps",
    "mcp/items/app-provider",
    "list",
    "list/1",
    "bot-settings/",
    "bot-settings/02",
    "bot-settings/1/",
    "bot-settings/1/2",
    "bot-settings/1/order",
    "bot-settings/1/access",
    "bot-settings/1/channel-permissions",
    "bot-settings/1/channels/1",
    "bot-settings/1/profile",
    "bot-settings/1/approvals/1",
    "bot-settings/items/order",
    "bot-settings/9007199254740993",
    "nodes/",
    "nodes/08",
    "nodes/8/details",
    "devices/9007199254740993",
    "devices/new",
    "ai-accounts/3/edit/1",
    "mcp/new/signin",
    `mcp/${"A".repeat(32)}`,
    `integrations/${"a".repeat(32)}`,
    `channels/${"a".repeat(31)}`,
    `channels/${"a".repeat(32)}/other`,
    "channels/new/other",
    // Only in an app that can change its server.
    "server",
    "server/items/server",
  ])("opens nothing for /settings/%s and drops it from the address", (page) => {
    window.history.replaceState(null, "", `/settings/${page}#kept`);
    const entries = window.history.length;
    render(<Harness bots={BOTS} />);

    expect(screen.queryByRole("region", { name: "Settings" })).toBeNull();
    expect(window.location.pathname).toBe("/");
    expect(window.location.hash).toBe("#kept");
    expect(window.history.length).toBe(entries);
  });

  it.each([
    ["appearance", "theme", "General"],
    ["privacy", "reports", "General"],
    ["helper-model", "helper-model", "General"],
  ])("opens the former /settings/%s at its section", async (old, id, page) => {
    window.history.replaceState(null, "", `/settings/${old}`);
    render(<Harness />);
    const shown = await shownRegion(page);
    await waitFor(() => {
      const target = document.getElementById(id);
      expect(shown).toContainElement(target);
      expect(target).toHaveAttribute("data-settings-highlight");
    });
    expect(window.location.pathname).toBe(`/settings/${old}`);
  });

  it("opens the Notifications page directly without selecting a single category", async () => {
    window.history.replaceState(null, "", "/settings/notifications");
    render(<Harness />);
    const page = await shownRegion("Notifications");
    expect(page).toContainElement(document.getElementById("reply-finished"));
    expect(page).toContainElement(document.getElementById("security-key-read"));
    expect(window.location.pathname).toBe("/settings/notifications");
  });

  it("opens the former MCP list without highlighting the section", async () => {
    window.history.replaceState(null, "", "/settings/mcp");
    render(<Harness />);
    const shown = await shownRegion("Integrations");
    const list = document.getElementById("mcp");
    expect(shown).toContainElement(list);
    expect(list).not.toHaveAttribute("data-settings-highlight");
    expect(window.location.pathname).toBe("/settings/mcp");
  });

  it.each([
    ["general", "theme"],
    ["general", "auto-topic"],
    ["general", "reports"],
    ["general", "reply-finished"],
    ["general", "helper-model"],
    ["shortcuts", "shortcuts"],
    ["integrations", "mcp"],
    ["integrations", "app-provider"],
    ["vault", "vault-items"],
    ["vault", "vault-security"],
    ["vault", "vault-providers"],
    ["vault", "vault-trusted-sites"],
    ["appearance", "theme"],
    ["notifications", "reply-finished"],
    ["notifications", "security-key-read"],
    ["privacy", "reports"],
    ["ai-accounts", "accounts"],
    ["usage", "usage"],
    ["nodes", "nodes"],
    ["devices", "devices"],
    ["mcp", "mcp"],
    ["integrations", "integrations"],
    ["channels", "channels"],
    ["helper-model", "helper-model"],
    ["archived-chats", "archived-chats"],
  ])("shows the setting that /settings/%s/items/%s names", async (page, id) => {
    const link = `/settings/${page}/items/${id}`;
    window.history.replaceState(null, "", link);
    const entries = window.history.length;
    render(
      <Harness
        bots={BOTS}
        nodes={[{ id: 8, hostname: "studio.local", scopes: 7, online: true }]}
        tree={{ folders: [], chats: [] }}
      />,
    );

    await waitFor(() => {
      expect(document.getElementById(id)).toHaveAttribute(
        "data-settings-highlight",
      );
    });
    expect(document.getElementById(id)).toContainElement(
      document.activeElement as HTMLElement,
    );
    expect(window.location.pathname).toBe(link);
    expect(window.history.length).toBe(entries);
    expect(writes()).toEqual([]);
  });

  it.each([
    ["model-order", "order", "General"],
    ["images", "images", "General"],
    ["asking", "asking", "General"],
    ["learning", "learning", "General"],
    ["browser-proxy", "browser-proxy", "General"],
    ["delete-bot", "delete-bot", "General"],
    ["approvals", "approvals", "Access"],
    ["permissions", "permissions", "Access"],
    ["channels", "channel-permissions", "Channels"],
    ["connected-apps", "connected-apps", "Apps"],
    ["app-inbox", "app-inbox", "Apps"],
  ])(
    "shows the %s of a linked bot on its tab once the bots arrive",
    async (panel, id, tab) => {
      server.ai = {
        accounts: [],
        bots: [1, 2].map((bot) => ({ bot_id: bot, steps: [UNBOUND] })),
      };
      const link = `/settings/bot-settings/2/${panel}`;
      window.history.replaceState(null, "", link);
      const entries = window.history.length;
      const view = render(<Harness changeTree={changeTree} />);
      const dialog = await screen.findByRole("region", { name: "Settings" });
      expect(window.location.pathname).toBe(link);

      view.rerender(
        <Harness
          bots={BOTS}
          botId={1}
          changeTree={changeTree}
          tree={{ folders: [], chats: [] }}
        />,
      );
      expect(await shownRegion("Second")).toBeVisible();
      await waitFor(() => {
        expect(document.getElementById(id)).toHaveAttribute(
          "data-settings-highlight",
        );
      });
      expect(botTab(dialog, tab)).toHaveAttribute("aria-selected", "true");
      expect(document.getElementById(id)).toBeVisible();
      expect(document.getElementById(id)).toContainElement(
        document.activeElement as HTMLElement,
      );
      expect(window.location.pathname).toBe(link);
      expect(window.history.length).toBe(entries);
      expect(writes()).toEqual([]);
    },
  );

  it("shows the approvals and permissions of a linked bot without its AI settings", async () => {
    server.approvals = {
      bots: [{ bot_id: 2, approvals: uniform("manual") }],
    };
    server.permissions = {
      bots: [{ bot_id: 2, permissions: { manage: true } }],
    };
    vi.stubGlobal(
      "fetch",
      vi.fn((path: string, init: RequestInit) =>
        path === "/api/ai"
          ? Promise.resolve(json(500, { error: "internal" }))
          : handle(path, init),
      ),
    );
    window.history.replaceState(
      null,
      "",
      "/settings/bot-settings/2/permissions",
    );
    const user = userEvent.setup();
    render(<Harness bots={BOTS} />);
    const dialog = await screen.findByRole("region", { name: "Settings" });
    const manage = await within(dialog).findByRole("switch", {
      name: "Manage Croffle",
    });
    expect(manage).toBeChecked();
    await waitFor(() => {
      expect(manage).toHaveFocus();
    });

    // Each kind of action stands right under the mode of all of them.
    const mode = await within(dialog).findByRole("combobox", {
      name: "Approval mode",
    });
    await pickOption(
      user,
      within(dialog).getByRole("combobox", { name: "Skills" }),
      "Auto",
    );
    expect(mode).toHaveTextContent("Custom");
    await waitFor(() => {
      expect(writes()).toEqual([
        {
          method: "POST",
          path: "/api/ai/approvals",
          body: {
            bot_id: 2,
            approvals: { ...uniform("manual"), skills: "auto" },
          },
        },
      ]);
    });

    const general = await openTab(user, dialog, "General");
    expect(
      await within(general).findByText(
        "AI settings are not available right now.",
      ),
    ).toBeVisible();
  });

  it("names a linked setting until its page is chosen without adding history", async () => {
    const user = userEvent.setup();
    render(<Harness bots={BOTS} />);
    const dialog = await openSettings(user);
    const search = within(dialog).getByRole("searchbox", {
      name: "Search settings",
    });
    await user.type(search, "dark mode{Enter}");
    expect(window.location.pathname).toBe("/settings/general/items/theme");
    const theme = document.getElementById("theme");
    expect(theme).toHaveAttribute("data-settings-highlight");

    await user.clear(search);
    await user.click(
      within(sections(dialog)).getByRole("button", { name: "General" }),
    );
    expect(window.location.pathname).toBe("/settings/general");
    expect(theme).not.toHaveAttribute("data-settings-highlight");

    // The same result shows it again, without another entry.
    const entries = window.history.length;
    await user.type(search, "dark mode");
    expect(search).toHaveFocus();
    await user.keyboard("{Enter}");
    expect(theme).toContainElement(document.activeElement as HTMLElement);
    expect(window.location.pathname).toBe("/settings/general/items/theme");
    expect(theme).toHaveAttribute("data-settings-highlight");
    expect(window.history.length).toBe(entries);
  });

  it.each([
    ["appearance", "general", "theme"],
    ["auto organize", "general", "auto-topic"],
    ["privacy", "general", "reports"],
    ["push notifications", "notifications", "reply-finished"],
    ["key read", "notifications", "security-key-read"],
    ["helper model", "general", "helper-model"],
    ["mcp servers", "integrations", "mcp"],
    ["gmail", "integrations", "integrations"],
    ["app provider", "integrations", "app-provider"],
    ["1password", "vault", "vault-providers"],
    ["dashlane", "vault", "vault-providers"],
    ["trusted sites", "vault", "vault-trusted-sites"],
  ])(
    "opens “%s” from search at its shared page address",
    async (words, page, id) => {
      const user = userEvent.setup();
      render(<Harness bots={BOTS} />);
      const dialog = await openSettings(user);
      await searchFor(user, dialog, words);
      await user.keyboard("{Enter}");
      expect(window.location.pathname).toBe(`/settings/${page}/items/${id}`);
      await waitFor(() => {
        expect(document.getElementById(id)).toHaveAttribute(
          "data-settings-highlight",
        );
      });
    },
  );

  it.each([
    ["model order", "model-order", "General"],
    ["generate pictures", "images", "General"],
    ["how often questions", "asking", "General"],
    ["automatic learning", "learning", "General"],
    ["socks5", "browser-proxy", "General"],
    ["delete bot", "delete-bot", "General"],
    ["approval mode", "approvals", "Access"],
    ["mcp setup", "approvals", "Access"],
    ["manage croffle", "permissions", "Access"],
    ["channel permissions", "channels", "Channels"],
    ["oauth external agents", "connected-apps", "Apps"],
  ])(
    "names the part of the bot's page a search for “%s” opens",
    async (words, panel, tab) => {
      const user = userEvent.setup();
      render(<Harness bots={BOTS} botId={2} />);
      const dialog = await openSettings(user);
      await searchFor(user, dialog, words);
      await user.keyboard("{Enter}");
      expect(window.location.pathname).toBe(
        `/settings/bot-settings/2/${panel}`,
      );
      expect(botTab(dialog, tab)).toHaveAttribute("aria-selected", "true");
    },
  );

  it("finds a bot by its numbered name and keeps it selected when search clears", async () => {
    const bots = Array.from({ length: 7 }, (_, index) => ({
      id: index + 1,
      name:
        index === 0 || index === 6
          ? "Project Scout"
          : `Bot ${String(index + 1)}`,
      sessionId: BigInt(index + 11),
    }));
    const user = userEvent.setup();
    render(<Harness bots={bots} botId={1} />);
    const dialog = await openSettings(user);
    const name = "Project Scout (2)";
    await searchFor(user, dialog, "pRoJ ScO (2)");
    expect(
      within(dialog).queryByRole("button", { name: "Project Scout (1)" }),
    ).toBeNull();
    const result = within(dialog).getByRole("button", { name });
    expect(within(result).getByText("Bot settings")).toBeInTheDocument();
    await user.click(result);
    expect(await shownRegion(name)).toBeVisible();
    expect(window.location.pathname).toBe("/settings/bot-settings/7");
    expect(window.location.search).toBe("");

    await user.clear(
      within(dialog).getByRole("searchbox", { name: "Search settings" }),
    );
    expect(within(dialog).getByRole("region", { name })).toBeVisible();
    expect(
      within(sections(dialog)).getByRole("button", { name: "Bot settings" }),
    ).toHaveAttribute("aria-current", "page");
  });

  it("opens an exact bot name before a matching setting on Enter", async () => {
    const user = userEvent.setup();
    render(<Harness bots={BOTS} botId={2} />);
    const dialog = await openSettings(user);
    await searchFor(user, dialog, "hELPer");
    expect(
      within(dialog).getByRole("button", { name: "Helper model" }),
    ).toBeVisible();
    await user.keyboard("{Enter}");
    expect(await shownRegion("Helper")).toBeVisible();
    expect(window.location.pathname).toBe("/settings/bot-settings/1");
  });

  it("leaves the part a search opened when another search or the bot is chosen", async () => {
    const user = userEvent.setup();
    render(<Harness bots={BOTS} botId={2} />);
    const dialog = await openSettings(user);
    await searchFor(user, dialog, "manage croffle");
    await user.keyboard("{Enter}");
    await searchFor(user, dialog, "oauth external agents");
    await user.keyboard("{Enter}");
    expect(botTab(dialog, "Apps")).toHaveAttribute("aria-selected", "true");

    await user.clear(
      within(dialog).getByRole("searchbox", { name: "Search settings" }),
    );
    await chooseBot(user, dialog, "Second");
    expect(window.location.pathname).toBe("/settings/bot-settings/2");
    expect(botTab(dialog, "General")).toHaveAttribute("aria-selected", "true");
  });

  it("names each chosen bot tab without adding workspace history", async () => {
    server.ai = { accounts: [], bots: [{ bot_id: 2, steps: [UNBOUND] }] };
    server.approvals = {
      bots: [{ bot_id: 2, approvals: uniform("auto") }],
    };
    server.permissions = {
      bots: [{ bot_id: 2, permissions: { manage: false } }],
    };
    const page = "/settings/bot-settings/2";
    window.history.replaceState(null, "", page);
    const user = userEvent.setup();
    render(<Harness bots={BOTS} />);
    const dialog = await screen.findByRole("region", { name: "Settings" });
    await shownRegion("Second");
    const entries = window.history.length;
    const shows = async (tab: string, path: string) => {
      await waitFor(() => {
        expect(botTab(dialog, tab)).toHaveAttribute("aria-selected", "true");
      });
      expect(within(dialog).getByRole("tabpanel", { name: tab })).toBeVisible();
      expect(window.location.pathname).toBe(path);
    };
    await shows("General", page);

    // Choosing a tab moves nothing on it.
    await openTab(user, dialog, "Access");
    await shows("Access", `${page}/approvals`);
    expect(botTab(dialog, "Access")).toHaveFocus();
    expect(document.getElementById("approvals")).not.toHaveAttribute(
      "data-settings-highlight",
    );
    // Neither does choosing it again, nor is that another entry.
    await user.click(botTab(dialog, "Access"));
    expect(window.history.length).toBe(entries);

    // Another part of the same tab has an address of its own.
    await user.click(
      within(dialog).getByRole("link", { name: "Link to Permissions" }),
    );
    await shows("Access", `${page}/permissions`);
    await waitFor(() => {
      expect(
        within(dialog).getByRole("switch", { name: "Manage Croffle" }),
      ).toHaveFocus();
    });

    // The arrow keys choose a tab at once.
    act(() => {
      botTab(dialog, "Access").focus();
    });
    await user.keyboard("{ArrowRight}");
    await shows("Channels", `${page}/channels`);
    expect(botTab(dialog, "Channels")).toHaveFocus();
    await user.keyboard("{End}");
    await shows("Apps", `${page}/connected-apps`);
    expect(window.history.length).toBe(entries);

    // Another bot starts on its first tab.
    await chooseBot(user, dialog, "Helper");
    await shownRegion("Helper");
    await shows("General", "/settings/bot-settings/1");

    await chooseBot(user, dialog, "Second");
    await shows("General", page);
    await openTab(user, dialog, "Access");
    await shows("Access", `${page}/approvals`);
    expect(window.history.length).toBe(entries);
    expect(writes()).toEqual([]);
  });

  it("goes from a linked setting to its page in the list on phones", async () => {
    vi.stubGlobal("matchMedia", (media: string) => ({
      matches: false,
      media,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }));
    window.history.replaceState(null, "", "/settings/privacy/items/reports");
    const user = userEvent.setup();
    render(<Harness />);
    const dialog = await screen.findByRole("region", { name: "Settings" });
    await user.click(
      within(dialog).getByRole("button", { name: "Back to settings" }),
    );
    expect(window.location.pathname).toBe("/settings");
    expect(
      within(dialog).getByRole("button", { name: "General" }),
    ).toHaveFocus();
  });

  it("returns to the chat it was opened over, also after a reload", async () => {
    window.history.replaceState(null, "", "/chats/21");
    const user = userEvent.setup();
    const view = render(<Harness />);
    await openSettings(user, "Integrations");
    expect(window.location.pathname).toBe("/settings/integrations");

    view.unmount();
    render(<Harness />);
    expect(await shownRegion("Integrations")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Close" }));
    expect(screen.queryByRole("region", { name: "Settings" })).toBeNull();
    expect(window.location.pathname).toBe("/chats/21");
  });

  it("closes a link opened without a chat to the start page", async () => {
    window.history.replaceState(null, "", "/settings/nodes");
    const user = userEvent.setup();
    render(<Harness />);
    expect(await shownRegion("Nodes")).toBeVisible();

    await user.click(screen.getByRole("button", { name: "Close" }));
    expect(screen.queryByRole("region", { name: "Settings" })).toBeNull();
    expect(window.location.pathname).toBe("/");
  });

  it("dismisses temporary pages on browser Back and does not reopen them on Forward", async () => {
    window.history.replaceState(null, "", "/chats/20");
    window.history.pushState(null, "", "/chats/21");
    const user = userEvent.setup();
    render(<Harness bots={BOTS} />);
    const entries = window.history.length;
    const dialog = await openSettings(user);
    await user.click(
      within(sections(dialog)).getByRole("button", { name: "Integrations" }),
    );
    expect(window.location.pathname).toBe("/settings/integrations");
    expect(window.history.length).toBe(entries);

    window.history.back();
    await waitFor(() => {
      expect(dialog).not.toBeInTheDocument();
      expect(window.location.pathname).toBe("/chats/20");
    });
    window.history.forward();
    await waitFor(() => {
      expect(window.location.pathname).toBe("/chats/21");
    });
    expect(screen.queryByRole("region", { name: "Settings" })).toBeNull();
  });

  it("goes back from a page to the list on phones, on the entry used", async () => {
    vi.stubGlobal("matchMedia", (media: string) => ({
      matches: false,
      media,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }));
    const user = userEvent.setup();
    render(<Harness />);
    const dialog = await openSettings(user);
    expect(window.location.pathname).toBe("/settings");
    const entry = within(dialog).getByRole("button", { name: "General" });
    await user.click(entry);
    expect(window.location.pathname).toBe("/settings/general");

    window.history.back();
    await waitFor(() => {
      expect(entry).toHaveFocus();
    });
    expect(entry).not.toHaveAttribute("aria-current");
    expect(window.location.pathname).toBe("/settings");
  });
});

describe("helper model", () => {
  it("is found by what it does and focuses its account", async () => {
    const user = userEvent.setup();
    render(<Harness bots={BOTS} />);
    const dialog = await openSettings(user);
    for (const words of ["chat titles", "organize", "luna"]) {
      await searchFor(user, dialog, words);
      expect(
        within(dialog).getByRole("button", { name: "Helper model" }),
      ).toBeInTheDocument();
    }
    await user.keyboard("{Enter}");

    const page = await within(dialog).findByRole("region", {
      name: "Chat organization",
    });
    const account = await within(page).findByRole("combobox", {
      name: "Account",
    });
    await waitFor(() => {
      expect(account).toHaveFocus();
    });
    expect(account.textContent).toBe("Automatic");
  });

  it("stays shown across Settings pages, and loads anew each time Settings opens", async () => {
    const user = userEvent.setup();
    render(<Harness bots={BOTS} />);
    const dialog = await openSettings(user);
    await within(dialog).findByRole("combobox", { name: "Account" });

    // From here on the engine never answers the helper model.
    vi.stubGlobal(
      "fetch",
      vi.fn((path: string, init: RequestInit) =>
        path === "/api/ai/helper"
          ? new Promise<Response>(() => undefined)
          : handle(path, init),
      ),
    );
    await user.click(within(dialog).getByRole("button", { name: "Devices" }));
    await user.click(within(dialog).getByRole("button", { name: "General" }));
    expect(
      within(dialog).getByRole("combobox", { name: "Account" }).textContent,
    ).toBe("Automatic");

    await user.click(within(dialog).getByRole("button", { name: "Close" }));
    const again = await openSettings(user);
    const helper = within(again).getByRole("region", {
      name: "Chat organization",
    });
    expect(within(helper).getByText("Loading…")).toBeInTheDocument();
    expect(
      within(again).queryByRole("combobox", { name: "Account" }),
    ).not.toBeInTheDocument();
  });
});

describe("archived chats", () => {
  const chat = (
    id: number,
    title: string,
    fields: Partial<ChatRoom> = {},
  ): ChatRoom => ({
    id,
    botId: 1,
    members: [],
    title,
    folderId: null,
    pinned: false,
    archived: true,
    activity: id,
    ...fields,
  });
  /**
   * The archived folder "Old" holds "Inside" and the archived "Older".
   * Outside it, "Done" (in "Work"), "Other", and "Team" and "Plan" (each
   * with both bots) are archived, and so is Helper's never used General chat.
   */
  const TREE: ChatTree = {
    folders: [
      { id: 1, title: "Work", archived: false },
      { id: 2, title: "Old", archived: true },
    ],
    chats: [
      chat(11, "General", { activity: 0 }),
      chat(101, "Done", { folderId: 1 }),
      chat(102, "Inside", { folderId: 2, archived: false }),
      chat(103, "Live", { archived: false }),
      chat(104, "Other", { botId: 2 }),
      chat(105, "Team", { members: [1, 2] }),
      chat(106, "Older", { folderId: 2 }),
      chat(107, "Plan", { members: [2, 1], botId: 2 }),
    ],
  };

  /** Opens the archive from the Settings list; returns its page. */
  async function openArchive(user: UserEvent) {
    const dialog = await openSettings(user, "Archived chats");
    return within(dialog).findByRole("region", { name: "Archived chats" });
  }

  /** The selectable archive entries, in their visible order. */
  function archiveEntries(page: HTMLElement) {
    return within(within(page).getByRole("list", { name: "Archived" }))
      .getAllByRole("button")
      .map((button) => button.querySelector(".truncate")?.textContent);
  }

  async function selectArchive(
    user: UserEvent,
    page: HTMLElement,
    title: string,
  ) {
    const entry = within(page).getByRole("button", {
      name: new RegExp(`^${title} (?:Chat|Folder)\\b`, "u"),
    });
    // A chat would open.
    if (entry.textContent.includes("Folder")) await user.click(entry);
    else await user.hover(entry);
    return within(page).getByRole("button", {
      name: new RegExp(`^Restore (?:chat|folder): ${title}$`, "u"),
    });
  }

  /** The engine's tree, with archive changes applied once confirmed. */
  function ArchiveEngine({
    calls,
    initial = TREE,
    bots = BOTS,
  }: {
    readonly calls: TreeChange[];
    readonly initial?: ChatTree;
    readonly bots?: readonly Bot[];
  }) {
    const [tree, setTree] = useState(initial);
    return (
      <Harness
        bots={bots}
        tree={tree}
        changeTree={(change) => {
          calls.push(change);
          if (change.op !== "archive") {
            return Promise.reject(new Error("not an archive change"));
          }
          const archived = <T extends { id: number }>(item: T) =>
            item.id === change.id
              ? { ...item, archived: change.archived }
              : item;
          setTree((now) =>
            change.kind === "chat"
              ? { ...now, chats: now.chats.map(archived) }
              : { ...now, folders: now.folders.map(archived) },
          );
          return Promise.resolve(change.id);
        }}
      />
    );
  }

  it("lists archived chats of every bot with folder details and restores the selected item in place", async () => {
    const calls: TreeChange[] = [];
    const user = userEvent.setup();
    render(<ArchiveEngine calls={calls} />);
    const page = await openArchive(user);

    await pickOption(
      user,
      within(page).getByRole("combobox", { name: "Sort" }),
      "By name",
    );
    expect(archiveEntries(page)).toEqual([
      "Done",
      "Old",
      "Other",
      "Plan",
      "Team",
    ]);
    // A folder says what returns with it; a chat names its bots, the lead
    // first, and its folder.
    for (const [title, detail] of [
      ["Old", "Folder · 1 chat"],
      ["Plan", "Chat · Second, Helper"],
      ["Team", "Chat · Helper, Second"],
      ["Other", "Chat · Second"],
      ["Done", "Chat · Helper · In Work"],
    ] as const) {
      const restore = await selectArchive(user, page, title);
      expect(restore).toHaveAccessibleDescription(detail);
      await user.click(
        within(page).getByRole("button", { name: "Back to list" }),
      );
    }

    // Restoring the folder shows what was archived inside it, in place.
    await user.click(await selectArchive(user, page, "Old"));
    expect(calls).toEqual([
      { op: "archive", kind: "folder", id: 2, archived: false },
    ]);
    await waitFor(() => {
      expect(archiveEntries(page)).toEqual([
        "Done",
        "Older",
        "Other",
        "Plan",
        "Team",
      ]);
    });
    await waitFor(() => {
      expect(
        within(page).getByRole("button", { name: /^Older Chat /u }),
      ).toHaveFocus();
    });
    expect(
      await selectArchive(user, page, "Older"),
    ).toHaveAccessibleDescription("Chat · Helper · In Old");
  });

  it("keeps focus on the page once its last item was restored", async () => {
    const calls: TreeChange[] = [];
    const user = userEvent.setup();
    render(
      <ArchiveEngine
        calls={calls}
        initial={{ folders: [], chats: [chat(104, "Other", { botId: 2 })] }}
      />,
    );
    const page = await openArchive(user);

    await user.click(await selectArchive(user, page, "Other"));
    expect(calls).toEqual([
      { op: "archive", kind: "chat", id: 104, archived: false },
    ]);
    // The list is gone; focus stays where it was rather than at the top.
    await waitFor(() => {
      expect(document.getElementById("archived-chats")).toHaveFocus();
    });
    expect(page).toHaveTextContent("No archived chats.");
    expect(within(page).getByText("Restored Other.")).toBeInTheDocument();
  });

  it("explains a failed restore, and needs the engine to restore", async () => {
    let fail: (error: unknown) => void = () => undefined;
    const changeTree = vi.fn(
      () =>
        new Promise<number>((_, reject) => {
          fail = reject;
        }),
    );
    const user = userEvent.setup();
    const view = render(
      <Harness bots={BOTS} tree={TREE} changeTree={changeTree} />,
    );
    const page = await openArchive(user);
    const done = await selectArchive(user, page, "Done");

    await user.click(done);
    expect(page).toHaveTextContent("Restored Done.");
    await act(async () => {
      fail(new RequestError(404, "not_found"));
      await Promise.resolve();
    });
    expect(await within(page).findByRole("alert")).toHaveTextContent(
      "Couldn't restore Done. This item no longer exists.",
    );
    expect(page).not.toHaveTextContent("Restored Done.");
    expect(done).toBeEnabled();
    await user.click(
      within(page).getByRole("button", { name: "Back to list" }),
    );
    expect(archiveEntries(page)).toContain("Done");
    await selectArchive(user, page, "Done");

    view.rerender(
      <Harness
        bots={BOTS}
        tree={TREE}
        changeTree={changeTree}
        online={false}
      />,
    );
    expect(done).toBeDisabled();
    await user.click(
      within(page).getByRole("button", { name: "Back to list" }),
    );
    expect(await selectArchive(user, page, "Old")).toBeDisabled();
    expect(page).toHaveTextContent("Connect to the engine to restore chats.");
    expect(changeTree).toHaveBeenCalledTimes(1);
  });

  it("says when the archive is loading or empty", async () => {
    const user = userEvent.setup();
    const view = render(<Harness bots={BOTS} />);
    const page = await openArchive(user);
    expect(page).toHaveTextContent("Loading…");
    expect(
      within(within(page).getByRole("list", { name: "Archived" })).queryByRole(
        "button",
      ),
    ).toBeNull();

    view.rerender(<Harness bots={BOTS} tree={{ folders: [], chats: [] }} />);
    expect(page).toHaveTextContent("No archived chats.");
    expect(
      within(within(page).getByRole("list", { name: "Archived" })).queryByRole(
        "listitem",
      ),
    ).toBeNull();
    // An empty archive has nothing to restore, so it never asks to connect.
    view.rerender(
      <Harness bots={BOTS} tree={{ folders: [], chats: [] }} online={false} />,
    );
    expect(page).not.toHaveTextContent("Connect to the engine");
  });

  it("finds the one archive by search, also without bots", async () => {
    const user = userEvent.setup();
    render(<ArchiveEngine calls={[]} bots={[]} />);
    const dialog = await openSettings(user);
    await user.type(
      within(dialog).getByRole("searchbox", { name: "Search settings" }),
      "unarchive",
    );
    const results = within(dialog).getByRole("list", {
      name: "Search results",
    });
    expect(within(results).getAllByRole("button")).toEqual([
      within(results).getByRole("button", { name: "Archived chats" }),
    ]);

    await user.keyboard("{Enter}");
    const page = await within(dialog).findByRole("region", {
      name: "Archived chats",
    });
    await waitFor(() => {
      expect(
        within(page).getByRole("searchbox", { name: "Search archived chats" }),
      ).toHaveFocus();
    });
    expect(document.getElementById("archived-chats")).toHaveAttribute(
      "data-settings-highlight",
    );
  });
});
