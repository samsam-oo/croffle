import { create } from "@bufbuild/protobuf";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { useState } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import type {
  Bot,
  ChatRoom,
  ChatTree,
  Device,
  NodeInfo,
  TreeChange,
} from "../connection";
import { RequestError } from "../connection/http";
import { useTheme } from "../theme/useTheme";
import { settingsRevisions } from "./revisions";
import { SettingsDialog } from "./SettingsDialog";
import { TelemetryNotice } from "./TelemetryNotice";
import { useTelemetry } from "./useTelemetry";

/** Not a real key; only proves which device the requests belong to. */
const KEY = "fake-device-key-for-tests-only";
const GOOD_CODE = "fake-one-use-code";

interface Call {
  method: string;
  path: string;
  body: unknown;
}

/** An in-memory engine for the telemetry and OLLO routes. */
const server = {
  telemetry: null as {
    enabled: boolean;
    asked: boolean;
    configured: boolean;
  } | null,
  hosted: null as { configured: boolean; logged_in: boolean } | null,
  /** Settled before a telemetry choice is answered, when set. */
  hold: null as Promise<void> | null,
  /** Telemetry choices still to refuse with a server error. */
  failures: 0,
  /** What GET /api/ai answers: accounts and each bot's model order. */
  ai: { accounts: [] as unknown[], bots: [] as unknown[] },
  /** What GET /api/ai/approvals answers: each bot's approval policy. */
  approvals: { bots: [] as unknown[] },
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
  if (route.includes("/api/hosted") && server.hosted === null) {
    return new Response("Not Found", { status: 404 });
  }
  const telemetry = server.telemetry ?? {
    enabled: false,
    asked: false,
    configured: false,
  };
  const hosted = server.hosted ?? { configured: false, logged_in: false };
  switch (route) {
    case "GET /api/telemetry":
      return json(200, telemetry);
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
    case "GET /api/ai":
      return json(200, server.ai);
    case "GET /api/ai/approvals":
      return json(200, server.approvals);
    case "GET /api/ai/helper":
      return json(200, { account_id: null, model: "" });
    case "GET /api/hosted":
      return json(200, hosted);
    case "POST /api/hosted/login":
      if (body?.["code"] !== GOOD_CODE) {
        return json(403, { error: "forbidden" });
      }
      server.hosted = { ...hosted, logged_in: true };
      return json(200, server.hosted);
    case "POST /api/hosted/logout":
      server.hosted = { ...hosted, logged_in: false };
      return json(200, server.hosted);
    case "POST /api/connect":
      return isConnectRead(body)
        ? json(200, {
            url: "https://engine.example.com/mcp",
            profile: {
              name: `App profile ${String(body.bot_id)}`,
              description: "",
              capabilities: [],
            },
            grants: [],
            notes: [],
            items: [],
          })
        : json(400, { error: "invalid" });
    default:
      return json(404, { error: "not_found" });
  }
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

/** Every POST but the one that only reads. */
function writes(): Call[] {
  return server.calls.filter(
    (call) =>
      call.method === "POST" &&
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
  bots = [],
  botId,
  tree,
  changeTree,
  online = true,
  nodes = [],
  engineKey = KEY,
}: {
  readonly nodes?: readonly NodeInfo[];
  /** Empty until the device's stored key is read. */
  readonly engineKey?: string;
  readonly revision?: bigint;
  readonly bots?: readonly Bot[];
  /** The bot the chat shows. */
  readonly botId?: number;
  readonly tree?: ChatTree;
  readonly changeTree?: (change: TreeChange) => Promise<number>;
  readonly online?: boolean;
}) {
  const telemetry = useTelemetry(KEY, true, revision);
  const { theme, toggleTheme } = useTheme();
  return (
    <>
      <TelemetryNotice telemetry={telemetry} />
      <SettingsDialog
        telemetry={telemetry}
        engineKey={engineKey}
        bots={bots}
        aiRevision={0n}
        approvalsRevision={0n}
        mcpRevision={0n}
        integrationsRevision={0n}
        channelsRevision={0n}
        botId={botId}
        theme={theme}
        onToggleTheme={toggleTheme}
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
  const dialog = await screen.findByRole("dialog", { name: "Settings" });
  if (page !== undefined) {
    await user.click(within(dialog).getByRole("button", { name: page }));
  }
  return dialog;
}

/** The sidebar's sections, where Bot settings lists its bots. */
function sections(dialog: HTMLElement) {
  return within(dialog).getByRole("navigation", { name: "Settings sections" });
}

/** The Bot settings disclosure in the sidebar. */
function botSettings(dialog: HTMLElement) {
  return within(sections(dialog)).getByRole("button", {
    name: "Bot settings",
  });
}

/** Expands Bot settings in the sidebar; returns its list of bots. */
async function expandBots(user: UserEvent, dialog: HTMLElement) {
  await user.click(botSettings(dialog));
  return within(sections(dialog)).getByRole("list", { name: "Bots" });
}

/** Opens Settings, then the bot `name` from the sidebar. */
async function openBot(user: UserEvent, name: string) {
  const dialog = await openSettings(user);
  const list = await expandBots(user, dialog);
  await user.click(within(list).getByRole("button", { name }));
  await within(dialog).findByRole("region", { name });
  return dialog;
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
  server.hosted = { configured: false, logged_in: false };
  server.hold = null;
  server.failures = 0;
  server.ai = { accounts: [], bots: [] };
  server.approvals = { bots: [] };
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
    await openSettings(user, "Privacy");
    expect(await reportsSwitch()).not.toBeChecked();
    crash();
    await act(() => Promise.resolve());
    expect(reports()).toEqual([]);
  });

  it("stays out of the way when the engine has no telemetry routes", async () => {
    server.telemetry = null;
    server.hosted = null;
    const user = userEvent.setup();
    render(<Harness />);

    const dialog = await openSettings(user, "Privacy");
    expect(
      await within(dialog).findByText(
        "Not available from this engine. Nothing is sent.",
      ),
    ).toBeInTheDocument();
    expect(await reportsSwitch()).toBeDisabled();
    await user.click(within(dialog).getByRole("button", { name: "OLLO" }));
    expect(
      await within(dialog).findByText("Not available from this engine."),
    ).toBeInTheDocument();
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
    await openSettings(user, "Privacy");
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

  it("logs in to OLLO with a masked one-use code and logs out", async () => {
    server.hosted = { configured: true, logged_in: false };
    const user = userEvent.setup();
    render(<Harness />);
    await openSettings(user, "OLLO");

    const field = await screen.findByLabelText("One-time code");
    expect(field).toHaveAttribute("type", "password");
    expect(field).toHaveAttribute("autocomplete", "off");

    await user.type(field, "not a code");
    await user.click(screen.getByRole("button", { name: "Log in" }));
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Enter the code exactly as shown",
    );
    expect(field).toHaveValue("");

    await user.type(field, "fake-rejected-code");
    await user.click(screen.getByRole("button", { name: "Log in" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "The code was rejected.",
    );
    expect(field).toHaveValue("");

    await user.type(field, GOOD_CODE);
    await user.click(screen.getByRole("button", { name: "Log in" }));
    expect(await screen.findByText(/^Logged in\./u)).toBeInTheDocument();
    expect(document.body).not.toHaveTextContent(GOOD_CODE);

    await user.click(screen.getByRole("button", { name: "Log out" }));
    expect(await screen.findByLabelText("One-time code")).toHaveValue("");
    expect(
      server.calls
        .filter((call) => call.path.startsWith("/api/hosted/"))
        .map((call) => call.body),
    ).toEqual([{ code: "fake-rejected-code" }, { code: GOOD_CODE }, {}]);
  });

  it("tracks the newest telemetry, AI setting, approval policy, and AI run changes", () => {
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
      ]),
    ).toEqual({
      telemetry: 1n,
      ai: 5n,
      aiRuns: 8n,
      approvals: 10n,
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
      telemetry: 0n,
      ai: 2n,
      aiRuns: 0n,
      approvals: 1n,
      mcp: 0n,
      integrations: 0n,
      channels: 0n,
    });
    expect(settingsRevisions([])).toEqual({
      telemetry: 0n,
      ai: 0n,
      aiRuns: 0n,
      approvals: 0n,
      mcp: 0n,
      integrations: 0n,
      channels: 0n,
    });
  });

  it("explains an engine without OLLO", async () => {
    const user = userEvent.setup();
    render(<Harness />);
    await openSettings(user, "OLLO");

    expect(
      await screen.findByText(
        "Not set up on this engine. croffle works fully without it.",
      ),
    ).toBeInTheDocument();
    expect(screen.queryByLabelText("One-time code")).not.toBeInTheDocument();
  });

  it("retries a failed report choice from the setting", async () => {
    server.telemetry = { enabled: true, asked: true, configured: true };
    server.failures = 1;
    const user = userEvent.setup();
    render(<Harness />);
    await openSettings(user, "Privacy");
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

describe("settings pages", () => {
  it("opens on Appearance and switches the theme for this browser", async () => {
    const user = userEvent.setup();
    const view = render(<Harness />);
    let dialog = await openSettings(user);

    let page = within(dialog).getByRole("region", { name: "Appearance" });
    expect(
      within(dialog).getByRole("button", { name: "Appearance" }),
    ).toHaveAttribute("aria-current", "page");
    let light = within(page).getByRole("button", { name: "Light" });
    let dark = within(page).getByRole("button", { name: "Dark" });
    expect(light).toHaveAttribute("aria-pressed", "true");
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
    dialog = await screen.findByRole("dialog", { name: "Settings" });
    page = within(dialog).getByRole("region", { name: "Appearance" });
    light = within(page).getByRole("button", { name: "Light" });
    dark = within(page).getByRole("button", { name: "Dark" });
    expect(dark).toHaveAttribute("aria-pressed", "true");

    await user.click(light);
    expect(document.documentElement).not.toHaveClass("dark");
    expect(light).toHaveAttribute("aria-pressed", "true");
  });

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
    "finds the model order by provider, model, effort, or fallback and focuses %s",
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
      const search = within(dialog).getByRole("searchbox", {
        name: "Search settings",
      });

      // One entry for the whole order: no separate provider or default model.
      for (const words of [
        "provider",
        "model",
        "default model",
        "fallback",
        "model order",
        "effort",
        "reasoning",
        "fast",
      ]) {
        await user.clear(search);
        await user.type(search, words);
        expect(
          within(dialog).getByRole("button", { name: "Model order" }),
        ).toBeInTheDocument();
        for (const gone of ["Provider", "Default model", "Account order"]) {
          expect(
            within(dialog).queryByRole("button", { name: gone }),
          ).not.toBeInTheDocument();
        }
      }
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
    const auto = Object.fromEntries(
      [
        "commands",
        "computer",
        "channels",
        "soul",
        "skills",
        "schedules",
        "bots",
      ].map((kind) => [kind, "auto"]),
    );
    server.ai = {
      accounts: [],
      bots: [1, 2].map((id) => ({ bot_id: id, steps: [UNBOUND] })),
    };
    server.approvals = {
      bots: [
        { bot_id: 1, approvals: auto },
        { bot_id: 2, approvals: { ...auto, bots: "manual" } },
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
    expect(mode).toHaveDisplayValue("Custom");
    await waitFor(() => {
      expect(mode).toHaveFocus();
    });
    expect(document.getElementById("approvals")).toHaveAttribute(
      "data-settings-highlight",
    );

    // Clearing the search shows the bot in the expanded sidebar, from where
    // any other bot is one press away.
    await user.clear(search);
    expect(botSettings(dialog)).toHaveAttribute("aria-expanded", "true");
    const list = within(sections(dialog)).getByRole("list", { name: "Bots" });
    expect(
      within(list).getByRole("button", { name: "Second" }),
    ).toHaveAttribute("aria-current", "page");
    await user.click(within(list).getByRole("button", { name: "Helper" }));
    expect(
      await within(dialog).findByRole("region", { name: "Helper" }),
    ).toBeInTheDocument();
    await waitFor(() => {
      expect(
        within(dialog).getByRole("combobox", { name: "Approval mode" }),
      ).toHaveDisplayValue("Auto");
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

  it("opens the connected apps of the chat's bot from a search, and each other bot's own", async () => {
    server.ai = {
      accounts: [],
      bots: [1, 2].map((id) => ({ bot_id: id, steps: [UNBOUND] })),
    };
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
    expect(
      within(page).getByText("Profile: App profile 2"),
    ).toBeInTheDocument();
    const apps = within(page).getByRole("region", { name: "Connected apps" });
    await waitFor(() => {
      expect(apps).toHaveAttribute("data-settings-highlight");
    });
    expect(apps).toContainElement(document.activeElement as HTMLElement);

    await user.clear(search);
    await user.click(
      within(sections(dialog)).getByRole("button", { name: "Helper" }),
    );
    expect(
      await within(dialog).findByText("Profile: App profile 1"),
    ).toBeInTheDocument();
    expect(
      within(dialog).queryByText("Profile: App profile 2"),
    ).not.toBeInTheDocument();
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

  it("lists the bots under Bot settings in the sidebar and switches between them beside it", async () => {
    server.ai = {
      accounts: [],
      bots: [1, 2].map((id) => ({ bot_id: id, steps: [UNBOUND] })),
    };
    const user = userEvent.setup();
    render(<Harness bots={BOTS} botId={1} />);
    const dialog = await openSettings(user);
    const toggle = botSettings(dialog);
    expect(toggle).toHaveAttribute("aria-expanded", "false");
    expect(
      within(dialog).queryByRole("list", { name: "Bots" }),
    ).not.toBeInTheDocument();

    // Expanding lists each bot once, in order, inside the sidebar, and opens
    // nothing.
    const list = await expandBots(user, dialog);
    expect(toggle).toHaveAttribute("aria-expanded", "true");
    expect(within(dialog).getAllByRole("list", { name: "Bots" })).toEqual([
      list,
    ]);
    const helper = within(list).getByRole("button", { name: "Helper" });
    const second = within(list).getByRole("button", { name: "Second" });
    expect(within(list).getAllByRole("button")).toEqual([helper, second]);
    for (const entry of [helper, second]) {
      expect(entry).not.toHaveAttribute("aria-current");
    }
    expect(
      within(dialog).getByRole("region", { name: "Appearance" }),
    ).toBeInTheDocument();
    expect(
      within(dialog).queryByRole("region", { name: "Bot settings" }),
    ).not.toBeInTheDocument();

    // A bot opens its settings straight beside the sidebar, which stays open:
    // its model order, then its approvals, on one page.
    await user.click(second);
    const page = await within(dialog).findByRole("region", { name: "Second" });
    const parts = ["Model order", "Approvals"].map((name) =>
      within(page).getByRole("region", { name }),
    );
    expect(
      within(page)
        .getAllByRole("region")
        .filter((region) => parts.includes(region)),
    ).toEqual(parts);
    expect(dialog.querySelectorAll('[data-slot="settings-page"]')).toHaveLength(
      1,
    );
    expect(second).toHaveAttribute("aria-current", "page");
    expect(toggle).toHaveAttribute("aria-expanded", "true");
    expect(
      within(dialog).queryByRole("button", { name: "Back to bots" }),
    ).not.toBeInTheDocument();

    // Another bot is one press away.
    await user.click(helper);
    expect(
      await within(dialog).findByRole("region", { name: "Helper" }),
    ).toBeInTheDocument();
    expect(
      within(dialog).queryByRole("region", { name: "Second" }),
    ).not.toBeInTheDocument();
    expect(helper).toHaveAttribute("aria-current", "page");
    expect(second).not.toHaveAttribute("aria-current");

    // Collapsing hides the bots but keeps the shown one.
    await user.click(toggle);
    expect(toggle).toHaveAttribute("aria-expanded", "false");
    expect(
      within(dialog).queryByRole("list", { name: "Bots" }),
    ).not.toBeInTheDocument();
    expect(
      within(dialog).getByRole("region", { name: "Helper" }),
    ).toBeInTheDocument();
    const again = await expandBots(user, dialog);
    expect(
      within(again).getByRole("button", { name: "Helper" }),
    ).toHaveAttribute("aria-current", "page");
    // Browsing wrote nothing.
    expect(writes()).toEqual([]);
  });

  it("lists even one bot, and says when there are none", async () => {
    const user = userEvent.setup();
    const view = render(
      <Harness bots={[{ id: 1, name: "Helper", sessionId: 11n }]} botId={1} />,
    );
    let dialog = await openSettings(user);
    const list = await expandBots(user, dialog);
    expect(within(list).getAllByRole("button")).toEqual([
      within(list).getByRole("button", { name: "Helper" }),
    ]);

    // Settings is still open after a reload.
    view.unmount();
    render(<Harness />);
    dialog = await screen.findByRole("dialog", { name: "Settings" });
    await user.click(botSettings(dialog));
    expect(botSettings(dialog)).toHaveAttribute("aria-expanded", "true");
    expect(
      within(sections(dialog)).getByText("No bots yet."),
    ).toBeInTheDocument();
    expect(
      within(dialog).getByRole("region", { name: "Appearance" }),
    ).toBeInTheDocument();

    // No search leads to a bot's settings either.
    const search = within(dialog).getByRole("searchbox", {
      name: "Search settings",
    });
    for (const words of ["model order", "approval mode"]) {
      await user.clear(search);
      await user.type(search, words);
      for (const gone of ["Model order", "Approvals"]) {
        expect(
          within(dialog).queryByRole("button", { name: gone }),
        ).not.toBeInTheDocument();
      }
    }
  });

  it("tells bots with the same name apart by their order", async () => {
    const twins: Bot[] = [
      { id: 3, name: "Helper", sessionId: 13n },
      { id: 5, name: "Helper", sessionId: 15n },
    ];
    const user = userEvent.setup();
    render(<Harness bots={twins} />);
    const dialog = await openSettings(user);
    const list = await expandBots(user, dialog);

    const first = within(list).getByRole("button", { name: "Helper (1)" });
    const second = within(list).getByRole("button", { name: "Helper (2)" });
    expect(within(list).getAllByRole("button")).toEqual([first, second]);

    await user.click(second);
    await within(dialog).findByRole("region", { name: "Helper (2)" });
    // The page is that of the chosen bot, not of its twin.
    await waitFor(() => {
      expect(
        server.calls
          .filter((call) => call.path === "/api/connect")
          .map((call) => call.body),
      ).toEqual([{ op: "get", bot_id: 5 }]);
    });
    expect(second).toHaveAttribute("aria-current", "page");
    expect(first).not.toHaveAttribute("aria-current");
  });

  it("walks the bots with the arrow keys only while Bot settings is expanded", async () => {
    const user = userEvent.setup();
    render(<Harness bots={BOTS} />);
    const dialog = await openSettings(user);
    const list = await expandBots(user, dialog);
    const toggle = botSettings(dialog);
    const accounts = within(sections(dialog)).getByRole("button", {
      name: "AI Accounts",
    });

    await user.keyboard("{ArrowDown}");
    expect(within(list).getByRole("button", { name: "Helper" })).toHaveFocus();
    await user.keyboard("{ArrowDown}");
    expect(within(list).getByRole("button", { name: "Second" })).toHaveFocus();
    await user.keyboard("{ArrowDown}");
    expect(accounts).toHaveFocus();
    await user.keyboard("{ArrowUp}");
    await user.keyboard("{Enter}");
    expect(
      await within(dialog).findByRole("region", { name: "Second" }),
    ).toBeInTheDocument();

    await user.click(toggle);
    expect(toggle).toHaveAttribute("aria-expanded", "false");
    await user.keyboard("{ArrowDown}");
    expect(accounts).toHaveFocus();
  });

  it("reveals the bots from a search for Bot settings without opening one", async () => {
    const user = userEvent.setup();
    render(<Harness bots={BOTS} botId={2} />);
    const dialog = await openSettings(user);
    const search = within(dialog).getByRole("searchbox", {
      name: "Search settings",
    });

    await user.type(search, "bot settings");
    await user.click(
      within(
        within(dialog).getByRole("list", { name: "Search results" }),
      ).getByRole("button", { name: "Bot settings" }),
    );

    expect(search).toHaveValue("");
    expect(botSettings(dialog)).toHaveAttribute("aria-expanded", "true");
    const list = within(sections(dialog)).getByRole("list", { name: "Bots" });
    const helper = within(list).getByRole("button", { name: "Helper" });
    expect(helper).toHaveFocus();
    for (const bot of within(list).getAllByRole("button")) {
      expect(bot).not.toHaveAttribute("aria-current");
    }
    expect(
      within(dialog).getByRole("region", { name: "Appearance" }),
    ).toBeInTheDocument();
  });

  it("expands the bots in place on phones and goes back to them from a bot", async () => {
    vi.stubGlobal("matchMedia", (media: string) => ({
      matches: false,
      media,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }));
    const user = userEvent.setup();
    render(<Harness bots={BOTS} botId={1} />);
    const dialog = await openSettings(user);
    const toggle = botSettings(dialog);

    // Expanding stays in the Settings list.
    const list = await expandBots(user, dialog);
    expect(toggle).toHaveFocus();
    const second = within(list).getByRole("button", { name: "Second" });
    await user.click(second);
    expect(
      await within(dialog).findByRole("region", { name: "Second" }),
    ).toBeInTheDocument();

    // One way back, straight to Settings.
    const back = within(dialog).getByRole("button", {
      name: "Back to settings",
    });
    expect(
      within(dialog).getAllByRole("button", { name: /^Back to/u }),
    ).toEqual([back]);
    await user.click(back);
    await waitFor(() => {
      expect(second).toHaveFocus();
    });
    expect(toggle).toHaveAttribute("aria-expanded", "true");
    expect(second).not.toHaveAttribute("aria-current");
    expect(screen.getByRole("dialog", { name: "Settings" })).toBeVisible();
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
      expect(screen.getByRole("dialog", { name: "Settings" })).toBeVisible();
    }
    // Nothing was chosen, so nothing was written.
    expect(
      server.calls.filter((call) => call.path === "/api/ai/settings"),
    ).toEqual([]);

    // Escape with nothing open still closes Settings.
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(
        screen.queryByRole("dialog", { name: "Settings" }),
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
    expect(screen.getByRole("dialog", { name: "Settings" })).toBeVisible();

    // A press elsewhere in Settings closes only the choices.
    await user.click(button);
    await user.click(within(dialog).getByRole("region", { name: "Helper" }));
    expect(
      within(dialog).queryByRole("group", { name: "Account 1" }),
    ).not.toBeInTheDocument();
    expect(button).toHaveAttribute("aria-expanded", "false");
    expect(screen.getByRole("dialog", { name: "Settings" })).toBeVisible();
    // Nothing was chosen, so nothing was written.
    expect(
      server.calls.filter((call) => call.path === "/api/ai/settings"),
    ).toEqual([]);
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
    expect(screen.getByRole("dialog", { name: "Settings" })).toBeVisible();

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
    expect(confirm).toHaveTextContent("This is the device you are using.");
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
    let dialog = await screen.findByRole("dialog", { name: "Settings" });
    expect(
      within(dialog).getByRole("heading", { name: "Nodes" }),
    ).toHaveFocus();
    expect(
      within(dialog).getAllByRole("button", { name: "Approve node" }),
    ).toHaveLength(2);

    await user.click(
      within(dialog).getByRole("button", { name: "Back to settings" }),
    );
    const entry = within(dialog).getByRole("button", { name: "Nodes" });
    expect(entry).toHaveFocus();
    expect(entry).not.toHaveAttribute("aria-current");

    // The Settings button still starts on the list, not on that page.
    await user.click(within(dialog).getByRole("button", { name: "Close" }));
    dialog = await openSettings(user);
    expect(
      within(dialog).queryByRole("region", { name: "Nodes" }),
    ).not.toBeInTheDocument();
  });
});

describe("settings links", () => {
  const changeTree = () => Promise.resolve(0);

  function shownRegion(name: string) {
    return within(screen.getByRole("dialog", { name: "Settings" })).findByRole(
      "region",
      { name },
    );
  }

  it("opens a linked bot's page once the key and the bots arrive", async () => {
    window.history.replaceState(null, "", "/settings/bot-settings/2");
    const entries = window.history.length;
    const view = render(<Harness engineKey="" changeTree={changeTree} />);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();

    view.rerender(<Harness changeTree={changeTree} />);
    const dialog = await screen.findByRole("dialog", { name: "Settings" });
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
      within(sections(dialog)).getByRole("button", { name: "Second" }),
    ).toHaveAttribute("aria-current", "page");
    expect(window.location.pathname).toBe("/settings/bot-settings/2");
    expect(window.history.length).toBe(entries);
    expect(writes()).toEqual([]);
  });

  it("waits for the chat's bot when a link names only Bot settings", async () => {
    window.history.replaceState(null, "", "/settings/bot-settings");
    const view = render(<Harness bots={BOTS} changeTree={changeTree} />);
    await screen.findByRole("dialog", { name: "Settings" });
    expect(window.location.pathname).toBe("/settings/bot-settings");

    view.rerender(
      <Harness
        bots={BOTS}
        botId={2}
        changeTree={changeTree}
        tree={{ folders: [], chats: [] }}
      />,
    );
    expect(await shownRegion("Second")).toBeVisible();
    expect(window.location.pathname).toBe("/settings/bot-settings/2");
  });

  it("never shows another bot for a link to a removed one", async () => {
    window.history.replaceState(null, "", "/settings/bot-settings/9");
    render(<Harness bots={BOTS} />);
    expect(
      await screen.findByText("This page is no longer available."),
    ).toBeVisible();
  });

  it.each([
    "",
    "unknown",
    "Appearance",
    "appearance/1",
    "list",
    "list/1",
    "bot-settings/",
    "bot-settings/02",
    "bot-settings/1/2",
    "bot-settings/9007199254740993",
  ])("opens nothing for /settings/%s and drops it from the address", (page) => {
    window.history.replaceState(null, "", `/settings/${page}#kept`);
    const entries = window.history.length;
    render(<Harness bots={BOTS} />);

    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(window.location.pathname).toBe("/");
    expect(window.location.hash).toBe("#kept");
    expect(window.history.length).toBe(entries);
  });

  it("returns to the chat it was opened over, also after a reload", async () => {
    window.history.replaceState(null, "", "/chats/21");
    const user = userEvent.setup();
    const view = render(<Harness />);
    await openSettings(user, "Privacy");
    expect(window.location.pathname).toBe("/settings/privacy");

    view.unmount();
    render(<Harness />);
    expect(await shownRegion("Privacy")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Close" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(window.location.pathname).toBe("/chats/21");
  });

  it("closes a link opened without a chat to the start page", async () => {
    window.history.replaceState(null, "", "/settings/nodes");
    const user = userEvent.setup();
    render(<Harness />);
    expect(await shownRegion("Nodes")).toBeVisible();

    await user.click(screen.getByRole("button", { name: "Close" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(window.location.pathname).toBe("/");
  });

  it("walks the pages with Back and Forward, down to closed", async () => {
    const user = userEvent.setup();
    render(<Harness bots={BOTS} />);
    const dialog = await openSettings(user);
    expect(window.location.pathname).toBe("/settings/appearance");
    await user.click(
      within(sections(dialog)).getByRole("button", { name: "Privacy" }),
    );
    expect(window.location.pathname).toBe("/settings/privacy");
    const entries = window.history.length;

    window.history.back();
    expect(await shownRegion("Appearance")).toBeVisible();
    expect(screen.getByRole("dialog", { name: "Settings" })).toBe(dialog);

    window.history.back();
    await waitFor(() => {
      expect(dialog).not.toBeInTheDocument();
    });
    expect(window.location.pathname).toBe("/");

    window.history.go(2);
    await screen.findByRole("dialog", { name: "Settings" });
    expect(await shownRegion("Privacy")).toBeVisible();
    expect(window.history.length).toBe(entries);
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
    const entry = within(dialog).getByRole("button", { name: "Privacy" });
    await user.click(entry);
    expect(window.location.pathname).toBe("/settings/privacy");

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
    const search = within(dialog).getByRole("searchbox", {
      name: "Search settings",
    });
    for (const words of ["chat titles", "organize", "luna"]) {
      await user.clear(search);
      await user.type(search, words);
      expect(
        within(dialog).getByRole("button", { name: "Helper model" }),
      ).toBeInTheDocument();
    }
    await user.keyboard("{Enter}");

    const page = await within(dialog).findByRole("region", {
      name: "Helper model",
    });
    const account = await within(page).findByRole("combobox", {
      name: "Account",
    });
    await waitFor(() => {
      expect(account).toHaveFocus();
    });
    expect(account).toHaveDisplayValue("Automatic");
  });

  it("stays shown across Settings pages, and loads anew each time Settings opens", async () => {
    const user = userEvent.setup();
    render(<Harness bots={BOTS} />);
    const dialog = await openSettings(user, "Helper model");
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
    await user.click(
      within(dialog).getByRole("button", { name: "Appearance" }),
    );
    await user.click(
      within(dialog).getByRole("button", { name: "Helper model" }),
    );
    expect(
      within(dialog).getByRole("combobox", { name: "Account" }),
    ).toHaveDisplayValue("Automatic");

    await user.click(within(dialog).getByRole("button", { name: "Close" }));
    const again = await openSettings(user, "Helper model");
    expect(within(again).getByText("Loading…")).toBeInTheDocument();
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

  /** The restore buttons of the archive, in order. */
  function restores(page: HTMLElement) {
    return within(within(page).getByRole("list", { name: "Archived" }))
      .getAllByRole("button")
      .map((button) => button.getAttribute("aria-label"));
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

  it("lists the closed chats of every bot on one page, folders first, and restores in place", async () => {
    const calls: TreeChange[] = [];
    const user = userEvent.setup();
    render(<ArchiveEngine calls={calls} />);
    const page = await openArchive(user);

    expect(restores(page)).toEqual([
      "Restore Old",
      "Restore Plan",
      "Restore Team",
      "Restore Other",
      "Restore Done",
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
      expect(
        within(page).getByRole("button", { name: `Restore ${title}` }),
      ).toHaveAccessibleDescription(detail);
    }

    // Restoring the folder shows what was archived inside it, in place.
    await user.click(within(page).getByRole("button", { name: "Restore Old" }));
    expect(calls).toEqual([
      { op: "archive", kind: "folder", id: 2, archived: false },
    ]);
    await waitFor(() => {
      expect(restores(page)).toEqual([
        "Restore Plan",
        "Restore Older",
        "Restore Team",
        "Restore Other",
        "Restore Done",
      ]);
    });
    expect(
      within(page).getByRole("button", { name: "Restore Plan" }),
    ).toHaveFocus();
    expect(
      within(page).getByRole("button", { name: "Restore Older" }),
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

    await user.click(
      within(page).getByRole("button", { name: "Restore Other" }),
    );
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
    const done = within(page).getByRole("button", { name: "Restore Done" });

    await user.click(done);
    expect(done).toBeDisabled();
    expect(done).toHaveTextContent("Restoring…");
    await act(async () => {
      fail(new RequestError(404, "not_found"));
      await Promise.resolve();
    });
    expect(await within(page).findByRole("alert")).toHaveTextContent(
      "Couldn't restore Done. This item no longer exists.",
    );
    expect(done).toBeEnabled();
    expect(restores(page)).toContain("Restore Done");

    view.rerender(
      <Harness
        bots={BOTS}
        tree={TREE}
        changeTree={changeTree}
        online={false}
      />,
    );
    expect(done).toBeDisabled();
    expect(
      within(page).getByRole("button", { name: "Restore Old" }),
    ).toBeDisabled();
    expect(page).toHaveTextContent("Connect to the engine to restore chats.");
    expect(changeTree).toHaveBeenCalledTimes(1);
  });

  it("says when the archive is loading or empty", async () => {
    const user = userEvent.setup();
    const view = render(<Harness bots={BOTS} />);
    const page = await openArchive(user);
    expect(page).toHaveTextContent("Loading…");
    expect(within(page).queryByRole("button")).not.toBeInTheDocument();

    view.rerender(<Harness bots={BOTS} tree={{ folders: [], chats: [] }} />);
    expect(page).toHaveTextContent("No archived chats.");
    expect(
      within(page).queryByRole("list", { name: "Archived" }),
    ).not.toBeInTheDocument();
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
        within(page).getByRole("button", { name: "Restore Old" }),
      ).toHaveFocus();
    });
    expect(document.getElementById("archived-chats")).toHaveAttribute(
      "data-settings-highlight",
    );
  });
});
