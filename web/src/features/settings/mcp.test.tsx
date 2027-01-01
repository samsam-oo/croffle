import { create } from "@bufbuild/protobuf";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { NO_NOTIFICATIONS } from "../../test/notifications";
import { openOverHttp, openSecurely } from "../../test/origin";
import { openOptions, pickOption } from "../../test/select";
import type { Bot, NodeInfo } from "../connection";
import { changed } from "../connection/changes";
import { MCP, SHELL } from "../screen/scopes";
import { McpPage } from "./McpPage";
import * as api from "./mcp";
import { startNativeMcp } from "./nativeMcp";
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

/** An online node that offers MCP and may use it. */
const STUDIO: NodeInfo = {
  id: 7,
  scopes: SHELL | MCP,
  effective: SHELL | MCP,
  online: true,
  hostname: "studio.local",
};

interface Stored {
  id: string;
  name: string;
  /** Either this or `stdio`, never both. */
  url?: string;
  stdio?: { command: string; args: string[] };
  node_id?: number;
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

/** A server that node 7 starts from a command. */
function direct(
  id: number,
  name: string,
  command: string,
  args: string[],
): Stored {
  return {
    id: id.toString(16).padStart(32, "0"),
    name,
    stdio: { command, args },
    node_id: 7,
    bot_ids: [],
  };
}

async function handle(path: string, init: RequestInit): Promise<Response> {
  const headers = new Headers(init.headers);
  if (headers.get("Authorization") !== `Bearer ${KEY}`) {
    return json(401, { error: "unauthorized" });
  }
  const method = init.method ?? "GET";
  const body =
    typeof init.body === "string"
      ? (JSON.parse(init.body) as Record<string, unknown>)
      : null;
  engine.calls.push({ method, path, body });
  if (method === "GET" && path === "/api/chat/auto-organize") {
    return json(200, { enabled: true });
  }
  if (path === "/api/mcp/oauth") {
    return signInRoute(method, body);
  }
  if (path !== "/api/mcp") {
    return json(404, { error: "not_found" });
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
      // Exactly one target, and only a node starts a command.
      if (
        "url" in body === "stdio" in body ||
        ("stdio" in body && !("node_id" in body))
      ) {
        return json(400, { error: "invalid" });
      }
      engine.next += 1;
      engine.servers.push({
        id: stored(engine.next, name, botIds).id,
        name,
        ...("stdio" in body
          ? { stdio: body["stdio"] as NonNullable<Stored["stdio"]> }
          : { url: String(body["url"]) }),
        ...("node_id" in body ? { node_id: Number(body["node_id"]) } : {}),
        bot_ids: botIds,
      });
      break;
    }
    case "update": {
      const name = String(body["name"]);
      if (
        engine.servers.some(
          (entry) =>
            entry !== found && entry.name.toLowerCase() === name.toLowerCase(),
        )
      ) {
        return json(409, { error: "conflict" });
      }
      if (
        found === undefined ||
        "bot_ids" in body ||
        "url" in body === "stdio" in body ||
        ("stdio" in body && !("node_id" in body))
      ) {
        return json(400, { error: "invalid" });
      }
      const place = ({ url, stdio, node_id }: Stored) =>
        JSON.stringify([url, stdio, node_id]);
      const next: Stored = {
        id: found.id,
        name,
        ...("stdio" in body
          ? { stdio: body["stdio"] as NonNullable<Stored["stdio"]> }
          : { url: String(body["url"]) }),
        ...("node_id" in body ? { node_id: Number(body["node_id"]) } : {}),
        bot_ids: found.bot_ids,
      };
      // A sign-in never goes to another address.
      if (place(found) !== place(next)) engine.signIns.delete(found.id);
      engine.servers = engine.servers.map((entry) =>
        entry === found ? next : entry,
      );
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

/** The requests to anything but the server list and the sign-ins. */
function otherCalls() {
  return engine.calls.filter(
    (call) => call.path !== "/api/mcp" && call.path !== "/api/mcp/oauth",
  );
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
  nodes = [],
  online = true,
  revision = 0n,
  botId,
}: {
  readonly bots?: readonly Bot[];
  readonly nodes?: readonly NodeInfo[];
  readonly online?: boolean;
  readonly revision?: bigint;
  readonly botId?: number;
}) {
  return (
    <McpPage
      engineKey={KEY}
      nodes={nodes}
      online={online}
      bots={bots}
      revision={revision}
      botId={botId}
    />
  );
}

/** The listed server named `name`, once loaded. */
function serverRow(name: string) {
  return screen.findByRole("group", { name: `Server ${name}` });
}

/** The one button of a listed server, once it says `text` after its name. */
function rowButton(name: string, text = "") {
  return screen.findByRole("button", {
    name: new RegExp(`^${name}, .*${text}`, "u"),
  });
}

/** The dialog of a server, or on a phone its sheet. */
function dialogOf(name: string) {
  return screen.findByRole("dialog", { name });
}

function expectNoDialog(name: string) {
  expect(screen.queryByRole("dialog", { name })).toBeNull();
}

/** Opens a server's access; `users` is who its row says may use it. */
async function openAccess(user: UserEvent, name: string, users: string) {
  await user.click(await rowButton(name, users));
  const dialog = await dialogOf(name);
  expect(
    within(dialog).getByRole("group", { name: `Access for ${name}` }),
  ).toBeInTheDocument();
  return dialog;
}

/** The "All" checkbox of an access choice, apart from the bots' own. */
function allBox(scope: HTMLElement) {
  const access = within(scope).getByRole("group", { name: /^Access/u });
  return within(access).getByRole("checkbox", { name: "All" });
}

/** The bots' own checkboxes, in order. */
function botBoxes(scope: HTMLElement) {
  const list = within(scope).getByRole("list", { name: /^Bots/u });
  return within(list).getAllByRole("checkbox");
}

/** Which bots are checked, by their text, in order. */
function checkedBots(scope: HTMLElement) {
  return botBoxes(scope)
    .filter((box) => box.getAttribute("aria-checked") === "true")
    .map((box) => box.textContent);
}

/** Closes the dialog of `name`; the browser may answer that later. */
async function closeDialog(user: UserEvent, name: string) {
  await user.click(
    within(await dialogOf(name)).getByRole("button", { name: "Close" }),
  );
  await waitFor(() => {
    expectNoDialog(name);
    expect(window.location.pathname).toBe("/settings/mcp");
  });
}

/** Asks to remove `name` from the menu of its dialog. */
async function askRemoval(user: UserEvent, name: string) {
  const dialog = within(await dialogOf(name));
  await user.click(dialog.getByRole("button", { name: "More actions" }));
  await user.click(dialog.getByRole("menuitem", { name: `Remove ${name}` }));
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

  it("reads which node calls a server and refuses a malformed one", async () => {
    engine.servers = [
      {
        ...stored(1, "Figma", [1]),
        url: "http://127.0.0.1:3845/mcp",
        node_id: 7,
      },
    ];
    await expect(api.getServers(KEY)).resolves.toEqual([
      {
        id: engine.servers[0]?.id,
        name: "Figma",
        url: "http://127.0.0.1:3845/mcp",
        nodeId: 7,
        botIds: [1],
      },
    ]);
    for (const bad of [0, -1, "7", null]) {
      engine.servers = [
        { ...stored(1, "Figma", []), node_id: bad } as unknown as Stored,
      ];
      await expect(api.getServers(KEY)).rejects.toMatchObject({
        code: "invalid",
      });
    }
  });

  it("reads a node's command exactly and refuses a malformed one", async () => {
    const args = ["-y", " My  Files ", ""];
    engine.servers = [direct(1, "Files", "npx", args)];
    const [files] = await api.getServers(KEY);
    expect(files).toEqual({
      id: engine.servers[0]?.id,
      name: "Files",
      stdio: { command: "npx", args },
      nodeId: 7,
      botIds: [],
    });

    const { stdio, ...bare } = direct(1, "Files", "npx", []);
    engine.servers = [
      { ...bare, stdio: { command: "npx" } } as unknown as Stored,
    ];
    await expect(api.getServers(KEY)).resolves.toMatchObject([
      { stdio: { command: "npx", args: [] } },
    ]);

    for (const bad of [
      bare,
      { ...bare, stdio, url: "stdio://files" },
      { ...bare, stdio, url: "" },
      { ...bare, stdio, url: null },
      { ...bare, stdio: null },
      { ...bare, stdio: null, url: "stdio://files" },
      { ...bare, stdio, node_id: undefined },
      { ...bare, stdio: "npx" },
      { ...bare, stdio: { args: [] } },
      { ...bare, stdio: { command: 1, args: [] } },
      { ...bare, stdio: { command: "npx", args: "-y" } },
      { ...bare, stdio: { command: "npx", args: null } },
      { ...bare, stdio: { command: "npx", args: ["-y", 1] } },
    ]) {
      engine.servers = [bad as unknown as Stored];
      await expect(
        api.getServers(KEY),
        JSON.stringify(bad),
      ).rejects.toMatchObject({ code: "invalid" });
    }
  });

  it("checks a command's shape before it is sent", () => {
    for (const good of [
      "npx",
      "uvx",
      "node",
      "python3.12",
      "g++",
      "/opt/homebrew/bin/npx",
      "/Applications/My App.app/Contents/MacOS/server",
      "C:\\Program Files\\nodejs\\node.exe",
      "C:/tools/server.exe",
    ]) {
      expect(api.commandProblemKey(good), good).toBeNull();
    }
    for (const bad of [
      "",
      " ",
      " npx",
      "npx ",
      "npx -y",
      "-y",
      "./server",
      "../server",
      "bin/server",
      "bin\\server",
      "~/bin/server",
      "$HOME/server",
      "npx;true",
      "/opt/ser\nver",
      "/opt/ser\u007fver",
      "/opt/\u202eserver",
    ]) {
      expect(api.commandProblemKey(bad), JSON.stringify(bad)).not.toBeNull();
    }
  });

  it("checks a command's arguments before they are sent", () => {
    expect(api.argsProblemKey("npx", [])).toBeNull();
    expect(
      api.argsProblemKey("npx", ["-y", " My  Files ", "$HOME", "a;b", "가"]),
    ).toBeNull();
    for (const bad of ["a\0b", "\u001b[31m", "\u009b", "a\u202eb", "\u2066a"]) {
      expect(
        api.argsProblemKey("npx", ["-y", bad]),
        JSON.stringify(bad),
      ).not.toBeNull();
    }

    const many = Array.from({ length: 64 }, () => "a");
    expect(api.argsProblemKey("npx", many)).toBeNull();
    expect(api.argsProblemKey("npx", [...many, "a"])).not.toBeNull();

    // The limit is the bytes of the compact JSON, command included.
    const room = 2048 - JSON.stringify({ command: "npx", args: [""] }).length;
    expect(api.argsProblemKey("npx", ["a".repeat(room)])).toBeNull();
    expect(api.argsProblemKey("npx", ["a".repeat(room + 1)])).not.toBeNull();
    expect(api.argsProblemKey("node", ["a".repeat(room)])).not.toBeNull();
    expect(api.argsProblemKey("npx", ["가".repeat(room / 2)])).not.toBeNull();
    // An escaped quote takes two bytes.
    expect(api.argsProblemKey("npx", ['"'.repeat(room)])).not.toBeNull();
  });

  it("checks a node's endpoint before it is sent", () => {
    expect(api.nodeUrlProblemKey("http://127.0.0.1:3845/mcp")).toBeNull();
    expect(api.nodeUrlProblemKey("http://localhost:3845")).toBeNull();
    for (const bad of [
      "",
      "localhost:3845/mcp",
      "stdio://figma",
      "http:127.0.0.1/mcp",
      "http://127.0.0.1:3845/m cp",
      "http://user:pass@127.0.0.1:3845/mcp",
      "http://127.0.0.1:3845/mcp?token=x",
      "http://127.0.0.1:3845/mcp#part",
    ]) {
      expect(api.nodeUrlProblemKey(bad)).not.toBeNull();
    }
  });

  it("checks an endpoint's shape before it is sent", () => {
    expect(api.urlProblemKey("https://mcp.example.com/mcp")).toBeNull();
    expect(api.urlProblemKey("http://192.0.2.10:8080/mcp")).toBeNull();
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
      expect(api.urlProblemKey(bad)).not.toBeNull();
    }
    expect(api.nameProblemKey("a".repeat(64))).toBeNull();
    // 22 three-byte characters are 66 bytes.
    expect(api.nameProblemKey("가".repeat(22))).not.toBeNull();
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
    const servers = within(screen.getByRole("region", { name: "MCP servers" }));
    expect(await servers.findByText("No MCP servers yet.")).toBeInTheDocument();

    await user.click(servers.getByRole("button", { name: "Add server" }));
    const form = screen.getByRole("dialog", { name: "Add MCP server" });
    // Never every bot unless chosen; only the chat's bot is checked.
    expect(allBox(form)).not.toBeChecked();
    expect(checkedBots(form)).toEqual(["Second"]);
    const bots = within(form).getByRole("list", { name: "Bots" });
    await user.click(within(bots).getByRole("checkbox", { name: "Helper" }));
    expect(checkedBots(form)).toEqual(["Helper", "Second"]);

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
    // The row's one button says in full what is cut in the list.
    expect(within(row).getAllByRole("button")).toEqual([
      within(row).getByRole("button", {
        name: "Docs search, Engine · https://mcp.example.com/mcp, 2 bots",
      }),
    ]);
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
    expect(allBox(form)).not.toBeChecked();
    expect(checkedBots(form)).toEqual([]);
    await user.click(allBox(form));
    expect(allBox(form)).toBeChecked();
    expect(within(form).getByText(/future bots/iu)).toBeInTheDocument();
    expect(checkedBots(form)).toEqual(["Helper", "Second", "Third"]);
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
      within(row).getByRole("button", {
        name: "Tracker, Engine · https://tools.example.org/mcp, All bots",
      }),
    ).not.toHaveAccessibleDescription();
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
    const dialog = await openAccess(user, "Tracker", "All bots");
    expect(allBox(dialog)).toBeChecked();
    expect(checkedBots(dialog)).toEqual([
      "Helper",
      "Second",
      "Third",
      "Fourth",
    ]);
    expect(changes()).toHaveLength(1);
  });

  it("adds a server for the bots checked one by one, not for later ones", async () => {
    const user = userEvent.setup();
    render(<Page botId={2} />);
    await screen.findByText("No MCP servers yet.");
    await user.click(screen.getByRole("button", { name: "Add server" }));
    const form = screen.getByRole("dialog", { name: "Add MCP server" });

    // Clearing All leaves nobody, not the bot checked before it.
    await user.click(allBox(form));
    await user.click(allBox(form));
    expect(allBox(form)).not.toBeChecked();
    expect(checkedBots(form)).toEqual([]);

    // Taking one bot out of All keeps the others.
    await user.click(allBox(form));
    const second = within(form).getByRole("checkbox", { name: "Second" });
    await user.click(second);
    expect(allBox(form)).not.toBeChecked();
    expect(checkedBots(form)).toEqual(["Helper", "Third"]);
    // Every bot checked by hand is still not All.
    await user.click(second);
    expect(checkedBots(form)).toEqual(["Helper", "Second", "Third"]);
    expect(allBox(form)).not.toBeChecked();

    await user.click(
      within(form).getByRole("textbox", { name: "Server name" }),
    );
    await user.paste("Docs");
    await user.click(
      within(form).getByRole("textbox", { name: "Endpoint URL" }),
    );
    await user.paste("https://mcp.example.com/mcp");
    await user.keyboard("{Enter}");
    expect(await rowButton("Docs", "3 bots")).toBeInTheDocument();
    expect(changes()).toEqual([
      {
        op: "add",
        name: "Docs",
        url: "https://mcp.example.com/mcp",
        bot_ids: [1, 2, 3],
      },
    ]);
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
    const dialog = await openAccess(user, "Docs", "No bots");
    let list = within(dialog).getByRole("list", { name: "Bots for Docs" });
    for (const box of within(list).getAllByRole("checkbox")) {
      expect(box).not.toBeChecked();
    }

    let release: () => void = () => undefined;
    engine.hold = new Promise<void>((resolve) => {
      release = resolve;
    });
    await user.click(within(list).getByRole("checkbox", { name: "Helper" }));
    expect(within(dialog).getByRole("status")).toHaveTextContent("Saving…");
    // A second toggle while the first saves is sent after it.
    await user.click(within(list).getByRole("checkbox", { name: "Third" }));
    expect(within(list).getByRole("checkbox", { name: "Third" })).toBeChecked();
    release();

    await waitFor(() => {
      expect(within(dialog).getByRole("status")).toHaveTextContent("Saved.");
    });
    await closeDialog(user, "Docs");
    expect(
      within(await serverRow("Docs")).getByText("2 bots"),
    ).toBeInTheDocument();
    expect(changes()).toEqual([
      { op: "assign", id: engine.servers[0]?.id, bot_ids: [1] },
      { op: "assign", id: engine.servers[0]?.id, bot_ids: [1, 3] },
    ]);

    list = within(await openAccess(user, "Docs", "2 bots")).getByRole("list", {
      name: "Bots for Docs",
    });
    await user.click(within(list).getByRole("checkbox", { name: "Helper" }));
    await waitFor(() => {
      expect(engine.servers[0]?.bot_ids).toEqual([3]);
    });
    await closeDialog(user, "Docs");
    expect(
      within(await serverRow("Docs")).getByText("1 bot"),
    ).toBeInTheDocument();
  });

  it("gives a server to every bot and takes it back at once, without asking", async () => {
    engine.servers = [stored(1, "Docs", [2])];
    const user = userEvent.setup();
    render(<Page />);
    const dialog = await openAccess(user, "Docs", "1 bot");
    const all = allBox(dialog);
    expect(all).not.toBeChecked();
    expect(checkedBots(dialog)).toEqual(["Second"]);

    await user.click(all);
    expect(all).toBeChecked();
    expect(checkedBots(dialog)).toEqual(["Helper", "Second", "Third"]);
    await waitFor(() => {
      expect(engine.servers[0]?.bot_ids).toBeNull();
    });
    expect(all).toHaveFocus();

    // Nobody is left, not the bot that had it before.
    await user.click(all);
    expect(all).not.toBeChecked();
    expect(checkedBots(dialog)).toEqual([]);
    await waitFor(() => {
      expect(engine.servers[0]?.bot_ids).toEqual([]);
    });
    expect(all).toHaveFocus();
    expect(changes()).toEqual([
      { op: "assign", id: engine.servers[0]?.id, bot_ids: null },
      { op: "assign", id: engine.servers[0]?.id, bot_ids: [] },
    ]);
    await closeDialog(user, "Docs");
    expect(await rowButton("Docs", "No bots")).toBeInTheDocument();
  });

  it("keeps the other bots, but no later one, when one is taken out of All", async () => {
    engine.servers = [stored(1, "Docs", null)];
    const user = userEvent.setup();
    // The list's order is not the order of the IDs.
    const bots = [...BOTS].reverse();
    const { rerender } = render(<Page bots={bots} />);
    const dialog = await openAccess(user, "Docs", "All bots");
    const second = within(dialog).getByRole("checkbox", { name: "Second" });

    await user.click(second);
    expect(allBox(dialog)).not.toBeChecked();
    expect(checkedBots(dialog)).toEqual(["Third", "Helper"]);
    // Every bot checked by hand is still not All.
    await user.click(second);
    expect(checkedBots(dialog)).toEqual(["Third", "Second", "Helper"]);
    expect(allBox(dialog)).not.toBeChecked();
    await waitFor(() => {
      expect(engine.servers[0]?.bot_ids).toEqual([1, 2, 3]);
    });
    expect(changes()).toEqual([
      { op: "assign", id: engine.servers[0]?.id, bot_ids: [1, 3] },
      { op: "assign", id: engine.servers[0]?.id, bot_ids: [1, 2, 3] },
    ]);

    rerender(
      <Page bots={[...bots, { id: 4, name: "Fourth", sessionId: 14n }]} />,
    );
    expect(
      within(dialog).getByRole("checkbox", { name: "Fourth" }),
    ).not.toBeChecked();
    expect(allBox(dialog)).not.toBeChecked();
  });

  it("gives a server to every later bot while there are none", async () => {
    engine.servers = [stored(1, "Docs", [])];
    const user = userEvent.setup();
    const { rerender } = render(<Page bots={[]} />);
    const dialog = await openAccess(user, "Docs", "No bots");
    await user.click(allBox(dialog));
    await waitFor(() => {
      expect(engine.servers[0]?.bot_ids).toBeNull();
    });
    rerender(<Page />);
    expect(allBox(dialog)).toBeChecked();
    expect(checkedBots(dialog)).toEqual(["Helper", "Second", "Third"]);
  });

  it("tells All from a bot of that name", async () => {
    engine.servers = [stored(1, "Docs", [])];
    const user = userEvent.setup();
    render(
      <Page
        bots={[
          { id: 1, name: "All", sessionId: 11n },
          { id: 2, name: "Helper", sessionId: 12n },
        ]}
      />,
    );
    const dialog = await openAccess(user, "Docs", "No bots");
    const [bot] = botBoxes(dialog);
    if (bot === undefined) throw new Error("no bot is listed");
    await user.click(bot);
    expect(checkedBots(dialog)).toEqual(["All"]);
    await waitFor(() => {
      expect(engine.servers[0]?.bot_ids).toEqual([1]);
    });
    expect(allBox(dialog)).not.toBeChecked();
    await user.click(allBox(dialog));
    expect(checkedBots(dialog)).toEqual(["All", "Helper"]);
    await waitFor(() => {
      expect(engine.servers[0]?.bot_ids).toBeNull();
    });
  });

  it.each([
    { change: "giving it to every bot", saved: [2], box: "All" },
    { change: "taking it from every bot", saved: null, box: "All" },
    { change: "taking one bot out of All", saved: null, box: "Helper" },
  ])("shows the saved access again after $change fails", async (entry) => {
    engine.servers = [stored(1, "Docs", entry.saved)];
    const user = userEvent.setup();
    render(<Page />);
    const users = entry.saved === null ? "All bots" : "1 bot";
    const dialog = await openAccess(user, "Docs", users);
    const all = allBox(dialog);
    const before = checkedBots(dialog);
    const box =
      entry.box === "All"
        ? all
        : within(dialog).getByRole("checkbox", { name: entry.box });

    const save = held();
    engine.hold = save.promise;
    engine.refuse = { status: 503, error: "unavailable" };
    await user.click(box);
    // The choice shows until the engine refuses it.
    expect(checkedBots(dialog)).not.toEqual(before);
    save.release();
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "Could not save the access. Try again.",
    );
    expect(checkedBots(dialog)).toEqual(before);
    expect(all).toHaveAttribute("aria-checked", String(entry.saved === null));
    expect(engine.servers[0]?.bot_ids).toEqual(entry.saved);
    expect(changes()).toHaveLength(1);
  });

  /** `count` bots, "Bot 1" first. */
  function manyBots(count: number): Bot[] {
    return Array.from({ length: count }, (_, index) => ({
      id: index + 1,
      name: `Bot ${String(index + 1)}`,
      sessionId: BigInt(index + 1),
    }));
  }

  it("names every bot but one up to the limit, and no bot past it", async () => {
    engine.servers = [stored(1, "Docs", null)];
    const user = userEvent.setup();
    const bots = manyBots(api.MAX_BOTS + 1);
    render(<Page bots={bots} />);
    const dialog = await openAccess(user, "Docs", "All bots");
    const all = allBox(dialog);
    const [first, second] = botBoxes(dialog);
    if (first === undefined || second === undefined) {
      throw new Error("the bots are not listed");
    }

    await user.click(first);
    await waitFor(() => {
      expect(engine.servers[0]?.bot_ids).toEqual(
        bots.slice(1).map((bot) => bot.id),
      );
    });
    expect(all).not.toBeChecked();
    // At the limit a bot is only taken out, or All is chosen again.
    expect(first).not.toBeChecked();
    expect(first).toBeDisabled();
    expect(second).toBeEnabled();
    expect(all).toBeEnabled();
    expect(changes()).toHaveLength(1);
  });

  it("asks to clear All first when the other bots are too many to name", async () => {
    engine.servers = [stored(1, "Docs", null)];
    const user = userEvent.setup();
    const bots = manyBots(api.MAX_BOTS + 2);
    render(<Page bots={bots} />);
    const dialog = await openAccess(user, "Docs", "All bots");
    const boxes = botBoxes(dialog);
    const [first] = boxes;
    if (first === undefined) throw new Error("the bots are not listed");
    expect(checkedBots(dialog)).toHaveLength(bots.length);
    expect(boxes.every((box) => box.matches(":disabled"))).toBe(true);
    const guidance = within(dialog).getByText(/clear All first/u);

    await user.click(first);
    expect(first).toBeChecked();
    expect(changes()).toEqual([]);

    await user.click(allBox(dialog));
    expect(guidance).not.toBeInTheDocument();
    expect(checkedBots(dialog)).toEqual([]);
    await user.click(first);
    await waitFor(() => {
      expect(engine.servers[0]?.bot_ids).toEqual([1]);
    });
    expect(changes()).toEqual([
      { op: "assign", id: engine.servers[0]?.id, bot_ids: [] },
      { op: "assign", id: engine.servers[0]?.id, bot_ids: [1] },
    ]);
  });

  it("shows a failed save, then the saved access again", async () => {
    engine.servers = [stored(1, "Docs", [2])];
    const user = userEvent.setup();
    render(<Page />);
    const dialog = await openAccess(user, "Docs", "1 bot");
    const list = within(dialog).getByRole("list", { name: "Bots for Docs" });

    engine.refuse = { status: 503, error: "unavailable" };
    await user.click(within(list).getByRole("checkbox", { name: "Helper" }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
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
    const dialog = await openAccess(user, "Docs", "No bots");
    const list = within(dialog).getByRole("list", { name: "Bots for Docs" });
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
    expect(helper).toBeChecked();
    expect(third).toBeChecked();
    saves.release();

    await waitFor(() => {
      expect(within(dialog).getByRole("status")).toHaveTextContent("Saved.");
    });
    // Both changes seen meanwhile are read once, after the last save.
    await waitFor(() => {
      expect(listReads()).toBe(reads + 1);
    });
    expect(changes()).toHaveLength(2);
    expect(helper).toBeChecked();
    expect(third).toBeChecked();

    // The answer still wins over what this page saved.
    engine.servers = [stored(1, "Docs", [3])];
    answers.release();
    await waitFor(() => {
      expect(helper).not.toBeChecked();
    });
    expect(third).toBeChecked();
    expect(listReads()).toBe(reads + 1);
    await closeDialog(user, "Docs");
    expect(await rowButton("Docs", "1 bot")).toBeInTheDocument();
  });

  it("runs a reload put off by a save that then fails", async () => {
    engine.servers = [stored(1, "Docs", [2])];
    const user = userEvent.setup();
    const { rerender } = render(<Page />);
    const dialog = await openAccess(user, "Docs", "1 bot");
    const reads = listReads();

    const saves = held();
    engine.hold = saves.promise;
    engine.refuse = { status: 503, error: "unavailable" };
    await user.click(within(dialog).getByRole("checkbox", { name: "Helper" }));
    engine.servers = [stored(1, "Docs", [1, 2, 3])];
    rerender(<Page revision={1n} />);
    expect(listReads()).toBe(reads);
    saves.release();

    await waitFor(() => {
      expect(checkedBots(dialog)).toEqual(["Helper", "Second", "Third"]);
    });
    expect(allBox(dialog)).not.toBeChecked();
    expect(listReads()).toBe(reads + 1);
    expect(within(dialog).getByRole("alert")).toHaveTextContent(
      "Could not save the access. Try again.",
    );
    await closeDialog(user, "Docs");
    expect(await rowButton("Docs", "3 bots")).toBeInTheDocument();
  });

  it("reads again when a save that fails overtook a reload", async () => {
    engine.servers = [stored(1, "Docs", [2])];
    const user = userEvent.setup();
    const { rerender } = render(<Page />);
    const dialog = await openAccess(user, "Docs", "1 bot");

    const answers = held();
    engine.holdReads = answers.promise;
    engine.servers = [stored(1, "Docs", [1, 2, 3])];
    rerender(<Page revision={1n} />);
    engine.refuse = { status: 503, error: "unavailable" };
    await user.click(within(dialog).getByRole("checkbox", { name: "Helper" }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "Could not save the access. Try again.",
    );
    answers.release();
    await waitFor(() => {
      expect(checkedBots(dialog)).toEqual(["Helper", "Second", "Third"]);
    });
    await closeDialog(user, "Docs");
    expect(await rowButton("Docs", "3 bots")).toBeInTheDocument();
  });

  it("removes a server only after confirming", async () => {
    engine.servers = [stored(1, "Docs", null), stored(2, "Tracker", [1])];
    const user = userEvent.setup();
    render(<Page />);
    const dialog = await openAccess(user, "Docs", "All bots");

    await askRemoval(user, "Docs");
    const question = within(dialog).getByRole("group", {
      name: "Remove Docs?",
    });
    const keep = within(question).getByRole("button", { name: "Keep" });
    expect(keep).toHaveFocus();
    await user.click(keep);
    const more = within(dialog).getByRole("button", { name: "More actions" });
    expect(more).toHaveFocus();

    // Escape declines as well, and leaves the dialog open.
    await askRemoval(user, "Docs");
    await user.keyboard("{Escape}");
    expect(
      within(dialog).queryByRole("button", { name: "Remove server" }),
    ).toBeNull();
    expect(await dialogOf("Docs")).toBe(dialog);
    expect(more).toHaveFocus();
    expect(changes()).toEqual([]);

    await askRemoval(user, "Docs");
    await user.click(
      within(dialog).getByRole("button", { name: "Remove server" }),
    );
    expect(await serverRow("Tracker")).toBeInTheDocument();
    expectNoDialog("Docs");
    expect(screen.queryByRole("group", { name: "Server Docs" })).toBeNull();
    expect(changes()).toEqual([{ op: "remove", id: stored(1, "", null).id }]);
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Add server" })).toHaveFocus();
    });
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

describe("MCP servers called by a node", () => {
  /** What to do before a command can be entered for a node without Shell. */
  const SHELL_REMEDY = "Enable Shell for this node in Settings → Nodes.";

  /** Opens the new-server form and names the server. */
  async function openForm(user: UserEvent, name: string) {
    await user.click(await screen.findByRole("button", { name: "Add server" }));
    const form = await screen.findByRole("dialog", { name: "Add MCP server" });
    await user.type(
      within(form).getByRole("textbox", { name: "Server name" }),
      name,
    );
    return form;
  }

  function connectFrom(form: HTMLElement) {
    return within(form).getByRole("combobox", { name: "Connect from" });
  }

  /** Opens the new-server form with Stdio chosen on `studio.local`. */
  async function openStdio(user: UserEvent, name: string) {
    const form = await openForm(user, name);
    await pickOption(user, connectFrom(form), "studio.local");
    await user.click(within(form).getByRole("button", { name: "Stdio" }));
    return form;
  }

  function commandField(form: HTMLElement) {
    return within(form).getByRole("textbox", { name: "Command" });
  }

  function argsField(form: HTMLElement) {
    return within(form).getByRole("textbox", { name: "Arguments" });
  }

  /** Whether the form asks for a command. */
  function asksCommand(form: HTMLElement) {
    return (
      within(form).queryByRole("textbox", { name: "Command" }) !== null ||
      within(form).queryByRole("textbox", { name: "Arguments" }) !== null
    );
  }

  function addButton(form: HTMLElement) {
    return within(form).getByRole("button", { name: "Add server" });
  }

  /** Stdio shows its two fields and asks nothing else first. */
  function expectOnlyCommand(form: HTMLElement) {
    expect(within(form).getAllByRole("textbox")).toEqual([
      within(form).getByRole("textbox", { name: "Server name" }),
      commandField(form),
      argsField(form),
    ]);
    expect(within(form).getAllByRole("combobox")).toEqual([connectFrom(form)]);
    expect(within(form).getAllByRole("group")).toEqual([
      within(form).getByRole("group", { name: "Connection type" }),
      within(form).getByRole("group", { name: "Access" }),
    ]);
  }

  it("adds a local HTTP server on the chosen node, in canonical spelling", async () => {
    const user = userEvent.setup();
    render(<Page nodes={[STUDIO]} botId={1} />);
    await screen.findByText("No MCP servers yet.");
    const form = await openForm(user, "Figma");
    expect(connectFrom(form).textContent).toBe("Engine");
    expect(
      within(form).queryByRole("group", { name: "Connection type" }),
    ).toBeNull();

    await pickOption(user, connectFrom(form), "studio.local");
    const url = within(form).getByRole("textbox", { name: "Endpoint URL" });
    expect(url).toHaveAttribute("placeholder", "http://127.0.0.1:3845/mcp");
    await user.type(url, "localhost:3845{Enter}");
    expect(within(form).getByRole("alert")).toHaveTextContent(
      "Start the URL with http:// or https://.",
    );
    expect(url).toHaveFocus();
    expect(changes()).toEqual([]);

    await user.clear(url);
    await user.type(url, "http://LOCALHOST:3845{Enter}");
    const row = await serverRow("Figma");
    expect(changes()).toEqual([
      {
        op: "add",
        name: "Figma",
        url: "http://localhost:3845/",
        node_id: 7,
        bot_ids: [1],
      },
    ]);
    expect(
      within(row).getByRole("button", {
        name: "Figma, studio.local · http://localhost:3845/, 1 bot",
      }),
    ).toBeInTheDocument();
  });

  it("asks for a command at once on Stdio and adds it with its arguments as typed", async () => {
    const user = userEvent.setup();
    render(<Page nodes={[STUDIO]} botId={1} />);
    await screen.findByText("No MCP servers yet.");
    const form = await openStdio(user, "Files");
    expectOnlyCommand(form);
    expect(commandField(form)).toBeEnabled();
    expect(argsField(form)).toBeEnabled();
    expect(within(form).queryByText(SHELL_REMEDY)).toBeNull();

    await user.type(commandField(form), " npx ");
    // Enter starts the next argument; it does not add the server.
    await user.type(
      argsField(form),
      "-y{Enter}@example/files{Enter}{Enter}/Users/me/My Files{Enter} two  spaces ",
    );
    expect(changes()).toEqual([]);
    await user.click(addButton(form));

    await serverRow("Files");
    const args = [
      "-y",
      "@example/files",
      "/Users/me/My Files",
      " two  spaces ",
    ];
    expect(changes()).toEqual([
      {
        op: "add",
        name: "Files",
        stdio: { command: "npx", args },
        node_id: 7,
        bot_ids: [1],
      },
    ]);
    expect(otherCalls()).toEqual([]);
    const dialog = await openAccess(user, "Files", "1 bot");
    expect(within(dialog).getByText("studio.local")).toBeInTheDocument();
    // Each argument's bounds stay visible.
    expect(
      within(dialog).getByText(
        'npx -y @example/files "/Users/me/My Files" " two  spaces "',
        { normalizer: (text) => text },
      ),
    ).toBeInTheDocument();
    expect(
      within(dialog).queryByRole("button", { name: "Sign-in" }),
    ).toBeNull();
  });

  it("adds a command without arguments as an empty list", async () => {
    const user = userEvent.setup();
    render(<Page nodes={[STUDIO]} />);
    await screen.findByText("No MCP servers yet.");
    const form = await openStdio(user, "Local");
    await user.type(commandField(form), "/opt/homebrew/bin/server{Enter}");
    await serverRow("Local");
    expect(changes()).toEqual([
      {
        op: "add",
        name: "Local",
        stdio: { command: "/opt/homebrew/bin/server", args: [] },
        node_id: 7,
        bot_ids: [],
      },
    ]);
  });

  it("refuses a bad command or argument before sending and keeps both after an engine refusal", async () => {
    const user = userEvent.setup();
    render(<Page nodes={[STUDIO]} />);
    await screen.findByText("No MCP servers yet.");
    const form = await openStdio(user, "Files");
    const command = commandField(form);
    const args = argsField(form);
    for (const bad of ["", "npx -y", "./server"]) {
      await user.clear(command);
      if (bad !== "") await user.type(command, bad);
      await user.click(addButton(form));
      expect(within(form).getByRole("alert")).toBeInTheDocument();
      expect(command).toHaveAttribute("aria-invalid", "true");
      expect(command).toHaveFocus();
    }

    await user.clear(command);
    await user.type(command, "npx");
    await user.click(args);
    await user.paste("-y\n\u202efiles");
    await user.click(addButton(form));
    expect(within(form).getByRole("alert")).toBeInTheDocument();
    expect(args).toHaveAttribute("aria-invalid", "true");
    expect(args).toHaveFocus();
    expect(changes()).toEqual([]);

    await user.clear(args);
    await user.type(args, "-y{Enter}files");
    engine.refuse = { status: 400, error: "invalid" };
    await user.click(addButton(form));
    expect(await within(form).findByRole("alert")).toBeInTheDocument();
    expect(command).toHaveValue("npx");
    expect(args).toHaveValue("-y\nfiles");
  });

  it.each([
    {
      why: "not allowed",
      node: { ...STUDIO, scopes: MCP, effective: MCP },
    },
    { why: "not offered", node: { ...STUDIO, effective: MCP } },
  ])("blocks Stdio, but not HTTP, while Shell is $why", async ({ node }) => {
    const user = userEvent.setup();
    render(<Page nodes={[node]} />);
    await screen.findByText("No MCP servers yet.");
    const form = await openStdio(user, "Web");
    expectOnlyCommand(form);
    expect(commandField(form)).toBeDisabled();
    expect(argsField(form)).toBeDisabled();
    expect(addButton(form)).toBeDisabled();
    expect(within(form).getByText(SHELL_REMEDY)).toBeInTheDocument();
    await user.type(
      within(form).getByRole("textbox", { name: "Server name" }),
      "{Enter}",
    );
    expect(changes()).toEqual([]);

    await user.click(within(form).getByRole("button", { name: "HTTP" }));
    expect(within(form).queryByText(SHELL_REMEDY)).toBeNull();
    await user.type(
      within(form).getByRole("textbox", { name: "Endpoint URL" }),
      "http://127.0.0.1:3845/mcp",
    );
    await user.click(addButton(form));
    const row = await serverRow("Web");
    expect(within(row).queryByText(/Shell/u)).toBeNull();
    expect(within(row).getByRole("button")).not.toHaveAccessibleName(/Shell/u);
    expect(changes()).toEqual([
      {
        op: "add",
        name: "Web",
        url: "http://127.0.0.1:3845/mcp",
        node_id: 7,
        bot_ids: [],
      },
    ]);
    expect(otherCalls()).toEqual([]);
  });

  it("holds a typed command back while the node has lost Shell", async () => {
    const user = userEvent.setup();
    const { rerender } = render(<Page nodes={[STUDIO]} />);
    await screen.findByText("No MCP servers yet.");
    const form = await openStdio(user, "Files");
    await user.type(commandField(form), "npx");
    await user.type(argsField(form), "files");

    rerender(<Page nodes={[{ ...STUDIO, scopes: MCP, effective: MCP }]} />);
    expectOnlyCommand(form);
    expect(commandField(form)).toBeDisabled();
    expect(argsField(form)).toBeDisabled();
    expect(addButton(form)).toBeDisabled();
    expect(within(form).getByText(SHELL_REMEDY)).toBeInTheDocument();
    await user.type(
      within(form).getByRole("textbox", { name: "Server name" }),
      "{Enter}",
    );
    expect(changes()).toEqual([]);

    // Shell again: what was typed is still there, sent only when asked to.
    rerender(<Page nodes={[STUDIO]} />);
    expect(within(form).queryByText(SHELL_REMEDY)).toBeNull();
    expect(commandField(form)).toBeEnabled();
    expect(commandField(form)).toHaveValue("npx");
    expect(argsField(form)).toBeEnabled();
    expect(argsField(form)).toHaveValue("files");
    expect(changes()).toEqual([]);
    await user.click(addButton(form));
    await serverRow("Files");
    expect(changes()).toEqual([
      {
        op: "add",
        name: "Files",
        stdio: { command: "npx", args: ["files"] },
        node_id: 7,
        bot_ids: [],
      },
    ]);
    expect(otherCalls()).toEqual([]);
  });

  it("never sends a command typed for a node when the engine connects", async () => {
    const user = userEvent.setup();
    render(<Page nodes={[STUDIO]} />);
    await screen.findByText("No MCP servers yet.");
    const form = await openStdio(user, "Docs");
    await user.type(commandField(form), "npx");
    await user.type(argsField(form), "files");

    await pickOption(user, connectFrom(form), "Engine");
    expect(asksCommand(form)).toBe(false);
    await user.click(addButton(form));
    expect(within(form).getByRole("alert")).toBeInTheDocument();
    expect(changes()).toEqual([]);

    await user.type(
      within(form).getByRole("textbox", { name: "Endpoint URL" }),
      "https://mcp.example.com/mcp{Enter}",
    );
    await serverRow("Docs");
    expect(changes()).toEqual([
      {
        op: "add",
        name: "Docs",
        url: "https://mcp.example.com/mcp",
        bot_ids: [],
      },
    ]);
  });

  it("does not carry a command over to another node", async () => {
    const user = userEvent.setup();
    render(
      <Page nodes={[STUDIO, { ...STUDIO, id: 8, hostname: "mini.local" }]} />,
    );
    await screen.findByText("No MCP servers yet.");
    const form = await openStdio(user, "Files");
    await user.type(commandField(form), "npx");
    await user.type(argsField(form), "files");

    await pickOption(user, connectFrom(form), "mini.local");
    // The new node may start on HTTP or Stdio; either way nothing is kept.
    await user.click(within(form).getByRole("button", { name: "Stdio" }));
    expect(commandField(form)).toHaveValue("");
    expect(argsField(form)).toHaveValue("");
    await user.type(commandField(form), "uvx{Enter}");
    await serverRow("Files");
    expect(changes()).toEqual([
      {
        op: "add",
        name: "Files",
        stdio: { command: "uvx", args: [] },
        node_id: 8,
        bot_ids: [],
      },
    ]);
  });

  it("sends only what the shown connection type asks for", async () => {
    const user = userEvent.setup();
    render(<Page nodes={[STUDIO]} />);
    await screen.findByText("No MCP servers yet.");

    // A command typed first, then HTTP.
    let form = await openStdio(user, "Web");
    await user.type(commandField(form), "npx");
    await user.click(within(form).getByRole("button", { name: "HTTP" }));
    await user.type(
      within(form).getByRole("textbox", { name: "Endpoint URL" }),
      "http://127.0.0.1:3845/mcp{Enter}",
    );
    await serverRow("Web");

    // An endpoint typed first, then a command.
    form = await openForm(user, "Command");
    await pickOption(user, connectFrom(form), "studio.local");
    await user.type(
      within(form).getByRole("textbox", { name: "Endpoint URL" }),
      "http://127.0.0.1:3845/mcp",
    );
    await user.click(within(form).getByRole("button", { name: "Stdio" }));
    await user.type(commandField(form), "uvx{Enter}");
    await serverRow("Command");

    const rest = { op: "add", node_id: 7, bot_ids: [] };
    expect(changes()).toEqual([
      { ...rest, name: "Web", url: "http://127.0.0.1:3845/mcp" },
      { ...rest, name: "Command", stdio: { command: "uvx", args: [] } },
    ]);
  });

  it("says when a saved command cannot run without Shell", async () => {
    engine.servers = [
      direct(1, "Files", "npx", ["files"]),
      { ...stored(2, "Alias", []), url: "stdio://files", node_id: 7 },
    ];
    const user = userEvent.setup();
    const { rerender } = render(<Page nodes={[STUDIO]} />);
    const files = await serverRow("Files");
    const alias = await serverRow("Alias");
    expect(
      within(files).getByRole("button", {
        name: "Files, studio.local · npx files, No bots",
      }),
    ).toBeInTheDocument();
    expect(
      within(alias).getByRole("button", {
        name: "Alias, studio.local · stdio://files, No bots",
      }),
    ).toBeInTheDocument();
    expect(within(files).queryByText(/Shell/u)).toBeNull();

    rerender(<Page nodes={[{ ...STUDIO, scopes: MCP, effective: MCP }]} />);
    expect(
      within(files).getByText(
        "Shell is not allowed on this node. Allow it in Nodes.",
      ),
    ).toBeInTheDocument();
    expect(within(alias).queryByText(/Shell/u)).toBeNull();

    rerender(<Page nodes={[{ ...STUDIO, effective: MCP }]} />);
    expect(
      within(files).getByText(
        "This node does not offer Shell. Check its CROFFLE_NODE_SCOPES.",
      ),
    ).toBeInTheDocument();
    expect(within(alias).queryByText(/Shell/u)).toBeNull();

    // The row's button and the dialog have the command and what is wrong.
    const dialog = await openAccess(
      user,
      "Files",
      "npx files, No bots, This node does not offer Shell\\.",
    );
    expect(within(dialog).getByText("npx files")).toBeInTheDocument();
    expect(
      within(dialog).getByText(/^This node does not offer Shell\./u),
    ).toBeInTheDocument();
  });

  it("lists the nodes that cannot connect now with the reason", async () => {
    const user = userEvent.setup();
    render(
      <Page
        nodes={[
          { ...STUDIO, id: 2, name: "Laptop", online: false, effective: 0 },
          { ...STUDIO, id: 3, name: "Desk", scopes: SHELL, effective: SHELL },
          { ...STUDIO, id: 4, name: "Server", effective: SHELL },
          { ...STUDIO, id: 5, name: "New", scopes: 0, effective: 0 },
        ]}
      />,
    );
    await screen.findByText("No MCP servers yet.");
    const form = await openForm(user, "Figma");
    const options = await openOptions(user, connectFrom(form));
    expect(
      options.map((option) => [
        option.textContent,
        option.getAttribute("aria-disabled") === "true",
      ]),
    ).toEqual([
      ["Engine", false],
      ["Laptop · offline", true],
      ["Desk · MCP not allowed", true],
      ["Server · MCP not offered", true],
      ["New · not approved", true],
    ]);
    // Escape closes only the list, not the form under it.
    await user.keyboard("{Escape}");
    expect(connectFrom(form)).toBeInTheDocument();
  });

  it("does not add a server for a node that went away while the form was open", async () => {
    const user = userEvent.setup();
    const { rerender } = render(<Page nodes={[STUDIO]} />);
    await screen.findByText("No MCP servers yet.");
    const form = await openForm(user, "Figma");
    await pickOption(user, connectFrom(form), "studio.local");
    await user.type(
      within(form).getByRole("textbox", { name: "Endpoint URL" }),
      "http://127.0.0.1:3845/mcp",
    );
    const add = within(form).getByRole("button", { name: "Add server" });

    rerender(<Page nodes={[{ ...STUDIO, online: false, effective: 0 }]} />);
    expect(within(form).getByRole("alert")).toHaveTextContent("Node offline.");
    await user.click(add);
    expect(connectFrom(form)).toHaveFocus();

    rerender(<Page nodes={[]} />);
    expect(within(form).getByRole("alert")).toHaveTextContent(
      "Node not found.",
    );
    await user.click(add);
    expect(changes()).toEqual([]);

    // Back again, the form still holds what was typed.
    rerender(<Page nodes={[STUDIO]} />);
    engine.refuse = { status: 403, error: "forbidden" };
    await user.click(add);
    expect(await within(form).findByRole("alert")).toHaveTextContent(
      "MCP is not allowed on this node.",
    );
    await user.click(add);
    expect(await serverRow("Figma")).toBeInTheDocument();
  });

  it("shows who calls each server, and offers no sign-in for a node's", async () => {
    engine.servers = [
      stored(1, "Docs", [1]),
      { ...stored(2, "Figma", [1]), node_id: 7 },
    ];
    // Even a sign-in the engine should not have is not shown.
    engine.signIns.set(engine.servers[1]?.id ?? "", {
      status: "reconnect",
      pending: false,
      outcome: null,
    });
    const user = userEvent.setup();
    const { rerender } = render(<Page nodes={[STUDIO]} />);
    const docs = await openAccess(user, "Docs", "1 bot");
    expect(within(docs).getByText("Engine")).toBeInTheDocument();
    expect(
      within(docs).getByRole("button", { name: "Sign-in" }),
    ).toBeInTheDocument();
    await closeDialog(user, "Docs");
    let dialog = await openAccess(user, "Figma", "1 bot");
    expect(within(dialog).getByText("studio.local")).toBeInTheDocument();
    expect(
      within(dialog).queryByRole("button", { name: "Sign-in" }),
    ).toBeNull();
    await closeDialog(user, "Figma");

    const figma = await serverRow("Figma");
    const summary = within(figma).getByRole("button");
    expect(summary).toHaveAccessibleName(
      "Figma, studio.local · https://figma.example.com/mcp, 1 bot",
    );

    rerender(<Page nodes={[{ ...STUDIO, online: false, effective: 0 }]} />);
    expect(summary).toHaveAccessibleName(/^Figma, studio\.local · /u);
    expect(within(figma).getByText(/^Node offline\./u)).toBeInTheDocument();

    // What the nodes said last no longer holds without the engine.
    rerender(
      <Page
        nodes={[{ ...STUDIO, online: false, effective: 0 }]}
        online={false}
      />,
    );
    expect(within(figma).queryByText(/^Node offline\./u)).toBeNull();

    rerender(<Page nodes={[]} />);
    expect(summary).toHaveAccessibleName(/^Figma, Missing node · /u);
    expect(within(figma).getByText(/^Node not found\./u)).toBeInTheDocument();
    expect(within(figma).queryByText(/Sign-in expired/u)).toBeNull();

    // Its access still changes, and it can still be removed.
    dialog = await openAccess(user, "Figma", "1 bot");
    await user.click(within(dialog).getByRole("checkbox", { name: "Second" }));
    await waitFor(() => {
      expect(engine.servers[1]?.bot_ids).toEqual([1, 2]);
    });
    await waitFor(() => {
      expect(within(dialog).getByRole("status")).toHaveTextContent("Saved.");
    });
    await user.click(
      within(dialog).getByRole("button", { name: "More actions" }),
    );
    expect(
      within(dialog).getByRole("menuitem", { name: "Remove Figma" }),
    ).toBeEnabled();
  });
});

describe("editing an MCP server", () => {
  const DOCS_URL = "https://docs.example.com/mcp";
  const WARNING = /^Saving this ends the server’s sign-in\./u;

  function idOf(index: number) {
    return engine.servers[index]?.id ?? "";
  }

  /** Opens the "Edit" section of a server. */
  async function openEdit(user: UserEvent, name: string) {
    await user.click(await rowButton(name));
    const dialog = await dialogOf(name);
    await user.click(within(dialog).getByRole("button", { name: "Edit" }));
    return within(dialog);
  }

  type Dialog = Awaited<ReturnType<typeof openEdit>>;

  function field(dialog: Dialog, name: string) {
    return dialog.getByRole("textbox", { name });
  }

  function saveButton(dialog: Dialog) {
    return dialog.getByRole("button", { name: "Save" });
  }

  async function retype(user: UserEvent, input: HTMLElement, text: string) {
    await user.clear(input);
    await user.type(input, text);
  }

  /** What was saved closes its dialog. */
  async function closed() {
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
  }

  it("renames a server at its unchanged address and keeps its sign-in", async () => {
    engine.servers = [stored(1, "Docs", [1]), stored(2, "Tracker", [])];
    engine.signIns.set(idOf(0), {
      status: "connected",
      pending: false,
      outcome: null,
    });
    const user = userEvent.setup();
    render(<Page />);
    await rowButton("Docs", "Signed in");
    const dialog = await openEdit(user, "Docs");
    const name = field(dialog, "Server name");
    expect(name).toHaveValue("Docs");
    expect(field(dialog, "Endpoint URL")).toHaveValue(DOCS_URL);
    expect(saveButton(dialog)).toBeDisabled();

    await retype(user, name, "TRACKER");
    await user.click(saveButton(dialog));
    expect(dialog.getByRole("alert")).toHaveTextContent(
      "Another server already has this name.",
    );
    expect(name).toHaveFocus();
    expect(changes()).toEqual([]);

    // Its own name is no conflict.
    await retype(user, name, " DOCS ");
    // As Enter does in a browser, for a button outside the form.
    const { form } = name as HTMLInputElement;
    expect(saveButton(dialog)).toHaveAttribute("form", form?.id);
    act(() => {
      form?.requestSubmit();
    });
    await closed();
    expect(changes()).toEqual([
      { op: "update", id: idOf(0), name: "DOCS", url: DOCS_URL },
    ]);
    expect(engine.servers[0]?.bot_ids).toEqual([1]);
    const row = await rowButton("DOCS", "Signed in");
    expect(row).toHaveFocus();
  });

  it("asks before an edit that was not saved goes", async () => {
    engine.servers = [stored(1, "Docs", [1])];
    const user = userEvent.setup();
    render(<Page />);
    const dialog = await openEdit(user, "Docs");
    const name = field(dialog, "Server name");
    await user.type(name, "2");
    await user.keyboard("{Escape}");
    await user.click(
      await screen.findByRole("button", { name: "Keep editing" }),
    );
    expect(name).toHaveValue("Docs2");
    // Nothing is lost anymore.
    await user.type(name, "{Backspace}");
    await closeDialog(user, "Docs");
    expect(changes()).toEqual([]);
  });

  it("says that another address ends the sign-in, then shows it ended", async () => {
    engine.servers = [stored(1, "Docs", [1])];
    engine.signIns.set(idOf(0), {
      status: "connected",
      pending: false,
      outcome: null,
    });
    const user = userEvent.setup();
    render(<Page />);
    await rowButton("Docs", "Signed in");
    const dialog = await openEdit(user, "Docs");
    const url = field(dialog, "Endpoint URL");
    await user.type(url, "/v2");
    expect(dialog.getByText(WARNING)).toBeInTheDocument();
    await retype(user, url, DOCS_URL);
    expect(dialog.queryByText(WARNING)).toBeNull();
    expect(saveButton(dialog)).toBeDisabled();

    await retype(user, url, `${DOCS_URL}?key=x`);
    await user.click(saveButton(dialog));
    expect(dialog.getByRole("alert")).toHaveTextContent(
      /^Leave out the query/u,
    );
    expect(changes()).toEqual([]);

    await retype(user, url, `${DOCS_URL}/v2`);
    await user.click(saveButton(dialog));
    await closed();
    expect(changes()).toEqual([
      { op: "update", id: idOf(0), name: "Docs", url: `${DOCS_URL}/v2` },
    ]);
    const again = within(await openSignIn(user, "Docs"));
    expect(
      await again.findByRole("button", { name: "Start sign-in" }),
    ).toBeInTheDocument();
  });

  it("warns of a sign-in that runs, and drops its link once the server moved", async () => {
    openSecurely("https://engine.example.com");
    engine.servers = [stored(1, "Docs", [1])];
    const user = userEvent.setup();
    render(<Page />);
    const opened = within(await openSignIn(user, "Docs"));
    await user.click(
      await opened.findByRole("button", { name: "Start sign-in" }),
    );
    await opened.findByRole("link", { name: `Continue to ${PROVIDER}` });
    await user.click(opened.getByRole("button", { name: "Edit" }));
    expect(opened.queryByText(WARNING)).toBeNull();
    await user.type(field(opened, "Endpoint URL"), "/v2");
    expect(opened.getByText(WARNING)).toBeInTheDocument();
    await user.click(saveButton(opened));
    await closed();
    const again = within(await openSignIn(user, "Docs"));
    expect(again.queryByRole("link")).toBeNull();
    expect(
      await again.findByRole("button", { name: "Start sign-in" }),
    ).toBeEnabled();
  });

  it("moves a server from the engine to a command on a node", async () => {
    engine.servers = [stored(1, "Docs", [1])];
    const user = userEvent.setup();
    render(<Page nodes={[STUDIO]} />);
    const dialog = await openEdit(user, "Docs");
    await pickOption(
      user,
      dialog.getByRole("combobox", { name: "Connect from" }),
      "studio.local",
    );
    await user.click(dialog.getByRole("button", { name: "Stdio" }));
    await user.click(saveButton(dialog));
    expect(dialog.getByRole("alert")).toHaveTextContent(
      "Enter the program to run.",
    );
    await user.type(field(dialog, "Command"), "npx");
    await user.type(field(dialog, "Arguments"), "-y{Enter}docs");
    await user.click(saveButton(dialog));
    await closed();
    expect(changes()).toEqual([
      {
        op: "update",
        id: idOf(0),
        name: "Docs",
        stdio: { command: "npx", args: ["-y", "docs"] },
        node_id: 7,
      },
    ]);
    // Only the engine signs in.
    const again = await openEdit(user, "Docs");
    expect(again.queryByRole("button", { name: "Sign-in" })).toBeNull();
  });

  it.each([
    ["is offline", [{ ...STUDIO, online: false, effective: 0 }]],
    ["was revoked", []],
    ["lost MCP and Shell", [{ ...STUDIO, scopes: 0, effective: 0 }]],
  ])(
    "renames a server whose node %s, but does not move it",
    async (_, nodes) => {
      // An empty argument has no line of its own to type.
      engine.servers = [direct(1, "Files", "npx", ["-y", "my files", ""])];
      const user = userEvent.setup();
      render(<Page nodes={nodes} />);
      const dialog = await openEdit(user, "Files");
      expect(dialog.queryByRole("alert")).toBeNull();
      await retype(user, field(dialog, "Server name"), "Papers");
      await user.click(saveButton(dialog));
      await closed();
      const renamed = {
        op: "update",
        id: idOf(0),
        name: "Papers",
        stdio: { command: "npx", args: ["-y", "my files", ""] },
        node_id: 7,
      };
      expect(changes()).toEqual([renamed]);

      const again = await openEdit(user, "Papers");
      await retype(user, field(again, "Command"), "uvx");
      await user.click(saveButton(again));
      expect(again.getByRole("alert")).toHaveTextContent(/node/iu);
      expect(changes()).toEqual([renamed]);
    },
  );

  it("renames a server set up on its node and refuses another such address", async () => {
    engine.servers = [
      { ...stored(1, "Notes", []), url: "stdio://notes", node_id: 7 },
    ];
    const user = userEvent.setup();
    render(<Page nodes={[STUDIO]} />);
    const dialog = await openEdit(user, "Notes");
    await retype(user, field(dialog, "Server name"), "Diary");
    await user.click(saveButton(dialog));
    await closed();
    const renamed = {
      op: "update",
      id: idOf(0),
      name: "Diary",
      url: "stdio://notes",
      node_id: 7,
    };
    expect(changes()).toEqual([renamed]);

    const again = await openEdit(user, "Diary");
    await user.type(field(again, "Endpoint URL"), "2");
    await user.click(saveButton(again));
    expect(again.getByRole("alert")).toHaveTextContent(
      "Start the URL with http:// or https://.",
    );
    expect(changes()).toEqual([renamed]);
  });

  it("goes back to the node that calls it, also while that is offline", async () => {
    engine.servers = [direct(1, "Files", "npx", ["files"])];
    const user = userEvent.setup();
    render(<Page nodes={[{ ...STUDIO, online: false, effective: 0 }]} />);
    const dialog = await openEdit(user, "Files");
    const from = dialog.getByRole("combobox", { name: "Connect from" });
    await pickOption(user, from, "Engine");
    expect(saveButton(dialog)).toBeEnabled();
    await pickOption(user, from, "studio.local · offline");
    expect(field(dialog, "Command")).toHaveValue("npx");
    expect(field(dialog, "Arguments")).toHaveValue("files");
    expect(saveButton(dialog)).toBeDisabled();
  });

  it.each([
    [400, "invalid", /CROFFLE_MCP_ENDPOINTS/u],
    [403, "forbidden", /can no longer change MCP servers/u],
    [409, "conflict", "Another server already has this name."],
    [503, "unavailable", "Could not save the server. Try again."],
  ])("keeps what was typed after a %i", async (status, error, text) => {
    engine.servers = [stored(1, "Docs", [1])];
    const user = userEvent.setup();
    render(<Page />);
    const dialog = await openEdit(user, "Docs");
    await retype(user, field(dialog, "Server name"), "Manual");
    await user.type(field(dialog, "Endpoint URL"), "/v2");
    engine.refuse = { status, error };
    await user.click(saveButton(dialog));
    expect(await dialog.findByRole("alert")).toHaveTextContent(text);
    expect(field(dialog, "Server name")).toHaveValue("Manual");
    expect(field(dialog, "Endpoint URL")).toHaveValue(`${DOCS_URL}/v2`);

    // Another look at the bots does not lose it either.
    await user.click(dialog.getByRole("button", { name: "Bot access" }));
    await user.click(dialog.getByRole("button", { name: "Edit" }));
    await user.click(saveButton(dialog));
    await closed();
    expect(changes()).toHaveLength(2);
    expect(engine.servers[0]).toMatchObject({
      name: "Manual",
      url: `${DOCS_URL}/v2`,
    });
  });

  it("explains a node's missing scope", async () => {
    engine.servers = [direct(1, "Files", "npx", [])];
    const user = userEvent.setup();
    render(<Page nodes={[STUDIO]} />);
    const dialog = await openEdit(user, "Files");
    await user.type(field(dialog, "Command"), "2");
    engine.refuse = { status: 403, error: "forbidden" };
    await user.click(saveButton(dialog));
    expect(await dialog.findByRole("alert")).toHaveTextContent(
      /needs both MCP and Shell/u,
    );
  });

  it("sends an access choice made during a save after it", async () => {
    engine.servers = [stored(1, "Docs", [1])];
    const user = userEvent.setup();
    render(<Page />);
    const dialog = await openEdit(user, "Docs");
    const answer = held();
    engine.hold = answer.promise;
    await retype(user, field(dialog, "Server name"), "Manual");
    await user.click(saveButton(dialog));
    expect(dialog.getByText("Saving…")).toBeInTheDocument();
    await user.click(dialog.getByRole("button", { name: "Bot access" }));
    await user.click(dialog.getByRole("checkbox", { name: "Second" }));
    expect(changes()).toHaveLength(1);
    answer.release();
    await waitFor(() => {
      expect(engine.servers[0]).toMatchObject({
        name: "Manual",
        bot_ids: [1, 2],
      });
    });
    expect(changes().map((change) => change?.["op"])).toEqual([
      "update",
      "assign",
    ]);
    // Going on in another section, the user keeps the dialog.
    expect(await dialogOf("Manual")).toBeInTheDocument();
  });

  it("shows another device's change except in what was typed here", async () => {
    engine.servers = [stored(1, "Docs", [1])];
    const user = userEvent.setup();
    const { rerender } = render(<Page />);
    const dialog = await openEdit(user, "Docs");
    const change = (name: string, url: string, revision: bigint) => {
      engine.servers = [{ ...stored(1, name, [1]), url }];
      rerender(<Page revision={revision} />);
    };
    change("Manual", `${DOCS_URL}/v2`, 1n);
    await waitFor(() => {
      expect(field(dialog, "Server name")).toHaveValue("Manual");
    });
    expect(field(dialog, "Endpoint URL")).toHaveValue(`${DOCS_URL}/v2`);

    await retype(user, field(dialog, "Server name"), "Mine");
    change("Theirs", `${DOCS_URL}/v3`, 2n);
    await waitFor(() => {
      expect(field(dialog, "Endpoint URL")).toHaveValue(`${DOCS_URL}/v3`);
    });
    expect(field(dialog, "Server name")).toHaveValue("Mine");
    await user.click(saveButton(dialog));
    await closed();
    // A rename never brings the older address back.
    expect(changes()).toEqual([
      { op: "update", id: idOf(0), name: "Mine", url: `${DOCS_URL}/v3` },
    ]);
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
    expect(api.clientIdProblemKey("public-client.example")).toBeNull();
    expect(api.clientIdProblemKey("client\tid")).not.toBeNull();
    expect(api.clientIdProblemKey("클라이언트")).not.toBeNull();
    expect(api.scopeText("  read   write\n")).toBe("read write");
    expect(api.scopeText("")).toBe("");
    expect(api.scopeText('read "write"')).toBeNull();
    expect(api.scopeText("read\\write")).toBeNull();
  });
});

/** Opens a server's sign-in; `state` is what its row says of one, if any. */
async function openSignIn(user: UserEvent, name: string, state = "") {
  await user.click(await rowButton(name, state));
  const dialog = await dialogOf(name);
  const section = within(dialog).getByRole("button", { name: "Sign-in" });
  await user.click(section);
  expect(section).toHaveAttribute("aria-pressed", "true");
  return dialog;
}

/** Shows the client ID, the scopes, and the callback URL in `dialog`. */
async function openAdvanced(user: UserEvent, dialog: HTMLElement) {
  await user.click(
    await within(dialog).findByRole("button", { name: "Advanced" }),
  );
}

describe("MCP server sign-in in the app", () => {
  /** The app's side of the page: it starts every sign-in it is asked for. */
  const native = vi.fn<(command: string, args?: unknown) => Promise<unknown>>();

  /** The engine started a sign-in that the app asked for. */
  function started() {
    const serverId = engine.servers[0]?.id ?? "";
    engine.signIns.set(serverId, {
      ...signInOf(serverId),
      pending: true,
      outcome: null,
    });
  }

  beforeEach(() => {
    native.mockReset().mockImplementation((command) => {
      if (command === "mcp_sign_in") started();
      return Promise.resolve(null);
    });
    document.documentElement.dataset["croffleMcp"] = "true";
    vi.stubGlobal("isTauri", true);
    mockIPC(native);
  });

  afterEach(() => {
    vi.useRealTimers();
    clearMocks();
    delete document.documentElement.dataset["croffleMcp"];
  });

  it("signs in through the system's browser without a link or a second start, also over plain HTTP", async () => {
    openOverHttp();
    vi.useFakeTimers({ shouldAdvanceTime: true });
    engine.servers = [stored(1, "Docs", [1])];
    engine.redirect = null;
    const serverId = engine.servers[0]?.id ?? "";
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    render(<Page />);
    let dialog = await openSignIn(user, "Docs");
    await openAdvanced(user, dialog);
    expect(
      within(dialog).getByText(
        "http://127.0.0.1:<port>/api/mcp/oauth/callback",
      ),
    ).toBeInTheDocument();
    expect(within(dialog).getByRole("note")).toHaveTextContent(
      "HTTP sends credentials unencrypted.",
    );
    expect(native).not.toHaveBeenCalled();

    await user.type(
      within(dialog).getByRole("textbox", { name: "Client ID (optional)" }),
      " public-client ",
    );
    await user.type(
      within(dialog).getByRole("textbox", { name: "Scopes (optional)" }),
      "read  write{Enter}",
    );
    expect(
      await within(dialog).findByText(
        "Finish signing in in your web browser. Keep this app open.",
      ),
    ).toBeInTheDocument();
    expect(within(dialog).queryByRole("link")).toBeNull();
    expect(native.mock.calls).toEqual([
      [
        "mcp_sign_in",
        {
          request: {
            id: serverId,
            client_id: "public-client",
            scope: "read write",
          },
        },
      ],
    ]);
    // The app alone starts it on the engine.
    expect(signInCalls()).toEqual([]);

    // It goes on while the dialog is closed.
    await closeDialog(user, "Docs");
    dialog = await openSignIn(user, "Docs", "Signing in…");

    finish(serverId, true);
    await act(async () => {
      changed(KEY, [RpcMethod.MCP_OAUTH_GET]);
      await Promise.resolve();
    });
    expect(await within(dialog).findByText("Signed in.")).toBeInTheDocument();
    await closeDialog(user, "Docs");
    expect(await rowButton("Docs", "Signed in")).toBeInTheDocument();
  });

  it("starts a running sign-in again and cancels it on the engine and in the app", async () => {
    engine.servers = [stored(1, "Docs", [1])];
    const serverId = engine.servers[0]?.id ?? "";
    const user = userEvent.setup();
    render(<Page />);
    const dialog = await openSignIn(user, "Docs");
    await user.click(
      await within(dialog).findByRole("button", { name: "Start sign-in" }),
    );
    await user.click(
      await within(dialog).findByRole("button", { name: "Start again" }),
    );
    await user.click(
      within(dialog).getByRole("button", { name: "Start sign-in" }),
    );
    const start = ["mcp_sign_in", { request: { id: serverId } }];
    await waitFor(() => {
      expect(native.mock.calls).toEqual([start, start]);
    });

    await waitFor(() => {
      expect(
        within(dialog).getByRole("button", { name: "Cancel sign-in" }),
      ).toBeEnabled();
    });
    await user.click(
      within(dialog).getByRole("button", { name: "Cancel sign-in" }),
    );
    expect(
      await within(dialog).findByRole("button", { name: "Start sign-in" }),
    ).toBeVisible();
    expect(signInCalls()).toEqual([{ op: "cancel", id: serverId }]);
    expect(native.mock.calls.slice(2)).toEqual([
      ["cancel_mcp_sign_in", { id: serverId }],
    ]);
  });

  it("ends a sign-in whose page did not open and offers it again", async () => {
    engine.servers = [stored(1, "Docs", [1])];
    const serverId = engine.servers[0]?.id ?? "";
    const user = userEvent.setup();
    render(<Page />);
    const dialog = await openSignIn(user, "Docs");
    const start = await within(dialog).findByRole("button", {
      name: "Start sign-in",
    });
    started();
    native.mockRejectedValueOnce("open_failed");
    await user.click(start);
    expect(
      await within(dialog).findByText(
        "This app could not open your web browser. Try again.",
      ),
    ).toBeInTheDocument();
    expect(signInCalls()).toEqual([{ op: "cancel", id: serverId }]);

    await user.click(
      within(dialog).getByRole("button", { name: "Start sign-in" }),
    );
    expect(
      await within(dialog).findByRole("button", { name: "Cancel sign-in" }),
    ).toBeInTheDocument();
    expect(within(dialog).queryByText(/could not open/u)).toBeNull();
  });

  it("explains the engine's refusal of a start and cancels nothing", async () => {
    openSecurely("https://engine.example.com");
    engine.servers = [stored(1, "Docs", [1])];
    const user = userEvent.setup();
    render(<Page />);
    const dialog = await openSignIn(user, "Docs");
    native.mockRejectedValueOnce("unavailable");
    await user.click(
      await within(dialog).findByRole("button", { name: "Start sign-in" }),
    );
    // Over HTTPS there is nothing to warn about.
    expect(within(dialog).queryByRole("note")).toBeNull();
    expect(
      await within(dialog).findByText(/Could not reach the server's sign-in/u),
    ).toBeInTheDocument();
    expect(
      within(dialog).getByRole("button", { name: "Start sign-in" }),
    ).toBeEnabled();
    expect(signInCalls()).toEqual([]);
  });

  it("stops the app's wait for a removed or disconnected server, but not after a refusal", async () => {
    engine.servers = [stored(1, "Docs", [1])];
    const id = engine.servers[0]?.id ?? "";
    const stop = ["cancel_mcp_sign_in", { id }];
    engine.refuse = { status: 503, error: "unavailable" };
    await expect(api.disconnectSignIn(KEY, id)).rejects.toMatchObject({
      code: "unavailable",
    });
    expect(native).not.toHaveBeenCalled();
    await api.disconnectSignIn(KEY, id);
    expect(native.mock.calls).toEqual([stop]);
    await api.removeServer(KEY, id);
    expect(native.mock.calls).toEqual([stop, stop]);
  });

  it("stops the app's wait when a server moves, not when it is renamed", async () => {
    engine.servers = [stored(1, "Docs", [1])];
    const id = engine.servers[0]?.id ?? "";
    const url = "https://docs.example.com/mcp";
    const [docs] = await api.getServers(KEY);
    if (docs === undefined) throw new Error("no server");
    await api.updateServer(KEY, docs, "Manual", url, undefined);
    engine.refuse = { status: 400, error: "invalid" };
    await expect(
      api.updateServer(KEY, docs, "Manual", `${url}/v2`, undefined),
    ).rejects.toMatchObject({ code: "invalid" });
    expect(native).not.toHaveBeenCalled();
    await api.updateServer(KEY, docs, "Manual", `${url}/v2`, undefined);
    expect(native.mock.calls).toEqual([["cancel_mcp_sign_in", { id }]]);
  });

  it("passes on known codes only", async () => {
    native.mockRejectedValueOnce("conflict");
    await expect(startNativeMcp({ id: "x" })).rejects.toMatchObject({
      code: "conflict",
      status: 409,
    });
    native.mockRejectedValueOnce(AUTH_URL);
    await expect(startNativeMcp({ id: "x" })).rejects.toMatchObject({
      code: "unknown",
      status: 0,
    });
  });
});

describe("MCP server sign-in", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("signs in with a client ID and scopes through a new-tab link and shows the result", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    engine.servers = [stored(1, "Docs", [1, 2])];
    const serverId = engine.servers[0]?.id ?? "";
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    render(<Page />);
    // Without a sign-in the row says nothing of one.
    expect(await rowButton("Docs")).toHaveAccessibleName(
      "Docs, Engine · https://docs.example.com/mcp, 2 bots",
    );
    let dialog = await openSignIn(user, "Docs");

    await openAdvanced(user, dialog);
    expect(within(dialog).getByText(CALLBACK)).toBeInTheDocument();
    expect(
      within(dialog).queryByRole("button", { name: "Disconnect" }),
    ).toBeNull();

    await user.type(
      within(dialog).getByRole("textbox", { name: "Client ID (optional)" }),
      " public-client ",
    );
    await user.type(
      within(dialog).getByRole("textbox", { name: "Scopes (optional)" }),
      "tools:read  tools:call{Enter}",
    );

    const link = await within(dialog).findByRole("link", {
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
      await within(dialog).findByText(
        "Finish signing in on the provider's page.",
      ),
    ).toBeInTheDocument();

    // The row says so too, and the link is still there afterwards.
    await closeDialog(user, "Docs");
    let row = await serverRow("Docs");
    expect(within(row).getByText("Signing in…")).toBeInTheDocument();
    expect(within(row).getByRole("button")).toHaveAccessibleName(
      "Docs, Engine · https://docs.example.com/mcp, 2 bots, Signing in…",
    );
    expect(within(row).getByRole("button")).not.toHaveAccessibleDescription();
    dialog = await openSignIn(user, "Docs", "Signing in…");
    expect(
      within(dialog).getByRole("link", { name: `Continue to ${PROVIDER}` }),
    ).toHaveAttribute("href", AUTH_URL);

    finish(serverId, true);
    await act(async () => {
      changed(KEY, [RpcMethod.MCP_OAUTH_GET]);
      await Promise.resolve();
    });
    expect(await within(dialog).findByText("Signed in.")).toBeInTheDocument();
    expect(within(dialog).queryByRole("link")).toBeNull();

    // Done: no more checks.
    const reads = engine.calls.length;
    await act(() => vi.advanceTimersByTimeAsync(6_000));
    expect(engine.calls).toHaveLength(reads);

    await closeDialog(user, "Docs");
    row = await serverRow("Docs");
    expect(within(row).getByText("Signed in")).toBeInTheDocument();
    expect(within(row).getByRole("button")).toHaveAccessibleName(
      "Docs, Engine · https://docs.example.com/mcp, 2 bots, Signed in",
    );
    expect(within(row).getByRole("button")).not.toHaveAccessibleDescription();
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
    const dialog = await openSignIn(user, "Docs", "Signed in");
    expect(await within(dialog).findByText("Signed in.")).toBeInTheDocument();
    expect(
      within(dialog).queryByRole("button", { name: "Start sign-in" }),
    ).toBeNull();

    await user.click(
      within(dialog).getByRole("button", { name: "Sign in again" }),
    );
    await user.click(
      within(dialog).getByRole("button", { name: "Start sign-in" }),
    );
    await within(dialog).findByRole("link", {
      name: `Continue to ${PROVIDER}`,
    });

    finish(serverId, false);
    await act(async () => {
      changed(KEY, [RpcMethod.MCP_OAUTH_GET]);
      await Promise.resolve();
    });
    expect(
      await within(dialog).findByText(
        "Sign-in did not finish. The previous sign-in is still used.",
      ),
    ).toBeInTheDocument();
    expect(within(dialog).queryByRole("link")).toBeNull();
    await closeDialog(user, "Docs");
    expect(
      within(await serverRow("Docs")).getByText("Signed in"),
    ).toBeInTheDocument();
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
    const dialog = await openSignIn(user, "Docs", "Signing in…");
    expect(
      await within(dialog).findByText("Waiting for the sign-in to finish."),
    ).toBeInTheDocument();
    // The page of a sign-in started earlier is gone with that page.
    expect(within(dialog).queryByRole("link")).toBeNull();

    await user.click(
      within(dialog).getByRole("button", { name: "Cancel sign-in" }),
    );
    expect(
      await within(dialog).findByRole("button", { name: "Start sign-in" }),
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
    const dialog = await openSignIn(user, "Docs", "Signing in…");
    const cancel = await within(dialog).findByRole("button", {
      name: "Cancel sign-in",
    });

    const answers = held();
    engine.holdReads = answers.promise;
    await user.click(cancel);
    expect(await within(dialog).findByText("Signed in.")).toBeInTheDocument();
    expect(cancel).not.toBeInTheDocument();
    await closeDialog(user, "Docs");
    const row = await serverRow("Docs");
    expect(within(row).getByText("Signed in")).toBeInTheDocument();
    expect(within(row).queryByText("Signing in…")).toBeNull();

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
    const dialog = await openSignIn(user, "Docs", "Sign-in did not finish");
    expect(
      await within(dialog).findByText("Sign-in did not finish. Try again."),
    ).toBeInTheDocument();

    const answers = held();
    engine.holdReads = answers.promise;
    await user.click(
      within(dialog).getByRole("button", { name: "Start sign-in" }),
    );
    await user.click(
      await within(dialog).findByRole("button", { name: "Cancel sign-in" }),
    );
    expect(
      await within(dialog).findByRole("button", { name: "Start sign-in" }),
    ).toBeVisible();
    expect(within(dialog).queryByText(/did not finish/u)).toBeNull();
    await closeDialog(user, "Docs");
    expect(await rowButton("Docs")).not.toHaveAccessibleName(/did not finish/u);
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
    const dialog = await openSignIn(user, "Docs", "Signed in");
    await user.click(
      await within(dialog).findByRole("button", { name: "Disconnect" }),
    );

    const answers = held();
    engine.holdReads = answers.promise;
    await user.click(
      within(dialog).getByRole("button", { name: "Disconnect" }),
    );
    expect(
      await within(dialog).findByRole("button", { name: "Start sign-in" }),
    ).toBeInTheDocument();
    expect(
      within(dialog).getByRole("button", { name: "Sign-in" }),
    ).toHaveFocus();
    await closeDialog(user, "Docs");
    expect(within(await serverRow("Docs")).queryByText("Signed in")).toBeNull();

    // The reload still wins: another device signed in meanwhile.
    engine.signIns.set(serverId, {
      status: "connected",
      pending: false,
      outcome: null,
    });
    answers.release();
    const again = await openSignIn(user, "Docs", "Signed in");
    expect(within(again).getByText("Signed in.")).toBeInTheDocument();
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
    await user.click(await rowButton("Docs"));
    const dialog = await dialogOf("Docs");
    // Reconnecting is offered at once.
    expect(
      within(dialog).getByRole("button", { name: "Start sign-in" }),
    ).toBeInTheDocument();

    await user.click(
      within(dialog).getByRole("button", { name: "Disconnect" }),
    );
    const question = within(dialog).getByRole("group", {
      name: /^Disconnect Docs\?/u,
    });
    const keep = within(question).getByRole("button", { name: "Keep" });
    expect(keep).toHaveFocus();
    await user.click(keep);
    expect(question).not.toBeInTheDocument();
    expect(
      within(dialog).getByRole("button", { name: "Disconnect" }),
    ).toHaveFocus();
    expect(within(dialog).getByText(/^Sign-in expired\./u)).toBeInTheDocument();
    expect(signInCalls()).toEqual([]);

    await user.click(
      within(dialog).getByRole("button", { name: "Disconnect" }),
    );
    await user.click(
      within(
        within(dialog).getByRole("group", { name: /^Disconnect Docs\?/u }),
      ).getByRole("button", { name: "Disconnect" }),
    );
    await waitFor(() => {
      expect(within(dialog).queryByText(/Sign-in expired/u)).toBeNull();
    });
    expect(signInCalls()).toEqual([{ op: "disconnect", id: serverId }]);
    await closeDialog(user, "Docs");
    expect(
      within(await serverRow("Docs")).queryByText(/Sign-in expired/u),
    ).toBeNull();
  });

  it("explains a refused start and keeps what was typed", async () => {
    engine.servers = [stored(1, "Docs", [1])];
    const user = userEvent.setup();
    render(<Page />);
    const dialog = await openSignIn(user, "Docs");
    await openAdvanced(user, dialog);
    const scopes = within(dialog).getByRole("textbox", {
      name: "Scopes (optional)",
    });

    await user.type(scopes, 'read "all"');
    await user.click(
      within(dialog).getByRole("button", { name: "Start sign-in" }),
    );
    expect(within(dialog).getByRole("alert")).toHaveTextContent(
      "Separate scopes with spaces",
    );
    expect(signInCalls()).toEqual([]);

    await user.clear(scopes);
    await user.type(scopes, "read");
    engine.refuse = { status: 503, error: "unavailable" };
    await user.click(
      within(dialog).getByRole("button", { name: "Start sign-in" }),
    );
    expect(
      await within(dialog).findByText(/Could not reach the server's sign-in/u),
    ).toBeInTheDocument();
    expect(within(dialog).queryByRole("link")).toBeNull();
    expect(scopes).toHaveValue("read");
  });

  it("says why signing in is unavailable instead of offering it", async () => {
    engine.servers = [stored(1, "Docs", [1])];
    engine.enabled = false;
    const user = userEvent.setup();
    const { rerender } = render(<Page />);
    const dialog = await openSignIn(user, "Docs");
    expect(
      await within(dialog).findByText(/Signing in is off/u),
    ).toBeInTheDocument();
    expect(
      within(dialog).queryByRole("button", { name: "Start sign-in" }),
    ).toBeNull();

    engine.enabled = true;
    engine.redirect = null;
    rerender(<Page revision={2n} />);
    expect(
      await within(dialog).findByText(/opened over https:\/\//u),
    ).toBeInTheDocument();
    expect(
      within(dialog).queryByRole("button", { name: "Start sign-in" }),
    ).toBeNull();

    // The app shell cannot open the provider's page in this browser.
    engine.redirect = CALLBACK;
    vi.stubGlobal("isTauri", true);
    rerender(<Page revision={3n} />);
    expect(
      await within(dialog).findByText(/Open Croffle in a web browser/u),
    ).toBeInTheDocument();
    expect(
      within(dialog).queryByRole("button", { name: "Start sign-in" }),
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
    const dialog = await openSignIn(user, "Docs");
    expect(
      await within(dialog).findByText("Could not load the sign-in."),
    ).toBeInTheDocument();

    await user.click(
      within(dialog).getByRole("button", { name: "Bot access" }),
    );
    await user.click(
      within(
        within(dialog).getByRole("list", { name: "Bots for Docs" }),
      ).getByRole("checkbox", { name: "Helper" }),
    );
    await waitFor(() => {
      expect(engine.servers[0]?.bot_ids).toEqual([1]);
    });
  });
});

function openAt(path: string) {
  window.history.replaceState(null, "", path);
  return render(<Page />);
}

/** Presses Back or Forward; the browser answers later with `popstate`. */
async function travel(delta: 1 | -1) {
  await act(async () => {
    const arrived = new Promise((resolve) => {
      window.addEventListener("popstate", resolve, { once: true });
    });
    window.history.go(delta);
    await arrived;
  });
}

describe("MCP servers by address", () => {
  it("opens a server's sign-in, starts nothing, and follows Back and Forward", async () => {
    vi.stubGlobal("matchMedia", () => ({
      matches: false,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }));
    engine.servers = [stored(1, "Docs", [1]), stored(2, "Tracker", [1])];
    const address = `/settings/mcp/${engine.servers[1]?.id ?? ""}`;
    window.history.replaceState(null, "", "/settings/mcp");
    window.history.pushState(null, "", `${address}/signin`);
    render(<Page />);
    const dialog = await dialogOf("Tracker");
    expect(
      within(dialog).getByRole("button", { name: "Sign-in" }),
    ).toHaveAttribute("aria-pressed", "true");
    expect(
      await within(dialog).findByRole("button", { name: "Start sign-in" }),
    ).toBeInTheDocument();

    const user = userEvent.setup();
    await user.click(
      within(dialog).getByRole("button", { name: "Bot access" }),
    );
    expect(window.location.pathname).toBe(`${address}/access`);
    await askRemoval(user, "Tracker");
    expect(
      within(dialog).getByRole("button", { name: "Remove server" }),
    ).toBeInTheDocument();
    expect(window.location.pathname).toBe(`${address}/access`);

    // Both sections share one entry, so Back leaves the server.
    await travel(-1);
    expectNoDialog("Tracker");
    expect(window.location.pathname).toBe("/settings/mcp");
    await travel(1);
    const again = await dialogOf("Tracker");
    expect(window.location.pathname).toBe(`${address}/access`);
    expect(
      within(again).getByRole("button", { name: "Bot access" }),
    ).toHaveAttribute("aria-pressed", "true");
    // The question ended when its page was left.
    expect(
      within(again).queryByRole("button", { name: "Remove server" }),
    ).toBeNull();
    expect(changes()).toEqual([]);
    expect(signInCalls()).toEqual([]);
  });

  it("changes the access of a linked server with the keyboard alone", async () => {
    engine.servers = [stored(1, "Docs", [2])];
    const address = `/settings/mcp/${engine.servers[0]?.id ?? ""}/access`;
    openAt(address);
    const dialog = await dialogOf("Docs");
    const all = allBox(dialog);
    const helper = within(dialog).getByRole("checkbox", { name: "Helper" });
    expect(changes()).toEqual([]);

    const user = userEvent.setup();
    act(() => {
      all.focus();
    });
    await user.keyboard(" ");
    expect(all).toBeChecked();
    expect(all).toHaveFocus();
    // The bots stay in reach while All is checked.
    await user.tab();
    expect(helper).toHaveFocus();
    await user.keyboard(" ");
    expect(helper).toHaveFocus();
    expect(all).not.toBeChecked();
    expect(checkedBots(dialog)).toEqual(["Second", "Third"]);
    await waitFor(() => {
      expect(engine.servers[0]?.bot_ids).toEqual([2, 3]);
    });
    expect(changes()).toEqual([
      { op: "assign", id: engine.servers[0]?.id, bot_ids: null },
      { op: "assign", id: engine.servers[0]?.id, bot_ids: [2, 3] },
    ]);
    expect(window.location.pathname).toBe(address);
  });

  it("keeps an unknown server's address until the servers are known", async () => {
    engine.down = true;
    const path = `/settings/mcp/${stored(9, "", null).id}/access`;
    openAt(path);
    const retry = await screen.findByRole("button", { name: "Try again" });
    expect(window.location.pathname).toBe(path);

    engine.down = false;
    await userEvent.setup().click(retry);
    await screen.findByText("No MCP servers yet.");
    expect(window.location.pathname).toBe("/settings/mcp");
  });

  it("shows the access in place of the sign-in a node's server lacks", async () => {
    engine.servers = [{ ...stored(1, "Figma", [1]), node_id: 7 }];
    const address = `/settings/mcp/${engine.servers[0]?.id ?? ""}`;
    openAt(`${address}/signin`);
    const dialog = await dialogOf("Figma");
    expect(
      within(dialog).getByRole("list", { name: "Bots for Figma" }),
    ).toBeInTheDocument();
    expect(
      within(dialog).queryByRole("button", { name: "Sign-in" }),
    ).toBeNull();
    await waitFor(() => {
      expect(window.location.pathname).toBe(`${address}/access`);
    });
  });

  it("opens a server's form and leaves it with one Back", async () => {
    engine.servers = [{ ...stored(1, "Figma", [1]), node_id: 7 }];
    const path = `/settings/mcp/${engine.servers[0]?.id ?? ""}/edit`;
    window.history.replaceState(null, "", "/settings/mcp");
    window.history.pushState(null, "", path);
    render(<Page nodes={[STUDIO]} />);
    const dialog = within(await dialogOf("Figma"));
    expect(dialog.getByRole("button", { name: "Edit" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(dialog.getByRole("textbox", { name: "Server name" })).toHaveValue(
      "Figma",
    );
    expect(
      within(dialog.getByRole("group", { name: "Connection sections" }))
        .getAllByRole("button")
        .map((button) => button.textContent),
    ).toEqual(["Bot access", "Edit"]);
    expect(window.location.pathname).toBe(path);
    await travel(-1);
    expectNoDialog("Figma");
    expect(window.location.pathname).toBe("/settings/mcp");
  });

  it("opens the form for a new server, but not at the limit", async () => {
    const { unmount } = openAt("/settings/mcp/new");
    expect(
      await screen.findByRole("dialog", { name: "Add MCP server" }),
    ).toBeInTheDocument();
    unmount();

    engine.servers = Array.from({ length: api.MAX_SERVERS }, (_, index) =>
      stored(index + 1, `Server ${String(index + 1)}`, []),
    );
    openAt("/settings/mcp/new");
    await serverRow("Server 1");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(window.location.pathname).toBe("/settings/mcp");
    const add = screen.getByRole("button", { name: "Add server" });
    expect(add).toHaveAttribute("aria-disabled", "true");
    expect(add).toHaveAccessibleDescription(
      "All 32 servers are in use. Remove one to add another.",
    );
    expect(changes()).toEqual([]);
  });

  it("stays where the user went while a server was added", async () => {
    vi.stubGlobal("matchMedia", () => ({
      matches: false,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }));
    engine.servers = [stored(1, "Docs", [1])];
    const address = `/settings/mcp/${engine.servers[0]?.id ?? ""}/access`;
    openAt("/settings/mcp");
    await serverRow("Docs");
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: "Add server" }));
    expect(window.location.pathname).toBe("/settings/mcp/new");
    const form = screen.getByRole("dialog", { name: "Add MCP server" });
    await user.type(
      within(form).getByRole("textbox", { name: "Server name" }),
      "Search",
    );
    const answer = held();
    engine.hold = answer.promise;
    await user.type(
      within(form).getByRole("textbox", { name: "Endpoint URL" }),
      "https://mcp.example.com/mcp{Enter}",
    );

    await travel(-1);
    expect(form).not.toBeInTheDocument();
    await openAccess(user, "Docs", "1 bot");
    expect(window.location.pathname).toBe(address);
    answer.release();
    expect(await screen.findByText("Added Search.")).toBeInTheDocument();
    expect(await dialogOf("Docs")).toBeInTheDocument();
    expect(window.location.pathname).toBe(address);
    await closeDialog(user, "Docs");
    expect(await serverRow("Search")).toBeInTheDocument();
  });
});

describe("MCP servers on phones", () => {
  /**
   * A phone-sized viewport. The returned function changes its width as a
   * browser does: every `min-width` query matches while it is wide.
   */
  function stubPhone() {
    let wide = false;
    const listeners = new Set<() => void>();
    vi.stubGlobal("matchMedia", (media: string) => ({
      get matches() {
        return wide && media.includes("min-width");
      },
      media,
      addEventListener: (_type: string, listener: () => void) => {
        listeners.add(listener);
      },
      removeEventListener: (_type: string, listener: () => void) => {
        listeners.delete(listener);
      },
    }));
    return (next: boolean) => {
      act(() => {
        wide = next;
        listeners.forEach((listener) => {
          listener();
        });
      });
    };
  }

  it("lists each server as one button that names it, its endpoint, and its access", async () => {
    stubPhone();
    engine.servers = [
      stored(1, "Docs", [1, 2]),
      stored(2, "Tracker", null),
      direct(3, "Files", "npx", ["-y", "files-server"]),
    ];
    render(<Page nodes={[STUDIO]} />);
    for (const [name, endpoint, users] of [
      ["Docs", "https://docs.example.com/mcp", "2 bots"],
      ["Tracker", "https://tracker.example.com/mcp", "All bots"],
      ["Files", "npx -y files-server", "No bots"],
    ] as const) {
      const entry = within(await serverRow(name));
      expect(entry.getAllByRole("button")).toHaveLength(1);
      expect(
        entry.getByRole("button", {
          name: (shown) =>
            [name, endpoint, users].every((text) => shown.includes(text)),
        }),
      ).toBeEnabled();
    }
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("saves access from the sheet, also when it closes before the answer", async () => {
    stubPhone();
    engine.servers = [stored(1, "Docs", [])];
    const user = userEvent.setup();
    openAt("/settings/mcp");
    await user.click(await rowButton("Docs", "No bots"));
    const sheet = within(await dialogOf("Docs"));
    expect(sheet.getByText("https://docs.example.com/mcp")).toBeInTheDocument();

    const saves = held();
    engine.hold = saves.promise;
    await user.click(sheet.getByRole("checkbox", { name: "Helper" }));
    await user.click(sheet.getByRole("checkbox", { name: "Third" }));
    await closeDialog(user, "Docs");
    const row = await rowButton("Docs", "2 bots");
    await waitFor(() => {
      expect(row).toHaveFocus();
    });
    saves.release();
    await waitFor(() => {
      expect(engine.servers[0]?.bot_ids).toEqual([1, 3]);
    });
    expect(changes()).toEqual([
      { op: "assign", id: engine.servers[0]?.id, bot_ids: [1] },
      { op: "assign", id: engine.servers[0]?.id, bot_ids: [1, 3] },
    ]);
  });

  it("gives a server to every bot at once, also when the sheet is left before the answer", async () => {
    stubPhone();
    engine.servers = [stored(1, "Docs", [2])];
    const user = userEvent.setup();
    openAt("/settings/mcp");
    await user.click(await rowButton("Docs", "1 bot"));
    const sheet = await dialogOf("Docs");

    const save = held();
    engine.hold = save.promise;
    await user.click(allBox(sheet));
    expect(changes()).toEqual([
      { op: "assign", id: engine.servers[0]?.id, bot_ids: null },
    ]);
    // The other section, or closing the sheet, does not drop the choice.
    await user.click(within(sheet).getByRole("button", { name: "Sign-in" }));
    await user.click(within(sheet).getByRole("button", { name: "Bot access" }));
    expect(allBox(sheet)).toBeChecked();
    await closeDialog(user, "Docs");
    const row = await rowButton("Docs", "All bots");
    save.release();
    await waitFor(() => {
      expect(engine.servers[0]?.bot_ids).toBeNull();
    });

    await user.click(row);
    const again = await dialogOf("Docs");
    expect(allBox(again)).toBeChecked();
    await user.click(within(again).getByRole("checkbox", { name: "Second" }));
    expect(allBox(again)).not.toBeChecked();
    await waitFor(() => {
      expect(engine.servers[0]?.bot_ids).toEqual([1, 3]);
    });
    expect(changes()).toHaveLength(2);
    await closeDialog(user, "Docs");
    expect(await rowButton("Docs", "2 bots")).toBeInTheDocument();
  });

  it("opens an expired sign-in at once and disconnects only after confirming", async () => {
    stubPhone();
    engine.servers = [stored(1, "Docs", [1])];
    const serverId = engine.servers[0]?.id ?? "";
    engine.signIns.set(serverId, {
      status: "reconnect",
      pending: false,
      outcome: null,
    });
    const user = userEvent.setup();
    openAt("/settings/mcp");
    await user.click(
      await rowButton("Docs", "Sign-in expired\\. Reconnect needed\\."),
    );
    expect(window.location.pathname).toBe(`/settings/mcp/${serverId}/signin`);
    const sheet = within(await dialogOf("Docs"));
    expect(sheet.getByRole("button", { name: "Sign-in" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(sheet.getByRole("button", { name: "Start sign-in" })).toBeEnabled();

    const question = () =>
      sheet.queryByRole("group", { name: /^Disconnect Docs\?/u });
    await user.click(sheet.getByRole("button", { name: "Disconnect" }));
    expect(question()).toBeInTheDocument();
    await user.click(sheet.getByRole("button", { name: "Bot access" }));
    await user.click(sheet.getByRole("button", { name: "Sign-in" }));
    expect(question()).toBeNull();
    expect(signInCalls()).toEqual([]);

    await user.click(sheet.getByRole("button", { name: "Disconnect" }));
    await user.click(
      within(
        sheet.getByRole("group", { name: /^Disconnect Docs\?/u }),
      ).getByRole("button", { name: "Disconnect" }),
    );
    // Nothing is left to disconnect, but signing in still is offered.
    await waitFor(() => {
      expect(sheet.queryByRole("button", { name: "Disconnect" })).toBeNull();
    });
    expect(sheet.getByRole("button", { name: "Start sign-in" })).toBeEnabled();
    expect(signInCalls()).toEqual([{ op: "disconnect", id: serverId }]);
    await closeDialog(user, "Docs");
    expect(await rowButton("Docs")).not.toHaveAccessibleName(/Reconnect/u);
  });

  it("keeps the client ID and scopes under Advanced, and opens it for a refused one", async () => {
    stubPhone();
    engine.servers = [stored(1, "Docs", [1])];
    const serverId = engine.servers[0]?.id ?? "";
    const user = userEvent.setup();
    openAt(`/settings/mcp/${serverId}/signin`);
    const dialog = await dialogOf("Docs");
    const sheet = within(dialog);
    const start = await sheet.findByRole("button", { name: "Start sign-in" });
    const advanced = sheet.getByRole("button", { name: "Advanced" });
    const scopes = () =>
      sheet.getByRole("textbox", { name: "Scopes (optional)" });
    expect(advanced).toHaveAttribute("aria-expanded", "false");
    expect(sheet.queryByRole("textbox")).toBeNull();

    await user.click(advanced);
    expect(sheet.getByText(CALLBACK)).toBeInTheDocument();
    await user.type(
      sheet.getByRole("textbox", { name: "Client ID (optional)" }),
      "public-client",
    );
    await user.type(scopes(), 'read "all"');
    await user.click(advanced);
    expect(sheet.queryByRole("textbox")).toBeNull();
    // What will be sent still shows.
    expect(dialog).toHaveTextContent("public-client");
    expect(dialog).toHaveTextContent('read "all"');

    await user.click(start);
    expect(sheet.getByRole("alert")).toHaveTextContent(
      "Separate scopes with spaces",
    );
    expect(advanced).toHaveAttribute("aria-expanded", "true");
    expect(scopes()).toHaveFocus();
    expect(scopes()).toHaveValue('read "all"');
    expect(signInCalls()).toEqual([]);

    await user.clear(scopes());
    await user.type(scopes(), "read");
    await user.click(sheet.getByRole("button", { name: "Start sign-in" }));
    expect(
      await sheet.findByRole("link", { name: `Continue to ${PROVIDER}` }),
    ).toHaveAttribute("href", AUTH_URL);
    expect(signInCalls()).toEqual([
      {
        op: "start",
        id: serverId,
        client_id: "public-client",
        scope: "read",
      },
    ]);
  });

  it("removes a server only after confirming and keeps a failure in reach", async () => {
    stubPhone();
    engine.servers = [stored(1, "Docs", [1]), stored(2, "Tracker", [1])];
    const serverId = engine.servers[0]?.id ?? "";
    const user = userEvent.setup();
    openAt("/settings/mcp");
    await user.click(await rowButton("Docs"));
    let sheet = within(await dialogOf("Docs"));
    // Escape closes the menu alone, not the sheet it is in.
    await user.click(sheet.getByRole("button", { name: "More actions" }));
    await user.keyboard("{Escape}");
    expect(sheet.queryByRole("menu")).toBeNull();
    expect(await dialogOf("Docs")).toBeInTheDocument();
    expect(sheet.queryByRole("button", { name: "Remove server" })).toBeNull();

    await askRemoval(user, "Docs");
    await user.click(sheet.getByRole("button", { name: "Keep" }));
    expect(sheet.queryByRole("button", { name: "Remove server" })).toBeNull();
    expect(sheet.getByRole("button", { name: "More actions" })).toHaveFocus();
    expect(changes()).toEqual([]);

    engine.refuse = { status: 503, error: "unavailable" };
    await askRemoval(user, "Docs");
    await user.click(sheet.getByRole("button", { name: "Remove server" }));
    const failure = "Could not remove the server. Try again.";
    expect(await sheet.findByRole("alert")).toHaveTextContent(failure);
    await closeDialog(user, "Docs");
    expect(
      within(await serverRow("Docs")).getByRole("alert"),
    ).toHaveTextContent(failure);

    await user.click(await rowButton("Docs"));
    sheet = within(await dialogOf("Docs"));
    // Closing took the question back.
    expect(sheet.queryByRole("button", { name: "Remove server" })).toBeNull();
    await askRemoval(user, "Docs");
    await user.click(sheet.getByRole("button", { name: "Remove server" }));
    await waitFor(() => {
      expectNoDialog("Docs");
    });
    expect(await rowButton("Tracker")).toBeInTheDocument();
    expect(screen.queryByRole("group", { name: "Server Docs" })).toBeNull();
    await waitFor(() => {
      expect(window.location.pathname).toBe("/settings/mcp");
      expect(screen.getByRole("button", { name: "Add server" })).toHaveFocus();
    });
    expect(changes()).toEqual([
      { op: "remove", id: serverId },
      { op: "remove", id: serverId },
    ]);
  });

  it("keeps the sheet opened since when a removal ends late", async () => {
    stubPhone();
    engine.servers = [stored(1, "Docs", [1]), stored(2, "Tracker", [1])];
    const tracker = `/settings/mcp/${engine.servers[1]?.id ?? ""}/access`;
    const user = userEvent.setup();
    openAt("/settings/mcp");
    await user.click(await rowButton("Docs"));
    await askRemoval(user, "Docs");
    const answer = held();
    engine.hold = answer.promise;
    await user.click(
      within(await dialogOf("Docs")).getByRole("button", {
        name: "Remove server",
      }),
    );
    await travel(-1);
    expectNoDialog("Docs");
    await user.click(await rowButton("Tracker"));
    expect(window.location.pathname).toBe(tracker);

    answer.release();
    // The sheet hides the list from assistive technology.
    await waitFor(() => {
      expect(
        screen.queryByRole("group", { name: "Server Docs", hidden: true }),
      ).toBeNull();
    });
    expect(await dialogOf("Tracker")).toBeInTheDocument();
    expect(window.location.pathname).toBe(tracker);
    await closeDialog(user, "Tracker");
  });

  it("adds nothing to the history when a sheet closes or its server is removed", async () => {
    stubPhone();
    engine.servers = [stored(1, "Docs", [1]), stored(2, "Tracker", [1])];
    const address = `/settings/mcp/${engine.servers[0]?.id ?? ""}`;
    const user = userEvent.setup();
    openAt("/settings/mcp");
    await user.click(await rowButton("Docs"));
    let sheet = within(await dialogOf("Docs"));
    const entries = window.history.length;
    await user.click(sheet.getByRole("button", { name: "Sign-in" }));
    expect(window.location.pathname).toBe(`${address}/signin`);
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expectNoDialog("Docs");
    });
    expect(window.location.pathname).toBe("/settings/mcp");
    // The sheet is ahead of the list, not behind it.
    await travel(1);
    sheet = within(await dialogOf("Docs"));
    expect(window.location.pathname).toBe(`${address}/signin`);

    await askRemoval(user, "Docs");
    await user.click(sheet.getByRole("button", { name: "Remove server" }));
    await waitFor(() => {
      expectNoDialog("Docs");
      expect(window.location.pathname).toBe("/settings/mcp");
    });
    expect(window.history.length).toBe(entries);
    expect(await rowButton("Tracker")).toBeInTheDocument();
  });

  it("leaves the sheet of a server removed on another device", async () => {
    stubPhone();
    engine.servers = [stored(1, "Docs", [1]), stored(2, "Tracker", [1])];
    const page = openAt(`/settings/mcp/${engine.servers[0]?.id ?? ""}/access`);
    await dialogOf("Docs");

    engine.servers = engine.servers.slice(1);
    page.rerender(<Page revision={1n} />);
    expect(await rowButton("Tracker")).toBeInTheDocument();
    expectNoDialog("Docs");
    await waitFor(() => {
      expect(window.location.pathname).toBe("/settings/mcp");
    });
    expect(changes()).toEqual([]);
  });

  it("shows the access of a node's server when the link asks for a sign-in", async () => {
    stubPhone();
    engine.servers = [direct(1, "Files", "npx", ["-y", "files-server"])];
    const address = `/settings/mcp/${engine.servers[0]?.id ?? ""}`;
    openAt(`${address}/signin`);
    const sheet = within(await dialogOf("Files"));
    expect(
      sheet.getByRole("list", { name: "Bots for Files" }),
    ).toBeInTheDocument();
    expect(sheet.queryByRole("button", { name: "Sign-in" })).toBeNull();
    expect(sheet.getByRole("button", { name: "Edit" })).toBeInTheDocument();
    await waitFor(() => {
      expect(window.location.pathname).toBe(`${address}/access`);
    });
  });

  it("keeps what is open when the window is resized past a phone and back", async () => {
    const resize = stubPhone();
    engine.servers = [stored(1, "Docs", [1])];
    const path = `/settings/mcp/${engine.servers[0]?.id ?? ""}/access`;
    openAt(path);
    await dialogOf("Docs");

    resize(true);
    expect(
      within(await dialogOf("Docs")).getByRole("checkbox", { name: "Helper" }),
    ).toBeChecked();
    expect(window.location.pathname).toBe(path);

    resize(false);
    expect(
      within(await dialogOf("Docs")).getByRole("checkbox", { name: "Helper" }),
    ).toBeChecked();
    expect(window.location.pathname).toBe(path);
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
        channelsRevision={0n}
        theme="light"
        onChooseTheme={() => undefined}
        nodesEngine={{
          status: "online",
          error: null,
          key: KEY,
          nodes: [],
          devices: [],
          grant: () => Promise.resolve(true),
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
    const dialog = await screen.findByRole("region", { name: "Settings" });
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
      async () => {
        await user.keyboard("{Escape}");
        await user.click(
          await screen.findByRole("button", { name: "Discard" }),
        );
      },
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
      expect(screen.getByRole("region", { name: "Settings" })).toBe(dialog);
    }
    expect(changes()).toEqual([]);
  });
});
