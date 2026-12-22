import { create } from "@bufbuild/protobuf";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import type { Bot } from "../connection";
import { McpPage, POLL_MS } from "./McpPage";
import * as api from "./mcp";
import { settingsRevisions } from "./revisions";
import { SettingsDialog } from "./SettingsDialog";
import type { Telemetry } from "./useTelemetry";

/** Not a real key; only proves which device the requests belong to. */
const KEY = "fake-device-key-for-tests-only";

const BOTS: readonly Bot[] = [
  { id: 1, name: "Helper", sessionId: 11n },
  { id: 2, name: "Second", sessionId: 12n },
  { id: 3, name: "Third", sessionId: 13n },
];

interface Stored {
  id: string;
  name: string;
  url: string;
  bot_ids: number[] | null;
}

interface Call {
  method: string;
  path: string;
  body: Record<string, unknown> | null;
}

interface SignIn {
  status: "none" | "connected" | "reconnect";
  pending: boolean;
  outcome: "connected" | "failed" | null;
}

/** A fake provider host; the page never contacts it. */
const PROVIDER = "auth.example.com";
/** A fake sign-in page; its state and challenge are placeholders. */
const AUTH_URL = `https://${PROVIDER}/authorize?response_type=code&client_id=fake-client&state=fake-state&code_challenge=fake-challenge&code_challenge_method=S256`;
const CALLBACK = "https://engine.example.com/api/mcp/oauth/callback";

/** An in-memory engine for `/api/mcp` and `/api/mcp/oauth`. */
const engine = {
  servers: [] as Stored[],
  /** Sign-ins by server ID; a missing one is `none`. */
  signIns: new Map<string, SignIn>(),
  enabled: true,
  redirect: CALLBACK as string | null,
  calls: [] as Call[],
  /** The next change is refused with this status and code, when set. */
  refuse: null as { status: number; error: string } | null,
  /** Reads fail while set. */
  down: false,
  /** Settled before a change is answered, when set. */
  hold: null as Promise<void> | null,
  /** Settled before a read is answered, when set. */
  holdReads: null as Promise<void> | null,
  next: 0,
};

/** A promise for `engine.hold` or `engine.holdReads`, and its release. */
function held() {
  let release: () => void = () => undefined;
  const promise = new Promise<void>((resolve) => {
    release = resolve;
  });
  return { promise, release };
}

function json(status: number, value: unknown): Response {
  return new Response(JSON.stringify(value), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function stored(id: number, name: string, botIds: number[] | null): Stored {
  return {
    id: id.toString(16).padStart(32, "0"),
    name,
    url: `https://${name.toLowerCase().replace(/\s/gu, "-")}.example.com/mcp`,
    bot_ids: botIds,
  };
}

async function handle(path: string, init: RequestInit): Promise<Response> {
  const headers = new Headers(init.headers);
  if (headers.get("Authorization") !== `Bearer ${KEY}`) {
    return json(401, { error: "unauthorized" });
  }
  if (path !== "/api/mcp" && path !== "/api/mcp/oauth") {
    return json(404, { error: "not_found" });
  }
  const method = init.method ?? "GET";
  const body =
    typeof init.body === "string"
      ? (JSON.parse(init.body) as Record<string, unknown>)
      : null;
  engine.calls.push({ method, path, body });
  if (path === "/api/mcp/oauth") {
    return signInRoute(method, body);
  }
  if (method === "GET") {
    await engine.holdReads;
    return engine.down
      ? json(503, { error: "unavailable" })
      : json(200, { servers: engine.servers });
  }
  await engine.hold;
  if (engine.refuse !== null) {
    const { status, error } = engine.refuse;
    engine.refuse = null;
    return json(status, { error });
  }
  const botIds = body?.["bot_ids"] as number[] | null;
  const found = engine.servers.find((entry) => entry.id === body?.["id"]);
  switch (body?.["op"]) {
    case "add": {
      const name = String(body["name"]);
      if (
        engine.servers.some(
          (entry) => entry.name.toLowerCase() === name.toLowerCase(),
        )
      ) {
        return json(409, { error: "conflict" });
      }
      engine.next += 1;
      engine.servers.push({
        ...stored(engine.next, name, botIds),
        url: String(body["url"]),
      });
      break;
    }
    case "assign":
      if (found === undefined) return json(400, { error: "invalid" });
      found.bot_ids = botIds;
      break;
    case "remove":
      if (found === undefined) return json(400, { error: "invalid" });
      engine.servers = engine.servers.filter((entry) => entry !== found);
      break;
    default:
      return json(400, { error: "invalid" });
  }
  return json(200, { servers: engine.servers });
}

function signInOf(serverId: string): SignIn {
  return (
    engine.signIns.get(serverId) ?? {
      status: "none",
      pending: false,
      outcome: null,
    }
  );
}

async function signInRoute(
  method: string,
  body: Record<string, unknown> | null,
): Promise<Response> {
  if (method === "GET") {
    await engine.holdReads;
    return engine.down
      ? json(503, { error: "unavailable" })
      : json(200, {
          enabled: engine.enabled,
          redirect_uri: engine.redirect,
          servers: engine.servers.map((entry) => ({
            id: entry.id,
            ...signInOf(entry.id),
          })),
        });
  }
  await engine.hold;
  if (engine.refuse !== null) {
    const { status, error } = engine.refuse;
    engine.refuse = null;
    return json(status, { error });
  }
  const serverId = String(body?.["id"]);
  if (!engine.servers.some((entry) => entry.id === serverId)) {
    return json(400, { error: "invalid" });
  }
  const current = signInOf(serverId);
  switch (body?.["op"]) {
    case "start":
      engine.signIns.set(serverId, {
        ...current,
        pending: true,
        outcome: null,
      });
      return json(200, { url: AUTH_URL });
    case "cancel":
      engine.signIns.set(serverId, {
        ...current,
        pending: false,
        outcome: null,
      });
      return json(200, { ok: true });
    case "disconnect":
      engine.signIns.delete(serverId);
      return json(200, { ok: true });
    default:
      return json(400, { error: "invalid" });
  }
}

/** The provider sends the browser back: the sign-in ends on the engine. */
function finish(serverId: string, ok: boolean) {
  const current = signInOf(serverId);
  engine.signIns.set(serverId, {
    status: ok ? "connected" : current.status,
    pending: false,
    outcome: ok ? "connected" : "failed",
  });
}

/** The changes sent to `/api/mcp`, in order. */
function changes() {
  return engine.calls
    .filter((call) => call.method === "POST" && call.path === "/api/mcp")
    .map((call) => call.body);
}

/** How often the server list was read. */
function listReads() {
  return engine.calls.filter(
    (call) => call.method === "GET" && call.path === "/api/mcp",
  ).length;
}

/** The sign-in requests sent, in order. */
function signInCalls() {
  return engine.calls
    .filter((call) => call.method === "POST" && call.path === "/api/mcp/oauth")
    .map((call) => call.body);
}

beforeEach(() => {
  engine.servers = [];
  engine.signIns = new Map();
  engine.enabled = true;
  engine.redirect = CALLBACK;
  engine.calls = [];
  engine.refuse = null;
  engine.down = false;
  engine.hold = null;
  engine.holdReads = null;
  engine.next = 100;
  vi.stubGlobal(
    "fetch",
    vi.fn((path: string, init: RequestInit) => handle(path, init)),
  );
});

function Page({
  bots = BOTS,
  revision = 0n,
  botId,
}: {
  readonly bots?: readonly Bot[];
  readonly revision?: bigint;
  readonly botId?: number;
}) {
  return (
    <McpPage engineKey={KEY} bots={bots} revision={revision} botId={botId} />
  );
}

/** The listed server named `name`, once loaded. */
function serverRow(name: string) {
  return screen.findByRole("group", { name: `Server ${name}` });
}

/** Opens a server's access panel. */
async function openAccess(user: UserEvent, name: string) {
  const row = await serverRow(name);
  await user.click(
    within(row).getByRole("button", { name: `Access for ${name}` }),
  );
  return row;
}

describe("MCP API", () => {
  it("reads the servers exactly and refuses a malformed reply", async () => {
    engine.servers = [stored(1, "Docs", [3, 1]), stored(2, "Tracker", null)];
    await expect(api.getServers(KEY)).resolves.toEqual([
      {
        id: engine.servers[0]?.id,
        name: "Docs",
        url: "https://docs.example.com/mcp",
        botIds: [3, 1],
      },
      {
        id: engine.servers[1]?.id,
        name: "Tracker",
        url: "https://tracker.example.com/mcp",
        botIds: null,
      },
    ]);

    for (const bad of [
      { ...stored(1, "Docs", []), id: "not-hex" },
      { ...stored(1, "Docs", []), bot_ids: [0] },
      { ...stored(1, "Docs", []), name: "" },
      { ...stored(1, "Docs", []), bot_ids: undefined },
    ]) {
      engine.servers = [bad as Stored];
      await expect(api.getServers(KEY)).rejects.toMatchObject({
        code: "invalid",
      });
    }
  });

  it("checks an endpoint's shape before it is sent", () => {
    expect(api.urlProblem("https://mcp.example.com/mcp")).toBeNull();
    expect(api.urlProblem("http://192.0.2.10:8080/mcp")).toBeNull();
    for (const bad of [
      "",
      "mcp.example.com",
      "ftp://mcp.example.com/mcp",
      "https://user:pass@mcp.example.com/mcp",
      "https://mcp.example.com/mcp?token=x",
      "https://mcp.example.com/mcp?",
      "https://mcp.example.com/mcp#part",
      `https://mcp.example.com/${"a".repeat(1024)}`,
    ]) {
      expect(api.urlProblem(bad)).not.toBeNull();
    }
    expect(api.nameProblem("a".repeat(64))).toBeNull();
    // 22 three-byte characters are 66 bytes.
    expect(api.nameProblem("가".repeat(22))).not.toBeNull();
  });

  it("follows `mcp` setting changes only", () => {
    const event = (cursor: bigint, kind: string, text: string) =>
      create(EventSchema, { cursor, kind, text, actorId: 1n });
    expect(
      settingsRevisions([
        event(1n, "settings_changed", "mcp"),
        event(2n, "settings_changed", "mcp.other"),
        event(3n, "user", "mcp"),
      ]).mcp,
    ).toBe(1n);
  });
});

describe("MCP servers page", () => {
  it("adds a server for the chat's bot by default and more bots on request", async () => {
    const user = userEvent.setup();
    render(<Page botId={2} />);
    expect(await screen.findByText("No MCP servers yet.")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Add server" }));
    const form = screen.getByRole("dialog", { name: "Add MCP server" });
    // Selected bots, never every bot, unless chosen; the chat's bot checked.
    const access = within(form).getByRole("group", { name: "Access" });
    const selected = within(access).getByRole("button", {
      name: "Selected bots",
    });
    expect(selected).toHaveAttribute("aria-pressed", "true");
    expect(
      within(access).getByRole("button", { name: "All bots" }),
    ).toHaveAttribute("aria-pressed", "false");
    const bots = within(form).getByRole("list", { name: "Bots" });
    expect(
      within(bots).getByRole("checkbox", { name: "Second" }),
    ).toBeChecked();
    expect(
      within(bots).getByRole("checkbox", { name: "Helper" }),
    ).not.toBeChecked();
    await user.click(within(bots).getByRole("checkbox", { name: "Helper" }));
    // Pressing the current choice again keeps the checked bots.
    await user.click(selected);

    await user.type(
      within(form).getByRole("textbox", { name: "Server name" }),
      "  Docs search ",
    );
    let release: () => void = () => undefined;
    engine.hold = new Promise<void>((resolve) => {
      release = resolve;
    });
    await user.type(
      within(form).getByRole("textbox", { name: "Endpoint URL" }),
      "https://mcp.example.com/mcp{Enter}",
    );
    // The dialog stays until the engine answers.
    await user.keyboard("{Escape}");
    expect(form).toBeInTheDocument();
    release();

    const row = await serverRow("Docs search");
    expect(within(row).getByText("2 bots")).toBeInTheDocument();
    expect(
      within(row).getByText("https://mcp.example.com/mcp"),
    ).toBeInTheDocument();
    expect(changes()).toEqual([
      {
        op: "add",
        name: "Docs search",
        url: "https://mcp.example.com/mcp",
        bot_ids: [1, 2],
      },
    ]);
    expect(
      screen.queryByRole("dialog", { name: "Add MCP server" }),
    ).not.toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveTextContent("Added Docs search.");
  });

  it("adds a server for every bot, including later ones, only when chosen", async () => {
    const user = userEvent.setup();
    const { rerender } = render(<Page />);
    await screen.findByText("No MCP servers yet.");

    await user.click(screen.getByRole("button", { name: "Add server" }));
    const form = screen.getByRole("dialog", { name: "Add MCP server" });
    const all = within(form).getByRole("button", { name: "All bots" });
    await user.click(all);
    expect(all).toHaveAttribute("aria-pressed", "true");
    expect(
      within(form).getByText(
        "Every bot, including bots created later, can call its tools.",
      ),
    ).toBeInTheDocument();
    expect(within(form).queryByRole("list", { name: "Bots" })).toBeNull();
    await user.type(
      within(form).getByRole("textbox", { name: "Server name" }),
      "Tracker",
    );
    await user.type(
      within(form).getByRole("textbox", { name: "Endpoint URL" }),
      "https://tools.example.org/mcp",
    );
    await user.click(within(form).getByRole("button", { name: "Add server" }));

    const row = await serverRow("Tracker");
    expect(
      within(row).getByRole("button", { name: "Access for Tracker" }),
    ).toHaveAccessibleDescription("All bots, including new ones");
    expect(changes()).toEqual([
      {
        op: "add",
        name: "Tracker",
        url: "https://tools.example.org/mcp",
        bot_ids: null,
      },
    ]);

    // A bot created later is covered without another change.
    rerender(
      <Page bots={[...BOTS, { id: 4, name: "Fourth", sessionId: 14n }]} />,
    );
    await openAccess(user, "Tracker");
    expect(
      within(row).queryByRole("list", { name: "Bots for Tracker" }),
    ).toBeNull();
    expect(changes()).toHaveLength(1);
  });

  it("refuses a bad name or endpoint before sending and explains an engine refusal", async () => {
    engine.servers = [stored(1, "Docs", [1])];
    const user = userEvent.setup();
    render(<Page />);
    await serverRow("Docs");

    await user.click(screen.getByRole("button", { name: "Add server" }));
    const form = screen.getByRole("dialog", { name: "Add MCP server" });
    const name = within(form).getByRole("textbox", { name: "Server name" });
    const url = within(form).getByRole("textbox", { name: "Endpoint URL" });
    const add = within(form).getByRole("button", { name: "Add server" });

    await user.type(name, "docs");
    await user.type(url, "https://mcp.example.com/mcp");
    await user.click(add);
    expect(within(form).getByRole("alert")).toHaveTextContent(
      "Another server already has this name.",
    );
    expect(name).toHaveAttribute("aria-invalid", "true");
    expect(name).toHaveFocus();

    await user.clear(name);
    await user.type(name, "Search");
    await user.clear(url);
    await user.type(url, "https://mcp.example.com/mcp?token=fake");
    await user.click(add);
    expect(within(form).getByRole("alert")).toHaveTextContent(
      "Leave out the query",
    );
    expect(url).toHaveFocus();
    expect(changes()).toEqual([]);

    // The engine refuses an endpoint it does not allow.
    await user.clear(url);
    await user.type(url, "http://10.0.0.5/mcp");
    engine.refuse = { status: 400, error: "invalid" };
    await user.click(add);
    expect(
      await within(form).findByText(/CROFFLE_MCP_ENDPOINTS/u, {
        selector: "[role=alert]",
      }),
    ).toBeInTheDocument();
    // The form keeps what was typed for a correction.
    expect(name).toHaveValue("Search");
    // The page behind the dialog is hidden from assistive technology.
    expect(
      screen.queryByRole("group", { name: "Server Search", hidden: true }),
    ).toBeNull();

    engine.refuse = { status: 429, error: "limited" };
    await user.click(add);
    expect(
      await within(form).findByText(
        "The engine already has 32 MCP servers. Remove one first.",
      ),
    ).toBeInTheDocument();
  });

  it("saves each bot toggle at once, newest last, and keeps future bots out", async () => {
    engine.servers = [stored(1, "Docs", [])];
    const user = userEvent.setup();
    render(<Page />);
    const row = await openAccess(user, "Docs");
    expect(within(row).getByText("No bots")).toBeInTheDocument();
    const list = within(row).getByRole("list", { name: "Bots for Docs" });

    let release: () => void = () => undefined;
    engine.hold = new Promise<void>((resolve) => {
      release = resolve;
    });
    await user.click(within(list).getByRole("checkbox", { name: "Helper" }));
    expect(within(row).getByRole("status")).toHaveTextContent("Saving…");
    // A second toggle while the first saves is sent after it.
    await user.click(within(list).getByRole("checkbox", { name: "Third" }));
    expect(within(list).getByRole("checkbox", { name: "Third" })).toBeChecked();
    release();

    await waitFor(() => {
      expect(within(row).getByRole("status")).toHaveTextContent("Saved.");
    });
    expect(within(row).getByText("2 bots")).toBeInTheDocument();
    expect(changes()).toEqual([
      { op: "assign", id: engine.servers[0]?.id, bot_ids: [1] },
      { op: "assign", id: engine.servers[0]?.id, bot_ids: [1, 3] },
    ]);

    await user.click(within(list).getByRole("checkbox", { name: "Helper" }));
    await waitFor(() => {
      expect(engine.servers[0]?.bot_ids).toEqual([3]);
    });
    expect(within(row).getByText("1 bot")).toBeInTheDocument();
  });

  it("asks before giving a server to every bot and saves no bots when narrowed again", async () => {
    engine.servers = [stored(1, "Docs", [2])];
    const user = userEvent.setup();
    render(<Page />);
    const row = await openAccess(user, "Docs");
    const access = within(row).getByRole("group", { name: "Access for Docs" });
    const selected = within(access).getByRole("button", {
      name: "Selected bots",
    });
    const all = within(access).getByRole("button", { name: "All bots" });

    await user.click(all);
    const question = within(row).getByRole("group", {
      name: "Let every bot, including bots created later, call Docs's tools?",
    });
    const cancel = within(question).getByRole("button", { name: "Cancel" });
    expect(cancel).toHaveFocus();
    await user.click(cancel);
    expect(
      within(row).getByRole("button", { name: "Access for Docs" }),
    ).toHaveFocus();
    expect(changes()).toEqual([]);
    expect(selected).toHaveAttribute("aria-pressed", "true");
    expect(all).toHaveAttribute("aria-pressed", "false");

    await user.click(all);
    await user.click(
      within(row).getByRole("button", { name: "Allow all bots" }),
    );
    await waitFor(() => {
      expect(
        within(row).getByRole("button", { name: "Access for Docs" }),
      ).toHaveAccessibleDescription("All bots, including new ones");
    });
    expect(all).toHaveAttribute("aria-pressed", "true");
    // Pressing the current choice again asks and saves nothing.
    await user.click(all);
    expect(
      within(row).queryByRole("button", { name: "Allow all bots" }),
    ).toBeNull();

    await user.click(selected);
    await waitFor(() => {
      expect(within(row).getByText("No bots")).toBeInTheDocument();
    });
    expect(selected).toHaveAttribute("aria-pressed", "true");
    expect(changes()).toEqual([
      { op: "assign", id: engine.servers[0]?.id, bot_ids: null },
      { op: "assign", id: engine.servers[0]?.id, bot_ids: [] },
    ]);
  });

  it("shows a failed save, then the saved access again", async () => {
    engine.servers = [stored(1, "Docs", [2])];
    const user = userEvent.setup();
    render(<Page />);
    const row = await openAccess(user, "Docs");
    const list = within(row).getByRole("list", { name: "Bots for Docs" });

    engine.refuse = { status: 503, error: "unavailable" };
    await user.click(within(list).getByRole("checkbox", { name: "Helper" }));
    expect(await within(row).findByRole("alert")).toHaveTextContent(
      "Could not save the access. Try again.",
    );
    expect(
      within(list).getByRole("checkbox", { name: "Helper" }),
    ).not.toBeChecked();
    expect(engine.servers[0]?.bot_ids).toEqual([2]);
  });

  it("keeps the chosen access while a reload waits for the saves and its answer", async () => {
    engine.servers = [stored(1, "Docs", [])];
    const user = userEvent.setup();
    const { rerender } = render(<Page />);
    const row = await openAccess(user, "Docs");
    const list = within(row).getByRole("list", { name: "Bots for Docs" });
    const helper = within(list).getByRole("checkbox", { name: "Helper" });
    const third = within(list).getByRole("checkbox", { name: "Third" });
    const reads = listReads();

    const saves = held();
    const answers = held();
    engine.hold = saves.promise;
    engine.holdReads = answers.promise;
    await user.click(helper);
    rerender(<Page revision={1n} />);
    await user.click(third);
    rerender(<Page revision={2n} />);
    expect(listReads()).toBe(reads);
    expect(within(row).getByText("2 bots")).toBeInTheDocument();
    saves.release();

    await waitFor(() => {
      expect(within(row).getByRole("status")).toHaveTextContent("Saved.");
    });
    // Both changes seen meanwhile are read once, after the last save.
    await waitFor(() => {
      expect(listReads()).toBe(reads + 1);
    });
    expect(changes()).toHaveLength(2);
    expect(within(row).getByText("2 bots")).toBeInTheDocument();
    expect(helper).toBeChecked();
    expect(third).toBeChecked();

    // The answer still wins over what this page saved.
    engine.servers = [stored(1, "Docs", [3])];
    answers.release();
    expect(await within(row).findByText("1 bot")).toBeInTheDocument();
    expect(helper).not.toBeChecked();
    expect(listReads()).toBe(reads + 1);
  });

  it("runs a reload put off by a save that then fails", async () => {
    engine.servers = [stored(1, "Docs", [2])];
    const user = userEvent.setup();
    const { rerender } = render(<Page />);
    const row = await openAccess(user, "Docs");
    const reads = listReads();

    const saves = held();
    engine.hold = saves.promise;
    engine.refuse = { status: 503, error: "unavailable" };
    await user.click(within(row).getByRole("checkbox", { name: "Helper" }));
    engine.servers = [stored(1, "Docs", [1, 2, 3])];
    rerender(<Page revision={1n} />);
    expect(listReads()).toBe(reads);
    saves.release();

    expect(await within(row).findByText("3 bots")).toBeInTheDocument();
    expect(listReads()).toBe(reads + 1);
    expect(within(row).getByRole("alert")).toHaveTextContent(
      "Could not save the access. Try again.",
    );
  });

  it("reads again when a save that fails overtook a reload", async () => {
    engine.servers = [stored(1, "Docs", [2])];
    const user = userEvent.setup();
    const { rerender } = render(<Page />);
    const row = await openAccess(user, "Docs");

    const answers = held();
    engine.holdReads = answers.promise;
    engine.servers = [stored(1, "Docs", [1, 2, 3])];
    rerender(<Page revision={1n} />);
    engine.refuse = { status: 503, error: "unavailable" };
    await user.click(within(row).getByRole("checkbox", { name: "Helper" }));
    expect(await within(row).findByRole("alert")).toHaveTextContent(
      "Could not save the access. Try again.",
    );
    answers.release();
    expect(await within(row).findByText("3 bots")).toBeInTheDocument();
  });

  it("removes a server only after confirming", async () => {
    engine.servers = [stored(1, "Docs", null), stored(2, "Tracker", [1])];
    const user = userEvent.setup();
    render(<Page />);
    const row = await serverRow("Docs");

    await user.click(within(row).getByRole("button", { name: "Remove Docs" }));
    const question = within(row).getByRole("group", {
      name: "Remove Docs? Bots can no longer call its tools.",
    });
    await user.click(within(question).getByRole("button", { name: "Keep" }));
    expect(
      within(row).getByRole("button", { name: "Remove Docs" }),
    ).toHaveFocus();
    expect(changes()).toEqual([]);

    await user.click(within(row).getByRole("button", { name: "Remove Docs" }));
    await user.click(
      within(row).getByRole("button", { name: "Remove server" }),
    );
    await waitFor(() => {
      expect(screen.queryByRole("group", { name: "Server Docs" })).toBeNull();
    });
    expect(await serverRow("Tracker")).toBeInTheDocument();
    expect(changes()).toEqual([{ op: "remove", id: stored(1, "", null).id }]);
    expect(screen.getByRole("button", { name: "Add server" })).toHaveFocus();
  });

  it("reloads when the servers change on another device and retries a failed load", async () => {
    engine.down = true;
    const user = userEvent.setup();
    const { rerender } = render(<Page />);
    expect(
      await screen.findByText("Could not load the MCP servers."),
    ).toBeInTheDocument();

    engine.down = false;
    engine.servers = [stored(1, "Docs", [1])];
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(await serverRow("Docs")).toBeInTheDocument();

    engine.servers = [stored(1, "Docs", [1]), stored(2, "Tracker", null)];
    rerender(<Page revision={5n} />);
    expect(await serverRow("Tracker")).toBeInTheDocument();
  });
});

describe("MCP sign-in API", () => {
  it("reads every server's sign-in exactly and refuses a malformed reply", async () => {
    engine.servers = [stored(1, "Docs", [1]), stored(2, "Tracker", null)];
    engine.signIns.set(engine.servers[0]?.id ?? "", {
      status: "connected",
      pending: false,
      outcome: "failed",
    });
    const state = await api.getSignIns(KEY);
    expect(state.enabled).toBe(true);
    expect(state.redirectUri).toBe(CALLBACK);
    expect([...state.servers]).toEqual([
      [
        engine.servers[0]?.id,
        { status: "connected", pending: false, outcome: "failed" },
      ],
      [
        engine.servers[1]?.id,
        { status: "none", pending: false, outcome: null },
      ],
    ]);

    const good = {
      enabled: true,
      redirect_uri: CALLBACK,
      servers: [
        {
          id: stored(1, "", null).id,
          status: "none",
          pending: false,
          outcome: null,
        },
      ],
    };
    const entry = good.servers[0];
    for (const bad of [
      { ...good, redirect_uri: "javascript:alert(1)" },
      { ...good, redirect_uri: "https://user:pass@engine.example.com/cb" },
      { ...good, enabled: "yes" },
      { ...good, servers: [{ ...entry, status: "signed_in" }] },
      { ...good, servers: [{ ...entry, outcome: "maybe" }] },
      { ...good, servers: [{ ...entry, outcome: undefined }] },
      { ...good, servers: [{ ...entry, pending: undefined }] },
      { ...good, servers: [entry, entry] },
    ]) {
      vi.stubGlobal(
        "fetch",
        vi.fn(() => Promise.resolve(json(200, bad))),
      );
      await expect(api.getSignIns(KEY)).rejects.toMatchObject({
        code: "invalid",
      });
    }
  });

  it("sends only the given client ID and scopes and refuses a non-web sign-in page", async () => {
    engine.servers = [stored(1, "Docs", [1])];
    const serverId = engine.servers[0]?.id ?? "";
    await expect(api.startSignIn(KEY, serverId, "", "")).resolves.toEqual({
      url: AUTH_URL,
      host: PROVIDER,
    });
    await api.startSignIn(KEY, serverId, "public-client", "read write");
    expect(signInCalls()).toEqual([
      { op: "start", id: serverId },
      {
        op: "start",
        id: serverId,
        client_id: "public-client",
        scope: "read write",
      },
    ]);

    vi.stubGlobal(
      "fetch",
      vi.fn(() => Promise.resolve(json(200, { url: "javascript:alert(1)" }))),
    );
    await expect(api.startSignIn(KEY, serverId, "", "")).rejects.toMatchObject({
      code: "invalid",
    });
  });

  it("checks client IDs and scopes before they are sent", () => {
    expect(api.clientIdProblem("public-client.example")).toBeNull();
    expect(api.clientIdProblem("client\tid")).not.toBeNull();
    expect(api.clientIdProblem("클라이언트")).not.toBeNull();
    expect(api.scopeText("  read   write\n")).toBe("read write");
    expect(api.scopeText("")).toBe("");
    expect(api.scopeText('read "write"')).toBeNull();
    expect(api.scopeText("read\\write")).toBeNull();
  });
});

describe("MCP server sign-in", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  /** Opens a server's sign-in. */
  async function openSignIn(user: UserEvent, name: string) {
    const row = await serverRow(name);
    await user.click(
      within(row).getByRole("button", { name: `Sign-in for ${name}` }),
    );
    return row;
  }

  it("signs in with a client ID and scopes through a new-tab link and shows the result", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    engine.servers = [stored(1, "Docs", [1, 2])];
    const serverId = engine.servers[0]?.id ?? "";
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    render(<Page />);
    const row = await openSignIn(user, "Docs");

    expect(
      within(row).getByText(
        "Not signed in. Bots call this server without signing in; sign in only if it asks for it.",
      ),
    ).toBeInTheDocument();
    expect(
      within(row).getByText("One sign-in for every bot with access: 2 bots."),
    ).toBeInTheDocument();
    expect(within(row).getByText(/OAuth/u)).toBeInTheDocument();
    expect(within(row).getByText(CALLBACK)).toBeInTheDocument();
    expect(
      within(row).queryByRole("button", { name: "Disconnect" }),
    ).toBeNull();

    await user.type(
      within(row).getByRole("textbox", { name: "Client ID (optional)" }),
      " public-client ",
    );
    await user.type(
      within(row).getByRole("textbox", { name: "Scopes (optional)" }),
      "tools:read  tools:call{Enter}",
    );

    const link = await within(row).findByRole("link", {
      name: `Continue to ${PROVIDER}`,
    });
    expect(link).toHaveAttribute("href", AUTH_URL);
    expect(link).toHaveAttribute("target", "_blank");
    expect(link).toHaveAttribute("rel", "noopener noreferrer");
    expect(signInCalls()).toEqual([
      {
        op: "start",
        id: serverId,
        client_id: "public-client",
        scope: "tools:read tools:call",
      },
    ]);
    // The sign-in page is never text, and nothing is kept in the browser.
    expect(document.body).not.toHaveTextContent("fake-state");
    expect(document.body).not.toHaveTextContent("authorize");
    expect(localStorage.length).toBe(0);
    expect(sessionStorage.length).toBe(0);
    expect(
      await within(row).findByText(
        `Waiting for you to finish signing in on ${PROVIDER}.`,
      ),
    ).toBeInTheDocument();
    expect(within(row).getByText("Signing in…")).toBeInTheDocument();

    finish(serverId, true);
    await act(() => vi.advanceTimersByTimeAsync(POLL_MS));
    expect(await within(row).findByText("Signed in.")).toBeInTheDocument();
    expect(within(row).getByText("Signed in")).toBeInTheDocument();
    expect(within(row).queryByRole("link")).toBeNull();

    // Done: no more checks.
    const reads = engine.calls.length;
    await act(() => vi.advanceTimersByTimeAsync(POLL_MS * 3));
    expect(engine.calls).toHaveLength(reads);
  });

  it("keeps the previous sign-in when signing in again does not finish", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    engine.servers = [stored(1, "Docs", null)];
    const serverId = engine.servers[0]?.id ?? "";
    engine.signIns.set(serverId, {
      status: "connected",
      pending: false,
      outcome: null,
    });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    render(<Page />);
    const row = await openSignIn(user, "Docs");
    expect(await within(row).findByText("Signed in.")).toBeInTheDocument();
    expect(
      within(row).getByText(
        "One sign-in for every bot with access: All bots, including new ones.",
      ),
    ).toBeInTheDocument();
    expect(
      within(row).queryByRole("button", { name: "Start sign-in" }),
    ).toBeNull();

    await user.click(
      within(row).getByRole("button", { name: "Sign in again" }),
    );
    await user.click(
      within(row).getByRole("button", { name: "Start sign-in" }),
    );
    await within(row).findByRole("link", { name: `Continue to ${PROVIDER}` });

    finish(serverId, false);
    await act(() => vi.advanceTimersByTimeAsync(POLL_MS));
    expect(
      await within(row).findByText(
        "The sign-in did not finish. The previous sign-in is still used.",
      ),
    ).toBeInTheDocument();
    expect(within(row).getByText("Signed in")).toBeInTheDocument();
    expect(within(row).queryByRole("link")).toBeNull();
  });

  it("cancels a running sign-in, also one started before the page opened", async () => {
    engine.servers = [stored(1, "Docs", [1])];
    const serverId = engine.servers[0]?.id ?? "";
    engine.signIns.set(serverId, {
      status: "none",
      pending: true,
      outcome: null,
    });
    const user = userEvent.setup();
    render(<Page />);
    const row = await openSignIn(user, "Docs");
    expect(
      await within(row).findByText(
        "Waiting for the sign-in started on this device to finish.",
      ),
    ).toBeInTheDocument();
    // The page of a sign-in started earlier is gone with that page.
    expect(within(row).queryByRole("link")).toBeNull();

    await user.click(
      within(row).getByRole("button", { name: "Cancel sign-in" }),
    );
    expect(
      await within(row).findByText(
        "Not signed in. Bots call this server without signing in; sign in only if it asks for it.",
      ),
    ).toBeInTheDocument();
    expect(signInCalls()).toEqual([{ op: "cancel", id: serverId }]);
    expect(
      screen.getByText("Canceled the sign-in to Docs."),
    ).toBeInTheDocument();
  });

  it("shows a canceled sign-in at once and keeps the working one", async () => {
    engine.servers = [stored(1, "Docs", [1])];
    const serverId = engine.servers[0]?.id ?? "";
    engine.signIns.set(serverId, {
      status: "connected",
      pending: true,
      outcome: null,
    });
    const user = userEvent.setup();
    render(<Page />);
    const row = await openSignIn(user, "Docs");
    const cancel = await within(row).findByRole("button", {
      name: "Cancel sign-in",
    });

    const answers = held();
    engine.holdReads = answers.promise;
    await user.click(cancel);
    expect(await within(row).findByText("Signed in.")).toBeInTheDocument();
    expect(within(row).getByText("Signed in")).toBeInTheDocument();
    expect(within(row).queryByText("Signing in…")).toBeNull();
    expect(cancel).not.toBeInTheDocument();

    // The reload still wins.
    engine.signIns.set(serverId, {
      status: "reconnect",
      pending: false,
      outcome: null,
    });
    answers.release();
    expect(
      await within(row).findByText("Sign-in expired. Reconnect needed."),
    ).toBeInTheDocument();
  });

  it("does not bring back an older failure when a new sign-in is canceled", async () => {
    engine.servers = [stored(1, "Docs", [1])];
    engine.signIns.set(engine.servers[0]?.id ?? "", {
      status: "none",
      pending: false,
      outcome: "failed",
    });
    const user = userEvent.setup();
    render(<Page />);
    const row = await openSignIn(user, "Docs");
    await within(row).findByText("The sign-in did not finish. Try again.");

    const answers = held();
    engine.holdReads = answers.promise;
    await user.click(
      within(row).getByRole("button", { name: "Start sign-in" }),
    );
    await user.click(
      await within(row).findByRole("button", { name: "Cancel sign-in" }),
    );
    expect(await within(row).findByText(/^Not signed in\./u)).toBeVisible();
    expect(within(row).queryByText(/did not finish/u)).toBeNull();
    answers.release();
  });

  it("shows a disconnected server at once, before the reload answers", async () => {
    engine.servers = [stored(1, "Docs", [1])];
    const serverId = engine.servers[0]?.id ?? "";
    engine.signIns.set(serverId, {
      status: "connected",
      pending: false,
      outcome: "connected",
    });
    const user = userEvent.setup();
    render(<Page />);
    const row = await openSignIn(user, "Docs");
    await user.click(
      await within(row).findByRole("button", { name: "Disconnect" }),
    );

    const answers = held();
    engine.holdReads = answers.promise;
    await user.click(within(row).getByRole("button", { name: "Disconnect" }));
    expect(
      await within(row).findByText(/^Not signed in\./u),
    ).toBeInTheDocument();
    expect(within(row).queryByText("Signed in")).toBeNull();

    // The reload still wins: another device signed in meanwhile.
    engine.signIns.set(serverId, {
      status: "connected",
      pending: false,
      outcome: null,
    });
    answers.release();
    expect(await within(row).findByText("Signed in.")).toBeInTheDocument();
  });

  it("disconnects only after confirming and goes back to no sign-in", async () => {
    engine.servers = [stored(1, "Docs", [1])];
    const serverId = engine.servers[0]?.id ?? "";
    engine.signIns.set(serverId, {
      status: "reconnect",
      pending: false,
      outcome: null,
    });
    const user = userEvent.setup();
    render(<Page />);
    expect(
      await within(await serverRow("Docs")).findByText(
        "Sign-in expired. Reconnect needed.",
      ),
    ).toBeInTheDocument();
    const row = await openSignIn(user, "Docs");
    // Reconnecting is offered at once.
    expect(
      within(row).getByRole("button", { name: "Start sign-in" }),
    ).toBeInTheDocument();

    await user.click(within(row).getByRole("button", { name: "Disconnect" }));
    const question = within(row).getByRole("group", {
      name: "Disconnect Docs? The engine forgets its sign-in, and every bot with access calls it without signing in.",
    });
    const keep = within(question).getByRole("button", { name: "Keep" });
    expect(keep).toHaveFocus();
    await user.click(keep);
    expect(
      within(row).getByRole("button", { name: "Sign-in for Docs" }),
    ).toHaveFocus();
    expect(signInCalls()).toEqual([]);

    await user.click(within(row).getByRole("button", { name: "Disconnect" }));
    await user.click(
      within(
        within(row).getByRole("group", { name: /^Disconnect Docs\?/u }),
      ).getByRole("button", { name: "Disconnect" }),
    );
    expect(
      await within(row).findByText(
        "Not signed in. Bots call this server without signing in; sign in only if it asks for it.",
      ),
    ).toBeInTheDocument();
    expect(signInCalls()).toEqual([{ op: "disconnect", id: serverId }]);
    expect(
      within(row).queryByText("Sign-in expired. Reconnect needed."),
    ).toBeNull();
  });

  it("explains a refused start and keeps what was typed", async () => {
    engine.servers = [stored(1, "Docs", [1])];
    const user = userEvent.setup();
    render(<Page />);
    const row = await openSignIn(user, "Docs");
    const scopes = within(row).getByRole("textbox", {
      name: "Scopes (optional)",
    });

    await user.type(scopes, 'read "all"');
    await user.click(
      within(row).getByRole("button", { name: "Start sign-in" }),
    );
    expect(within(row).getByRole("alert")).toHaveTextContent(
      "Separate scopes with spaces",
    );
    expect(signInCalls()).toEqual([]);

    await user.clear(scopes);
    await user.type(scopes, "read");
    engine.refuse = { status: 503, error: "unavailable" };
    await user.click(
      within(row).getByRole("button", { name: "Start sign-in" }),
    );
    expect(
      await within(row).findByText(/Could not reach the server's sign-in/u),
    ).toBeInTheDocument();
    expect(within(row).queryByRole("link")).toBeNull();
    expect(scopes).toHaveValue("read");
  });

  it("says why signing in is unavailable instead of offering it", async () => {
    engine.servers = [stored(1, "Docs", [1])];
    engine.enabled = false;
    const user = userEvent.setup();
    const { rerender } = render(<Page />);
    const row = await openSignIn(user, "Docs");
    expect(
      await within(row).findByText(/Signing in is off/u),
    ).toBeInTheDocument();
    expect(
      within(row).queryByRole("button", { name: "Start sign-in" }),
    ).toBeNull();

    engine.enabled = true;
    engine.redirect = null;
    rerender(<Page revision={2n} />);
    expect(
      await within(row).findByText(/opened over https:\/\//u),
    ).toBeInTheDocument();
    expect(
      within(row).queryByRole("button", { name: "Start sign-in" }),
    ).toBeNull();

    // The app shell cannot open the provider's page in this browser.
    engine.redirect = CALLBACK;
    vi.stubGlobal("isTauri", true);
    rerender(<Page revision={3n} />);
    expect(
      await within(row).findByText(/Open croffle in a web browser/u),
    ).toBeInTheDocument();
    expect(
      within(row).queryByRole("button", { name: "Start sign-in" }),
    ).toBeNull();
  });

  it("follows a sign-in finished on another device", async () => {
    engine.servers = [stored(1, "Docs", [1])];
    const serverId = engine.servers[0]?.id ?? "";
    const { rerender } = render(<Page />);
    const row = await serverRow("Docs");
    await waitFor(() => {
      expect(engine.calls.some((call) => call.path === "/api/mcp/oauth")).toBe(
        true,
      );
    });
    expect(within(row).queryByText("Signed in")).toBeNull();

    engine.signIns.set(serverId, {
      status: "connected",
      pending: false,
      outcome: null,
    });
    rerender(<Page revision={4n} />);
    expect(await within(row).findByText("Signed in")).toBeInTheDocument();

    engine.signIns.delete(serverId);
    rerender(<Page revision={5n} />);
    await waitFor(() => {
      expect(within(row).queryByText("Signed in")).toBeNull();
    });
  });

  it("still lists and assigns servers when the sign-ins cannot be read", async () => {
    engine.servers = [stored(1, "Docs", [])];
    vi.stubGlobal(
      "fetch",
      vi.fn((path: string, init: RequestInit) =>
        path === "/api/mcp/oauth"
          ? Promise.resolve(json(404, { error: "not_found" }))
          : handle(path, init),
      ),
    );
    const user = userEvent.setup();
    render(<Page />);
    const row = await openSignIn(user, "Docs");
    expect(
      await within(row).findByText("Could not load the sign-in."),
    ).toBeInTheDocument();

    await user.click(
      within(row).getByRole("button", { name: "Access for Docs" }),
    );
    await user.click(
      within(
        within(row).getByRole("list", { name: "Bots for Docs" }),
      ).getByRole("checkbox", { name: "Helper" }),
    );
    await waitFor(() => {
      expect(engine.servers[0]?.bot_ids).toEqual([1]);
    });
  });
});

describe("MCP servers in Settings", () => {
  it("finds the page from search and stays open when adding is dismissed", async () => {
    engine.servers = [stored(1, "Docs", [1])];
    const telemetry: Telemetry = {
      state: null,
      saving: false,
      failed: false,
      choose: () => undefined,
      answer: () => undefined,
      refresh: () => undefined,
    };
    const user = userEvent.setup();
    render(
      <SettingsDialog
        telemetry={telemetry}
        engineKey={KEY}
        bots={BOTS}
        aiRevision={0n}
        approvalsRevision={0n}
        mcpRevision={0n}
        integrationsRevision={0n}
        channelsRevision={0n}
        theme="light"
        onToggleTheme={() => undefined}
        nodesEngine={{
          status: "online",
          error: null,
          key: KEY,
          nodes: [],
          devices: [],
          grant: () => undefined,
          revoke: () => undefined,
        }}
        deviceProps={{
          devices: [],
          currentId: null,
          onRevoke: () => undefined,
          disabled: false,
        }}
        tree={undefined}
        changeTree={undefined}
        online
      />,
    );
    await user.click(screen.getByRole("button", { name: "Settings" }));
    const dialog = await screen.findByRole("dialog", { name: "Settings" });
    await user.type(
      within(dialog).getByRole("searchbox", { name: "Search settings" }),
      "mcp",
    );
    await user.click(
      within(dialog).getByRole("button", { name: "MCP servers" }),
    );

    const page = await within(dialog).findByRole("region", {
      name: "MCP servers",
    });
    expect(
      await within(page).findByRole("group", { name: "Server Docs" }),
    ).toBeInTheDocument();
    expect(within(page).getByText("1 bot")).toBeInTheDocument();

    const add = within(dialog).getByRole("button", { name: "Add server" });
    for (const dismiss of [
      () => user.keyboard("{Escape}"),
      () => user.click(screen.getByRole("button", { name: "Cancel" })),
    ]) {
      await user.click(add);
      const form = await screen.findByRole("dialog", {
        name: "Add MCP server",
      });
      const name = within(form).getByRole("textbox", { name: "Server name" });
      // What a dismissed dialog held is gone.
      expect(name).toHaveValue("");
      await user.type(name, "Search");
      await user.type(
        within(form).getByRole("textbox", { name: "Endpoint URL" }),
        "https://mcp.example.com/mcp",
      );
      await dismiss();
      await waitFor(() => {
        expect(add).toHaveFocus();
      });
      expect(form).not.toBeInTheDocument();
      expect(screen.getByRole("dialog", { name: "Settings" })).toBe(dialog);
    }
    expect(changes()).toEqual([]);
  });
});
