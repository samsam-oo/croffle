import { invoke } from "@tauri-apps/api/core";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
  type ByRoleOptions,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, onTestFinished, vi } from "vitest";

import { NO_NOTIFICATIONS } from "../../test/notifications";
import { findPage, pageBack, queryPage } from "../../test/settings";
import type { Bot, Device } from "../connection";
import type { Computer } from "../shell/computer";
import { navigate } from "../shell/navigation";
import * as api from "./channels";
import { SettingsDialog } from "./SettingsDialog";
import type { Telemetry } from "./useTelemetry";

vi.mock(import("@tauri-apps/api/core"), async (importOriginal) => ({
  ...(await importOriginal()),
  invoke: vi.fn(),
}));

/** Not a real key; only proves which device the requests belong to. */
const KEY = "fake-device-key-for-tests-only";
const BOTS: readonly Bot[] = [
  { id: 1, name: "Helper", sessionId: 11n },
  { id: 2, name: "Second", sessionId: 12n },
];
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
    linked_device_id: 7,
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
const TELEMETRY: Telemetry = {
  state: null,
  saving: false,
  failed: false,
  choose: () => undefined,
  answer: () => undefined,
  refresh: () => undefined,
};

const SERVER_ID = "a".repeat(32);
const PROFILE_ID = "b".repeat(32);
const APP_ID = `app_${"c".repeat(32)}`;
/** Well formed, but no channel has it. */
const GONE_ID = "d".repeat(32);

function channel(
  digit: string,
  provider: api.Provider,
  name: string,
): api.Connection {
  const config = api.newConfig(provider, name, 1);
  return {
    id: digit.repeat(32),
    revision: 1,
    sponsor: 1,
    identity: api.isChat(provider) ? "100000000000000001" : "",
    status: "connected",
    // Chats are set up in full, so no missing step chooses their tab.
    config: api.isChat(provider)
      ? {
          ...config,
          rooms: ["200000000000000001"],
          users: ["300000000000000001"],
          rules: { ...config.rules, receive_only: false },
        }
      : config,
  };
}

const TEAM = channel("1", "discord", "Team");
const ISSUES = channel("2", "incoming", "Issues");
const TEAM_ROW = "Open Team, Discord";

/** An in-memory engine for what the pages with details read. */
const engine = {
  channels: [] as readonly api.Connection[],
  /** Channel reads fail while set. */
  down: false,
  /** Settled before the channels are answered, when set. */
  hold: null as Promise<void> | null,
  /** Every change asked for: the path and its operation. */
  changes: [] as string[],
};

function json(status: number, value: unknown): Response {
  return new Response(JSON.stringify(value), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

async function handle(path: string, init: RequestInit): Promise<Response> {
  if (new Headers(init.headers).get("Authorization") !== `Bearer ${KEY}`) {
    return json(401, { error: "unauthorized" });
  }
  if (typeof init.body === "string") {
    const { op, id } = JSON.parse(init.body) as { op?: string; id?: string };
    engine.changes.push(`${path} ${op ?? ""}`);
    if (path !== "/api/channels" || op !== "remove") {
      return json(400, { error: "invalid" });
    }
    engine.channels = engine.channels.filter((entry) => entry.id !== id);
    return json(200, { enabled: true, connections: engine.channels });
  }
  switch (path) {
    case "/api/chat/auto-organize":
      return json(200, { enabled: true });
    case "/api/channels":
      await engine.hold;
      return engine.down
        ? json(503, { error: "unavailable" })
        : json(200, { enabled: true, connections: engine.channels });
    case "/api/mcp":
      return json(200, {
        servers: [
          {
            id: SERVER_ID,
            name: "Docs",
            url: "https://docs.example.com/mcp",
            bot_ids: [1],
          },
        ],
      });
    case "/api/mcp/oauth":
      return json(200, {
        enabled: true,
        redirect_uri: "https://engine.example.com/api/mcp/oauth/callback",
        servers: [
          { id: SERVER_ID, status: "none", pending: false, outcome: null },
        ],
      });
    case "/api/integrations":
      return json(200, {
        enabled: true,
        profiles: [{ id: PROFILE_ID, name: "Home", provider: "composio" }],
        accounts: [
          {
            id: APP_ID,
            profile_id: PROFILE_ID,
            app: "gmail",
            label: "Work",
            identity: "work@example.com",
            status: "connected",
            bot_ids: [1],
          },
        ],
      });
    case "/api/ai":
      return json(200, {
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
        bots: [],
      });
    case "/api/ai/approvals":
    case "/api/ai/asking":
    case "/api/ai/learning":
    case "/api/ai/permissions":
      return json(200, { bots: [] });
    case "/api/ai/asking/answers":
      return json(200, { answers: [], total: 0, next: null });
    case "/api/ai/helper":
      return json(200, { account_id: null, model: "" });
    default:
      return json(404, { error: "not_found" });
  }
}

function Harness({
  channelsRevision = 0n,
}: {
  readonly channelsRevision?: bigint;
}) {
  return (
    <SettingsDialog
      telemetry={TELEMETRY}
      notifications={NO_NOTIFICATIONS}
      engineKey={KEY}
      bots={BOTS}
      aiRevision={0n}
      approvalsRevision={0n}
      askingRevision={0n}
      learningRevision={0n}
      imagesRevision={0n}
      permissionsRevision={0n}
      mcpRevision={0n}
      integrationsRevision={0n}
      channelsRevision={channelsRevision}
      botId={1}
      theme="light"
      onChooseTheme={() => undefined}
      nodesEngine={{
        status: "online",
        error: null,
        key: KEY,
        nodes: [{ id: 8, hostname: "studio.local", scopes: 7, online: true }],
        devices: DEVICES,
        grant: () => {
          engine.changes.push("grant");
          return Promise.resolve(true);
        },
        revoke: () => {
          engine.changes.push("revoke");
        },
        renameNode: () => {
          engine.changes.push("rename");
          return Promise.resolve(true);
        },
      }}
      deviceProps={{
        devices: DEVICES,
        currentId: 7,
        onRevoke: () => undefined,
        disabled: false,
      }}
      tree={undefined}
      changeTree={undefined}
      online
    />
  );
}

/** Opens the app at `path`, as a new tab does with a copied link. */
function openAt(path: string) {
  window.history.replaceState(null, "", path);
  return render(<Harness />);
}

function address(): string {
  return window.location.pathname;
}

/** Goes `delta` entries back or forward, as the browser's buttons do. */
async function travel(delta: 1 | -1) {
  await act(async () => {
    const arrived = new Promise((resolve) => {
      window.addEventListener("popstate", resolve, { once: true });
    });
    window.history.go(delta);
    await arrived;
  });
}

function tab(name: string) {
  return screen.getByRole("tab", { name });
}

/** A phone-sized viewport: no `min-width` query matches. */
function stubPhone() {
  vi.stubGlobal("matchMedia", (media: string) => ({
    matches: false,
    media,
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
  }));
}

/** The row of the channel "Team" in the list. */
function teamRow() {
  return screen.findByRole("button", { name: TEAM_ROW });
}

beforeEach(() => {
  engine.channels = [TEAM, ISSUES];
  engine.down = false;
  engine.hold = null;
  engine.changes = [];
  vi.stubGlobal(
    "fetch",
    vi.fn((path: string, init: RequestInit) => handle(path, init)),
  );
});

describe("channel links", () => {
  const list = "/settings/channels";
  const team = `${list}/${TEAM.id}`;
  const issues = `${list}/${ISSUES.id}`;

  it("names the open channel and its tab, through Back and Forward", async () => {
    stubPhone();
    const user = userEvent.setup();
    openAt(list);
    await user.click(await teamRow());
    expect(tab("Answers")).toHaveAttribute("aria-selected", "true");
    expect(address()).toBe(`${team}/answers`);

    await user.click(tab("Access"));
    expect(address()).toBe(`${team}/access`);
    await user.keyboard("{ArrowRight}");
    expect(tab("Bots")).toHaveFocus();
    expect(address()).toBe(`${team}/bots`);

    await travel(-1);
    expect(address()).toBe(`${team}/access`);
    expect(tab("Access")).toHaveAttribute("aria-selected", "true");
    await travel(-1);
    expect(tab("Answers")).toHaveAttribute("aria-selected", "true");
    // Opening the channel added one entry only: the list comes next.
    await travel(-1);
    expect(address()).toBe(list);
    expect(await teamRow()).toBeVisible();
    expect(screen.queryByRole("tab")).not.toBeInTheDocument();

    await travel(1);
    expect(address()).toBe(`${team}/answers`);
    expect(tab("Answers")).toHaveAttribute("aria-selected", "true");
    await travel(1);
    expect(address()).toBe(`${team}/access`);
    expect(tab("Access")).toHaveAttribute("aria-selected", "true");
    expect(engine.changes).toEqual([]);
  });

  it("opens a copied link once the channels load, then returns to the list", async () => {
    let release: () => void = () => undefined;
    engine.hold = new Promise<void>((resolve) => {
      release = resolve;
    });
    const user = userEvent.setup();
    openAt(`${team}/setup`);
    const entries = window.history.length;
    expect(await screen.findByText("Loading the channels…")).toBeVisible();
    expect(address()).toBe(`${team}/setup`);

    release();
    expect(await screen.findByRole("tab", { name: "Setup" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(address()).toBe(`${team}/setup`);
    expect(window.history.length).toBe(entries);

    await user.click(screen.getByRole("button", { name: "All channels" }));
    expect(await teamRow()).toHaveFocus();
    expect(address()).toBe(list);

    // Reopening the copied address still allows the rail to leave it.
    act(() => {
      navigate("settings", `channels/${TEAM.id}/setup`);
    });
    expect(tab("Setup")).toHaveAttribute("aria-selected", "true");
    await user.click(
      within(
        screen.getByRole("navigation", { name: "Settings sections" }),
      ).getByRole("button", { name: "Channels" }),
    );
    expect(await teamRow()).toBeVisible();
    expect(address()).toBe(list);
  });

  it("keeps a link whose channels could not be loaded, for the next try", async () => {
    engine.down = true;
    const page = openAt(`${team}/bots`);
    expect(
      await screen.findByText("Could not load the channels."),
    ).toBeVisible();
    expect(address()).toBe(`${team}/bots`);

    engine.down = false;
    page.rerender(<Harness channelsRevision={1n} />);
    expect(await screen.findByRole("tab", { name: "Bots" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(address()).toBe(`${team}/bots`);
  });

  it.each([
    [
      "a tab only chats have",
      `${issues}/answers`,
      "Events",
      `${issues}/events`,
    ],
    [
      "a tab only webhooks have",
      `${team}/events`,
      "Answers",
      `${team}/answers`,
    ],
    ["no tab", team, "Answers", `${team}/answers`],
  ])(
    "shows the first tab for a link to %s",
    async (_what, link, name, shown) => {
      openAt(link);
      const entries = window.history.length;
      expect(await screen.findByRole("tab", { name })).toHaveAttribute(
        "aria-selected",
        "true",
      );
      await waitFor(() => {
        expect(address()).toBe(shown);
      });
      expect(window.history.length).toBe(entries);
    },
  );

  it("shows the list for a link to a channel that is gone", async () => {
    openAt(`${list}/${GONE_ID}/access`);
    const entries = window.history.length;
    expect(await teamRow()).toBeVisible();
    await waitFor(() => {
      expect(address()).toBe(list);
    });
    expect(window.history.length).toBe(entries);
  });

  it("leaves a channel removed on another device", async () => {
    const page = openAt(`${team}/access`);
    await screen.findByRole("tab", { name: "Access" });

    engine.channels = [ISSUES];
    page.rerender(<Harness channelsRevision={1n} />);
    expect(
      await screen.findByRole("button", {
        name: "Open Issues, Incoming webhook",
      }),
    ).toBeVisible();
    expect(screen.queryByRole("tab")).not.toBeInTheDocument();
    await waitFor(() => {
      expect(address()).toBe(list);
    });
  });

  it("removes a linked channel only once confirmed, never from the link", async () => {
    const user = userEvent.setup();
    openAt(`${team}/setup`);
    const remove = await screen.findByRole("button", {
      name: "Remove channel",
    });
    expect(remove).toHaveAttribute("aria-expanded", "false");

    await user.click(remove);
    expect(address()).toBe(`${team}/setup`);
    await user.click(screen.getByRole("button", { name: "Keep" }));
    expect(remove).toHaveAttribute("aria-expanded", "false");
    expect(engine.changes).toEqual([]);

    await user.click(remove);
    await user.click(screen.getByRole("button", { name: "Remove" }));
    await waitFor(() => {
      expect(address()).toBe(list);
    });
    expect(
      screen.queryByRole("button", { name: TEAM_ROW }),
    ).not.toBeInTheDocument();
    expect(engine.changes).toEqual(["/api/channels remove"]);
  });

  it("names the kind of a new channel, and takes no token to another", async () => {
    stubPhone();
    const user = userEvent.setup();
    openAt(`${list}/new/slack`);
    const dialog = within(await findPage("Add channel"));
    const kind = (name: string) => dialog.getByRole("button", { name });
    expect(kind("Slack")).toHaveAttribute("aria-pressed", "true");

    await user.click(kind("Discord"));
    expect(address()).toBe(`${list}/new/discord`);
    await user.click(dialog.getByLabelText("Bot token"));
    await user.paste("fake-discord-token");
    await travel(-1);
    expect(address()).toBe(`${list}/new/discord`);
    await user.click(await screen.findByRole("button", { name: "Discard" }));
    await waitFor(() => {
      expect(address()).toBe(`${list}/new/slack`);
    });
    expect(kind("Slack")).toHaveAttribute("aria-pressed", "true");
    expect(dialog.getByLabelText("Bot token")).toHaveValue("");
    expect(dialog.getByLabelText("App-level token")).toHaveValue("");

    await user.click(dialog.getByLabelText("Bot token"));
    await user.paste("fake-slack-token");
    await user.click(kind("Discord"));
    expect(address()).toBe(`${list}/new/discord`);
    expect(kind("Discord")).toHaveAttribute("aria-pressed", "true");
    // Neither Slack's token nor the one typed here before comes back.
    expect(dialog.getByLabelText("Bot token")).toHaveValue("");

    await user.click(dialog.getByLabelText("Bot token"));
    await user.paste("fake-discord-token");
    await user.click(pageBack());
    await user.click(
      await screen.findByRole("button", { name: "Keep editing" }),
    );
    expect(dialog.getByLabelText("Bot token")).toHaveValue(
      "fake-discord-token",
    );
    await user.click(pageBack());
    await user.click(await screen.findByRole("button", { name: "Discard" }));
    await waitFor(() => {
      expect(queryPage("Add channel")).toBeNull();
      expect(address()).toBe(list);
    });
    expect(engine.changes).toEqual([]);
  });

  it("returns from a channel to the list, Settings, and the chat on phones", async () => {
    stubPhone();
    const user = userEvent.setup();
    const page = openAt("/chats/21");
    await user.click(screen.getByRole("button", { name: "Settings" }));
    await user.click(await screen.findByRole("button", { name: "Channels" }));
    await user.click(await teamRow());
    await user.click(tab("Access"));
    expect(address()).toBe(`${team}/access`);

    // A reload keeps both the tab and the chat behind it.
    page.unmount();
    render(<Harness />);
    expect(await screen.findByRole("tab", { name: "Access" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    await user.click(screen.getByRole("button", { name: "All channels" }));
    expect(await teamRow()).toBeVisible();
    expect(address()).toBe(list);
    await user.click(screen.getByRole("button", { name: "Back to settings" }));
    expect(address()).toBe("/settings");
    expect(screen.getByRole("button", { name: "Channels" })).toHaveFocus();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("region", { name: "Settings" })).toBeNull();
    expect(address()).toBe("/chats/21");
  });
});

describe("links to other details", () => {
  interface DetailLink {
    readonly root: string;
    readonly detail: string;
    /** The button that opens the detail. */
    readonly opener: string | RegExp;
    /** What shows only while it is open. */
    readonly shown: ByRoleOptions & { readonly role: string };
  }

  it.each<DetailLink>([
    {
      root: "nodes",
      detail: "8",
      opener: "Details",
      shown: { role: "dialog", name: "Details · studio.local" },
    },
    {
      root: "nodes",
      detail: "8/scopes",
      opener: "Edit access",
      shown: { role: "dialog", name: "Edit access · studio.local" },
    },
    {
      root: "devices",
      detail: "9",
      opener: /^Safari on iPhone/u,
      shown: { role: "button", name: /^Safari on iPhone/u, expanded: true },
    },
    {
      root: "ai-accounts",
      detail: "3",
      opener: "Actions for Work",
      shown: { role: "button", name: "Actions for Work", expanded: true },
    },
    {
      root: "ai-accounts",
      detail: "new",
      opener: "Add account",
      shown: { role: "textbox", name: "Account name" },
    },
    {
      root: "mcp",
      detail: "new",
      opener: "Add server",
      shown: { role: "region", name: "Add MCP server" },
    },
    {
      root: "integrations",
      detail: `${APP_ID}/access`,
      opener: "1 bot, Access for Gmail · Work",
      shown: {
        role: "button",
        name: "1 bot, Access for Gmail · Work",
        expanded: true,
      },
    },
    {
      root: "integrations",
      detail: `${APP_ID}/edit`,
      opener: "Edit Gmail · Work",
      shown: { role: "textbox", name: "Label" },
    },
  ])(
    "keeps /settings/$root/$detail through explicit navigation and a reload",
    async ({ root, detail, opener, shown }) => {
      const { role, ...options } = shown;
      const user = userEvent.setup();
      const page = openAt(`/settings/${root}`);
      if (root === "nodes") {
        await user.click(
          within(
            await screen.findByRole("group", { name: "studio.local" }),
          ).getByRole("button", { expanded: false }),
        );
      }
      const button = await screen.findByRole("button", { name: opener });
      await waitFor(() => {
        expect(button).toBeEnabled();
      });
      expect(screen.queryByRole(role, options)).not.toBeInTheDocument();
      await user.click(button);
      expect(await screen.findByRole(role, options)).toBeVisible();
      expect(address()).toBe(`/settings/${root}/${detail}`);

      act(() => {
        navigate("settings", root, "replace");
      });
      expect(address()).toBe(`/settings/${root}`);
      expect(screen.queryByRole(role, options)).not.toBeInTheDocument();
      await user.click(button);
      expect(address()).toBe(`/settings/${root}/${detail}`);
      expect(await screen.findByRole(role, options)).toBeVisible();

      page.unmount();
      render(<Harness />);
      expect(await screen.findByRole(role, options)).toBeVisible();
      expect(address()).toBe(`/settings/${root}/${detail}`);
      // A link only shows something: no sign-in or other change starts.
      expect(engine.changes).toEqual([]);
    },
  );

  it("opens the rename form of a linked account, and Back its actions", async () => {
    stubPhone();
    const user = userEvent.setup();
    const page = openAt("/settings/ai-accounts/3");
    await user.click(
      await screen.findByRole("button", { name: "Rename Work" }),
    );
    expect(screen.getByRole("textbox", { name: "New name" })).toHaveValue(
      "Work",
    );
    expect(address()).toBe("/settings/ai-accounts/3/edit");

    await travel(-1);
    expect(address()).toBe("/settings/ai-accounts/3");
    expect(screen.getByRole("button", { name: "Rename Work" })).toBeVisible();

    page.unmount();
    openAt("/settings/ai-accounts/3/edit");
    expect(
      await screen.findByRole("textbox", { name: "New name" }),
    ).toHaveValue("Work");
    expect(engine.changes).toEqual([]);
  });

  it("moves from one device to the next, and Back", async () => {
    stubPhone();
    const user = userEvent.setup();
    openAt("/settings/devices/9");
    const phone = await screen.findByRole("button", {
      name: /^Safari on iPhone/u,
    });
    const node = screen.getByRole("button", { name: /^studio\.local/u });
    expect(phone).toHaveAttribute("aria-expanded", "true");

    await user.click(node);
    expect(address()).toBe("/settings/devices/8");
    expect(node).toHaveAttribute("aria-expanded", "true");
    expect(phone).toHaveAttribute("aria-expanded", "false");
    await travel(-1);
    expect(address()).toBe("/settings/devices/9");
    expect(phone).toHaveAttribute("aria-expanded", "true");
    expect(node).toHaveAttribute("aria-expanded", "false");
  });
});

describe.each(["desktop", "phone"])("a device and its node on a %s", (kind) => {
  it("lead to each other by name, with the focus, and Back", async () => {
    if (kind === "phone") stubPhone();
    const user = userEvent.setup();
    openAt("/settings/devices/7");
    const entries = window.history.length;
    await user.click(
      await screen.findByRole("button", { name: "Open node studio.local" }),
    );
    expect(address()).toBe("/settings/nodes/8");
    const title = "Details · studio.local";
    const node = await screen.findByRole("dialog", { name: title });
    await waitFor(() => {
      expect(node).toContainElement(document.activeElement as HTMLElement);
    });

    await user.click(
      within(node).getByRole("button", { name: "Open device Chrome on macOS" }),
    );
    expect(address()).toBe("/settings/devices/7");
    await waitFor(() => {
      expect(node).not.toBeInTheDocument();
    });
    const device = screen.getByRole("button", { name: /^Chrome on macOS/u });
    await waitFor(() => {
      expect(device).toHaveFocus();
    });
    expect(device).toHaveAttribute("aria-expanded", "true");

    if (kind === "phone") {
      await travel(-1);
    } else {
      expect(window.history.length).toBe(entries);
      await user.click(
        screen.getByRole("button", { name: "Open node studio.local" }),
      );
    }
    expect(address()).toBe("/settings/nodes/8");
    expect(
      within(await screen.findByRole("dialog", { name: title })).getByRole(
        "button",
        { name: "Open device Chrome on macOS" },
      ),
    ).toBeVisible();
    expect(engine.changes).toEqual([]);
  });
});

it("reopens local access and closes only its editor on Escape", async () => {
  const user = userEvent.setup();
  const root = document.documentElement;
  const computer: Computer = {
    origin: "https://engine.example.com",
    state: "stopped",
    home_available: true,
    needs_review: false,
    can_apply: true,
    bots: BOTS,
    bot_ids: null,
    scopes: 3,
    granted_scopes: 7,
    effective_scopes: null,
    node_id: 8,
    problem: null,
  };
  const run = vi.fn<(command: string, args: unknown) => Promise<void>>();
  run.mockResolvedValue(undefined);
  vi.mocked(invoke)
    .mockReset()
    .mockImplementation((command, args) =>
      command === "computer_info"
        ? Promise.resolve(computer)
        : run(command, args),
    );
  root.dataset["croffleDesktop"] = "true";
  root.dataset["croffleNode"] = computer.state;
  onTestFinished(() => {
    root.removeAttribute("data-croffle-desktop");
    root.removeAttribute("data-croffle-node");
    vi.mocked(invoke).mockReset();
  });

  const list = "/settings/nodes";
  openAt(list);
  const local = within(
    await screen.findByRole("region", { name: "This computer" }),
  );
  const change = { name: "Change access" };
  const apply = { name: "Apply changes" };
  async function expectList() {
    await waitFor(() => {
      expect(address()).toBe(list);
      expect(local.getByRole("button", change)).toHaveFocus();
    });
    expect(local.queryByRole("button", apply)).not.toBeInTheDocument();
    expect(screen.getByRole("region", { name: "Settings" })).toBeVisible();
  }

  await user.click(await local.findByRole("button", change));
  expect(address()).toBe(`${list}/8/scopes`);
  expect(local.getByRole("button", apply)).toBeVisible();
  await user.keyboard("{Escape}");
  await expectList();
  await user.click(local.getByRole("button", change));
  expect(await local.findByRole("button", apply)).toBeVisible();
  await user.keyboard("{Escape}");
  await expectList();
  expect(engine.changes).toEqual([]);
  expect(run).not.toHaveBeenCalled();
});

describe.each(["desktop", "phone"])("a node's dialogs on a %s", (kind) => {
  const list = "/settings/nodes";
  const details = {
    opener: "Details",
    title: "Details · studio.local",
    link: `${list}/8`,
  };
  const access = {
    opener: "Edit access",
    title: "Edit access · studio.local",
    link: `${list}/8/scopes`,
  };
  type Surface = typeof details;

  function expectNoDialog({ title }: Surface) {
    expect(
      screen.queryByRole("dialog", { name: title }),
    ).not.toBeInTheDocument();
  }

  /** Waits until the dialog alone has closed, back to its button in the list. */
  async function expectList(surface: Surface) {
    await waitFor(() => {
      expectNoDialog(surface);
      expect(address()).toBe(list);
    });
    expect(screen.getByRole("region", { name: "Settings" })).toBeVisible();
    await waitFor(() => {
      expect(
        screen.getByRole("button", { name: surface.opener }),
      ).toHaveFocus();
    });
  }

  beforeEach(() => {
    if (kind === "phone") stubPhone();
  });

  it.each([
    { ...details, how: "Escape" },
    { ...details, how: "Close" },
    { ...access, how: "Escape" },
    { ...access, how: "Close" },
    // The sheet of a phone has Close alone.
    ...(kind === "phone" ? [] : [{ ...access, how: "Cancel" }]),
  ])(
    "closes $opener with $how into the list, and Back leaves the list",
    async ({ how, ...surface }) => {
      const user = userEvent.setup();
      window.history.replaceState(null, "", "/chats/20");
      window.history.pushState(null, "", "/chats/21");
      render(<Harness />);
      await user.click(screen.getByRole("button", { name: "Settings" }));
      await user.click(await screen.findByRole("button", { name: "Nodes" }));
      await user.click(
        within(
          await screen.findByRole("group", { name: "studio.local" }),
        ).getByRole("button", { expanded: false }),
      );
      await user.click(screen.getByRole("button", { name: surface.opener }));
      const dialog = await screen.findByRole("dialog", { name: surface.title });
      expect(address()).toBe(surface.link);

      if (how === "Escape") await user.keyboard("{Escape}");
      else await user.click(within(dialog).getByRole("button", { name: how }));
      await expectList(surface);

      // Nothing the dialog added is left behind the list.
      await travel(-1);
      expect(address()).toBe(kind === "phone" ? "/settings" : "/chats/20");
      expectNoDialog(surface);
      await travel(1);
      expect(address()).toBe(kind === "phone" ? list : "/chats/21");
      expectNoDialog(surface);
      expect(engine.changes).toEqual([]);
    },
  );

  it.each([details, access])(
    "closes a direct link to $opener into the list, not off the page",
    async (surface) => {
      const user = userEvent.setup();
      window.history.replaceState(null, "", "/chats/21");
      window.history.pushState(null, "", surface.link);
      render(<Harness />);
      await screen.findByRole("dialog", { name: surface.title });
      await user.keyboard("{Escape}");
      await expectList(surface);

      // The list took the link's place.
      await travel(-1);
      expect(address()).toBe("/chats/21");
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
      await travel(1);
      expect(address()).toBe(kind === "phone" ? list : "/");
      expectNoDialog(details);
      expectNoDialog(access);
    },
  );

  it("closes one layer with each Escape: the name, Revoke, then Details", async () => {
    const user = userEvent.setup();
    openAt(list);
    await user.click(
      within(
        await screen.findByRole("group", { name: "studio.local" }),
      ).getByRole("button", { expanded: false }),
    );
    await user.click(await screen.findByRole("button", { name: "Details" }));
    const dialog = await screen.findByRole("dialog", { name: details.title });

    const name = within(dialog).getByRole("textbox", { name: "Node name" });
    await user.type(name, "Studio");
    await user.keyboard("{Escape}");
    expect(name).toHaveValue("");
    expect(dialog).toBeVisible();

    const revoke = within(dialog).getByRole("button", { name: "Revoke" });
    await user.click(revoke);
    const confirm = await screen.findByRole("dialog", {
      name: "Revoke studio.local?",
    });
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(confirm).not.toBeInTheDocument();
      expect(revoke).toHaveFocus();
    });
    expect(dialog).toBeVisible();
    expect(address()).toBe(details.link);

    await user.keyboard("{Escape}");
    await expectList(details);
    expect(engine.changes).toEqual([]);
  });
});

describe.each(["desktop", "phone"])("adding an MCP server on a %s", (kind) => {
  // The page of a phone has no Cancel.
  it.each(["Escape", "its way back", ...(kind === "phone" ? [] : ["Cancel"])])(
    "closes with %s into the list, and Back leaves the list",
    async (how) => {
      if (kind === "phone") stubPhone();
      const list = "/settings/integrations";
      const user = userEvent.setup();
      window.history.replaceState(null, "", "/chats/20");
      window.history.pushState(null, "", "/chats/21");
      render(<Harness />);
      await user.click(screen.getByRole("button", { name: "Settings" }));
      await user.click(
        await screen.findByRole("button", { name: "Integrations" }),
      );
      const add = await screen.findByRole("button", { name: "Add server" });
      await waitFor(() => {
        expect(add).toBeEnabled();
      });
      await user.click(add);
      const page = await findPage("Add MCP server");
      expect(address()).toBe("/settings/mcp/new");

      if (how === "Escape") await user.keyboard("{Escape}");
      else if (how === "Cancel") {
        await user.click(within(page).getByRole("button", { name: how }));
      } else await user.click(pageBack());
      await waitFor(() => {
        expect(page).not.toBeInTheDocument();
        expect(address()).toBe(list);
        expect(add).toHaveFocus();
      });
      expect(screen.getByRole("region", { name: "Settings" })).toBeVisible();

      // Nothing the page added is left behind the list.
      await travel(-1);
      expect(address()).toBe(kind === "phone" ? "/settings" : "/chats/20");
      await travel(1);
      expect(address()).toBe(kind === "phone" ? list : "/chats/21");
      expect(queryPage("Add MCP server")).toBeNull();
      expect(engine.changes).toEqual([]);
    },
  );
});

const MCP_SERVER = {
  root: "mcp",
  name: "Docs",
  detail: `${SERVER_ID}/access`,
  section: "Sign-in",
  next: `${SERVER_ID}/signin`,
};

describe.each([
  { ...MCP_SERVER, kind: "desktop" },
  { ...MCP_SERVER, kind: "phone" },
  {
    kind: "phone",
    root: "integrations",
    name: "Gmail · Work",
    detail: `${APP_ID}/access`,
    section: "Edit",
    next: `${APP_ID}/edit`,
  },
])(
  "the page of /settings/$root on a $kind",
  ({ kind, root, name, detail, section, next }) => {
    const title = "Integrations";
    const sharedPage = "/settings/integrations";
    // A direct link still closes to its own root, including legacy /mcp.
    const list = `/settings/${root}`;
    /** Phone Back returns to Settings; desktop Back skips temporary Settings. */
    const start = kind === "phone" ? "/settings" : "/chats/21";

    function row() {
      return screen.findByRole("button", {
        name: new RegExp(`^${name}, `, "u"),
      });
    }

    async function inPage() {
      return within(await findPage(name));
    }

    function expectNoPage() {
      expect(queryPage(name)).toBeNull();
    }

    /** Waits until the page alone has closed, back to the row it is of. */
    async function expectList(path = list) {
      await waitFor(() => {
        expectNoPage();
        expect(address()).toBe(path);
      });
      expect(screen.getByRole("region", { name: "Settings" })).toBeVisible();
      const opener = await row();
      await waitFor(() => {
        expect(opener).toHaveFocus();
      });
    }

    beforeEach(() => {
      if (kind === "phone") stubPhone();
    });

    it("opens one Back from the list, and again after a reload", async () => {
      const user = userEvent.setup();
      const page = openAt(list);
      await user.click(await row());
      expect(
        (await inPage()).getByRole("button", { name: "Bot access" }),
      ).toHaveAttribute("aria-pressed", "true");
      expect(address()).toBe(`${list}/${detail}`);
      await user.click((await inPage()).getByRole("button", { name: section }));
      expect(address()).toBe(`${list}/${next}`);

      if (kind === "phone") {
        // Phone sections share one entry: Back returns to the list.
        await travel(-1);
        expect(address()).toBe(list);
        expectNoPage();
        expect(await row()).toBeVisible();
        await travel(1);
      } else {
        await findPage(name);
        await user.click(pageBack());
        await expectList();
        await user.click(await row());
        await user.click(
          (await inPage()).getByRole("button", { name: section }),
        );
      }
      expect(address()).toBe(`${list}/${next}`);
      expect(
        (await inPage()).getByRole("button", { name: section }),
      ).toHaveAttribute("aria-pressed", "true");

      page.unmount();
      render(<Harness />);
      expect(
        (await inPage()).getByRole("button", { name: section }),
      ).toHaveAttribute("aria-pressed", "true");
      expect(address()).toBe(`${list}/${next}`);

      // Escape closes the page, not Settings below it, once it has the focus.
      const open = await findPage(name);
      await waitFor(() => {
        expect(open).toContainElement(document.activeElement as HTMLElement);
      });
      await user.keyboard("{Escape}");
      await expectList();
      expect(engine.changes).toEqual([]);
    });

    it("closes into the list it was opened from, one Back from Settings", async () => {
      const user = userEvent.setup();
      window.history.replaceState(null, "", "/chats/21");
      window.history.pushState(null, "", "/settings");
      render(<Harness />);
      await user.click(await screen.findByRole("button", { name: title }));
      expect(address()).toBe(sharedPage);
      await user.click(await row());
      await user.click((await inPage()).getByRole("button", { name: section }));
      expect(address()).toBe(`${list}/${next}`);
      await findPage(name);
      await user.click(pageBack());
      await expectList(sharedPage);

      await travel(-1);
      expect(address()).toBe(start);
      expectNoPage();
      if (kind === "phone") {
        expect(screen.getByRole("button", { name: title })).toBeVisible();
      }
      await travel(1);
      expect(address()).toBe(kind === "phone" ? sharedPage : "/");
      expectNoPage();
    });

    it("goes back once when closed twice before the browser answers", async () => {
      const user = userEvent.setup();
      window.history.replaceState(null, "", "/chats/20");
      window.history.pushState(null, "", "/chats/21");
      render(<Harness />);
      await user.click(screen.getByRole("button", { name: "Settings" }));
      await user.click(await screen.findByRole("button", { name: title }));
      await user.click(await row());
      await findPage(name);
      const close = pageBack();
      fireEvent.click(close);
      fireEvent.click(close);
      await expectList(sharedPage);

      // A second step back still on its way would show in one of these.
      await travel(-1);
      expect(address()).toBe(kind === "phone" ? start : "/chats/20");
      await travel(1);
      expect(address()).toBe(kind === "phone" ? sharedPage : "/chats/21");
      expectNoPage();
    });

    it("closes a direct link into the list, not off the page", async () => {
      const user = userEvent.setup();
      window.history.replaceState(null, "", "/chats/21");
      window.history.pushState(null, "", `${list}/${detail}`);
      render(<Harness />);
      await user.click((await inPage()).getByRole("button", { name: section }));
      expect(address()).toBe(`${list}/${next}`);
      await findPage(name);
      await user.click(pageBack());
      await expectList();

      // The list took the link's place, so neither way leads to the page.
      await travel(-1);
      expect(address()).toBe("/chats/21");
      expectNoPage();
      await travel(1);
      expect(address()).toBe(kind === "phone" ? list : "/");
      expectNoPage();
    });

    it("closes into the list in place after a reload", async () => {
      const user = userEvent.setup();
      window.history.replaceState(null, "", "/chats/21");
      window.history.pushState(null, "", "/settings");
      const page = render(<Harness />);
      await user.click(await screen.findByRole("button", { name: title }));
      await user.click(await row());
      expect(address()).toBe(`${list}/${detail}`);

      page.unmount();
      render(<Harness />);
      await findPage(name);
      await user.click(pageBack());
      await expectList();

      // The list the dialog was opened from is still behind the one that
      // took the dialog's place: closing went nowhere.
      await travel(-1);
      expect(address()).toBe(kind === "phone" ? sharedPage : start);
      expectNoPage();
      if (kind === "phone") {
        await travel(-1);
        expect(address()).toBe(start);
        expectNoPage();
      }
    });
  },
);
