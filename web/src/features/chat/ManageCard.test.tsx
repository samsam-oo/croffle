import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import type { Engine } from "../connection";
import { changed } from "../connection/changes";
import { ApprovalCard } from "./ApprovalCard";
import { forgetManageFlows } from "./manageFlow";
import { applyLocal } from "./manageLocal";
import type { Item } from "./timeline";

vi.mock("./manageLocal", () => ({ applyLocal: vi.fn() }));

type Approval = Extract<Item, { type: "approval" }>;
type Answer = readonly [status: number, body: unknown];

const SELF = 3n;
const TOKEN = "ab".repeat(32);
/** Obviously made up; shaped only as far as the form checks. */
const BOT_TOKEN = "xoxb-fake-bot-token";
const APP_TOKEN = "xapp-fake-app-token";
/** The MCP server a sign-in is asked for, and another registered one. */
const TRACKER = {
  id: "0f".repeat(16),
  name: "Tracker",
  url: "https://tracker.example.com/mcp",
  bot_ids: null,
};
const DECOY = {
  id: "1e".repeat(16),
  name: "Decoy",
  url: "https://decoy.example.com/mcp",
  bot_ids: null,
};
const SIGN_IN = "Approve & sign in";
const SIGN_IN_URL = "https://login.example.com/authorize?state=made-up";

/** Every flow is kept by approval ID, so each test takes a new one. */
let approvalId = 100n;

const server = {
  sent: [] as { path: string; body: Record<string, unknown> }[],
  review: [200, {}] as Answer,
  approve: (): Answer | Promise<Answer> => [200, { ok: true }],
  complete: [200, { ok: true }] as Answer,
  /** Other routes, by path. */
  routes: {} as Record<string, () => Answer>,
};

async function handle(path: string, init?: RequestInit): Promise<Response> {
  const body =
    typeof init?.body === "string"
      ? (JSON.parse(init.body) as Record<string, unknown>)
      : {};
  server.sent.push({ path, body });
  const [status, answer] =
    path !== "/api/manage"
      ? (server.routes[path]?.() ?? ([503, { error: "unavailable" }] as const))
      : body["action"] === "review"
        ? server.review
        : body["action"] === "approve"
          ? await server.approve()
          : server.complete;
  return new Response(JSON.stringify(answer), { status });
}

function sent(action: string) {
  return server.sent.filter(({ body }) => body["action"] === action);
}

function approval(op: string, change: Partial<Approval> = {}): Approval {
  return {
    type: "approval",
    key: `approval-${String(approvalId)}`,
    approvalId,
    action: `/manage ${op}`,
    requestedBy: SELF,
    byBot: true,
    decision: null,
    outcome: null,
    ...change,
  };
}

function engineWith(change: Partial<Engine> = {}): Engine {
  return {
    status: "online",
    error: null,
    deviceId: SELF,
    key: "test-key",
    bots: [{ id: 1, name: "Scout", sessionId: 10n }],
    nodes: [],
    defaultBrowser: false,
    devices: [],
    events: [],
    pair: vi.fn(),
    disconnect: vi.fn(),
    send: vi.fn(() => true),
    decide: vi.fn(),
    cancel: vi.fn(() => Promise.resolve(true)),
    grant: vi.fn(),
    revoke: vi.fn(),
    createBot: vi.fn(),
    refresh: vi.fn(),
    ...change,
  };
}

const button = (name: string) => screen.getByRole("button", { name });

/** Waits until the exact request was read, then approves it. */
async function approve(name = "Approve") {
  await waitFor(() => {
    expect(button(name)).toBeEnabled();
  });
  fireEvent.click(button(name));
}

/** The bot asks to sign in to `TRACKER`, with these fields besides. */
function askToSignIn(fields: Record<string, string> = {}) {
  server.review = [
    200,
    {
      request: {
        op: "change_mcp_oauth",
        body: { op: "start", id: TRACKER.id, ...fields },
      },
      fields: [],
    },
  ];
}

function register(...servers: Record<string, unknown>[]) {
  server.routes["/api/mcp"] = () => [200, { servers }];
}

/** What the engine tells about that sign-in from now on. */
function signInIs(pending: boolean, outcome: string | null) {
  server.routes["/api/mcp/oauth"] = () => [
    200,
    {
      // Also the answer to a cancellation.
      ok: true,
      enabled: true,
      redirect_uri: null,
      servers: [{ id: TRACKER.id, status: "none", pending, outcome }],
    },
  ];
}

const slack = {
  op: "change_channels",
  body: {
    op: "save",
    config: { provider: "slack", name: "Team\u202eroom", bot_ids: [1] },
  },
  credentials: true,
};

beforeEach(() => {
  approvalId += 1n;
  server.sent = [];
  server.review = [200, {}];
  server.approve = () => [200, { ok: true }];
  server.complete = [200, { ok: true }];
  server.routes = {};
  vi.mocked(applyLocal).mockReset();
  vi.stubGlobal(
    "fetch",
    vi.fn((path: string, init?: RequestInit) => handle(path, init)),
  );
});

afterEach(() => {
  forgetManageFlows("");
  vi.useRealTimers();
  clearMocks();
  delete document.documentElement.dataset["croffleMcp"];
  vi.unstubAllGlobals();
});

describe("a bot's request to change croffle", () => {
  it("sends credentials once, only with the approval, and is done only when it ran", async () => {
    server.review = [200, { request: slack, fields: ["token", "app_token"] }];
    let finish: (answer: Answer) => void = () => undefined;
    server.approve = () =>
      new Promise<Answer>((resolve) => {
        finish = resolve;
      });
    const engine = engineWith();
    const { container } = render(
      <ApprovalCard approval={approval("change_channels")} engine={engine} />,
    );
    expect(button("Approve")).toBeDisabled();

    const token = await screen.findByLabelText<HTMLInputElement>("Bot token");
    const appToken = screen.getByLabelText<HTMLInputElement>("App-level token");
    expect(token.type).toBe("password");
    expect(appToken.type).toBe("password");
    expect(container).toHaveTextContent("Slack · TeamU+202Eroom");
    expect(container).not.toHaveTextContent("\u202e");
    // The exact request is folded, still there before deciding, and scrolls
    // from the keyboard.
    const exact = container.querySelector<HTMLElement>(
      '[aria-label="Exact request"]',
    );
    expect(exact).toHaveTextContent('"provider": "slack"');
    expect(exact).toHaveAttribute("tabindex", "0");
    expect(exact?.closest("details")).not.toHaveAttribute("open");

    // Without them nothing is sent.
    fireEvent.click(button("Approve"));
    expect(sent("approve")).toHaveLength(0);

    fireEvent.change(token, { target: { value: BOT_TOKEN } });
    fireEvent.change(appToken, { target: { value: APP_TOKEN } });
    fireEvent.click(button("Approve"));
    expect(sent("approve")).toEqual([
      {
        path: "/api/manage",
        body: {
          approval_id: Number(approvalId),
          action: "approve",
          values: { token: BOT_TOKEN, app_token: APP_TOKEN },
        },
      },
    ]);
    expect(token).toHaveValue("");
    expect(appToken).toHaveValue("");
    expect(
      screen.getByRole("article", { name: "Approval needed" }),
    ).toBeInTheDocument();
    expect(button("Approving…")).toBeDisabled();

    await act(async () => {
      finish([200, { ok: true }]);
      await Promise.resolve();
    });
    const resolved = await screen.findByRole("article", {
      name: "Save a channel connection Done",
    });
    fireEvent.click(within(resolved).getByText("Request"));
    expect(
      within(resolved).getByRole("region", { name: "Exact request" }),
    ).toHaveTextContent('"name": "TeamU+202Eroom"');
    expect(engine.decide).not.toHaveBeenCalled();
    expect(engine.refresh).toHaveBeenCalledOnce();
  });

  it("offers another try only while the engine still holds the request", async () => {
    server.review = [200, { request: { op: "bots" }, fields: [] }];
    server.approve = () => [429, { error: "limited" }];
    render(<ApprovalCard approval={approval("bots")} engine={engineWith()} />);
    await approve();
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "too many requests",
    );
    await waitFor(() => {
      expect(button("Approve")).toBeEnabled();
    });

    server.approve = () => {
      server.review = [409, { error: "conflict" }];
      return [409, { error: "conflict" }];
    };
    fireEvent.click(button("Approve"));
    expect(await screen.findByText(/already decided/u)).toBeInTheDocument();
    expect(button("Approve")).toBeDisabled();
    expect(
      screen.queryByRole("article", { name: "Done" }),
    ).not.toBeInTheDocument();
  });

  it("cannot be approved when the exact request is not the one named", async () => {
    server.review = [
      200,
      { request: { op: "revoke_device", id: 4 }, fields: [] },
    ];
    const engine = engineWith();
    render(<ApprovalCard approval={approval("bots")} engine={engine} />);
    expect(await screen.findByRole("alert")).toBeVisible();
    expect(button("Approve")).toBeDisabled();

    fireEvent.click(button("Deny"));
    expect(engine.decide).toHaveBeenCalledExactlyOnceWith(approvalId, false);
  });

  it("keeps a sign-in link when the chat is left and drops it once signed in", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    askToSignIn();
    register(DECOY, TRACKER);
    server.approve = () => [200, { ok: true, private: { url: SIGN_IN_URL } }];
    signInIs(true, null);
    const card = (
      <ApprovalCard
        approval={approval("change_mcp_oauth")}
        engine={engineWith()}
      />
    );
    const { unmount } = render(card);
    await approve(SIGN_IN);
    expect(
      await screen.findByRole("article", { name: "Tracker sign-in Pending" }),
    ).toBeInTheDocument();
    expect(
      await screen.findByRole("link", {
        name: "Continue to login.example.com",
      }),
    ).toHaveAttribute("href", SIGN_IN_URL);
    expect(screen.getByRole("status")).toHaveTextContent(
      /^Sign in from this browser within 10 minutes\.$/u,
    );
    expect(sent("approve").map(({ body }) => body)).toEqual([
      { approval_id: Number(approvalId), action: "approve", values: {} },
    ]);

    unmount();
    render(card);
    expect(screen.getByRole("link")).toHaveAttribute("href", SIGN_IN_URL);

    signInIs(false, "connected");
    await act(async () => {
      changed("test-key", [RpcMethod.MCP_OAUTH_GET]);
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(screen.getByRole("status")).toHaveTextContent(/^Signed in\.$/u);
    expect(
      screen.getByRole("article", { name: "Tracker sign-in Signed in" }),
    ).toBeInTheDocument();
    expect(screen.queryByRole("link")).not.toBeInTheDocument();
  });

  it("opens no address that is not a web page", async () => {
    askToSignIn();
    server.approve = () => [
      200,
      { ok: true, private: { url: "javascript:alert(1)" } },
    ];
    render(
      <ApprovalCard
        approval={approval("change_mcp_oauth")}
        engine={engineWith()}
      />,
    );
    await approve(SIGN_IN);
    expect(
      await screen.findByText(/no usable link or code/u),
    ).toBeInTheDocument();
    expect(screen.queryByRole("link")).not.toBeInTheDocument();
  });

  it("forgets a pairing link that expired", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    server.review = [200, { request: { op: "pair_node" }, fields: [] }];
    server.approve = () => [200, { ok: true, private: { token: TOKEN } }];
    const { container } = render(
      <ApprovalCard approval={approval("pair_node")} engine={engineWith()} />,
    );
    await approve();
    expect(await screen.findByLabelText("Pairing link")).toHaveTextContent(
      `/#pair=${TOKEN}`,
    );
    expect(container).toHaveTextContent("run croffle pair and paste this link");
    await act(() => vi.advanceTimersByTimeAsync(5 * 60_000));
    expect(screen.getByText(/^Expired\./u)).toBeInTheDocument();
    expect(container).not.toHaveTextContent(TOKEN);
  });

  it("tells the user and the engine when this page could not do it", async () => {
    vi.mocked(applyLocal).mockRejectedValue(
      new Error("That chat no longer exists."),
    );
    const body = { op: "open_chat", chat_id: 7 };
    server.review = [200, { request: { op: "local", body }, fields: [] }];
    server.approve = () => [200, { ok: true, local: body }];
    render(<ApprovalCard approval={approval("local")} engine={engineWith()} />);
    await approve();
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "That chat no longer exists.",
    );
    expect(screen.getByRole("article", { name: /Failed/u })).toHaveTextContent(
      "Failed",
    );
    expect(applyLocal).toHaveBeenCalledExactlyOnceWith(body);
    expect(sent("complete").map((request) => request.body)).toEqual([
      { approval_id: Number(approvalId), action: "complete", applied: false },
    ]);
  });

  it("folds the exact request after an approval resolves, even if it was open", async () => {
    askToSignIn();
    signInIs(true, null);
    let finish: (answer: Answer) => void = () => undefined;
    server.approve = () =>
      new Promise<Answer>((resolve) => {
        finish = resolve;
      });
    const { container, rerender } = render(
      <ApprovalCard
        approval={approval("change_mcp_oauth")}
        engine={engineWith()}
      />,
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "Request details" }),
    );
    expect(
      screen.getByRole("region", { name: "Exact request" }),
    ).toBeInTheDocument();

    await approve(SIGN_IN);
    await act(async () => {
      finish([200, { ok: true, private: { url: SIGN_IN_URL } }]);
      await Promise.resolve();
    });
    rerender(
      <ApprovalCard
        approval={approval("change_mcp_oauth", {
          decision: { approve: true, actorId: SELF, expired: false },
          outcome: {
            kind: "result",
            text: "ok",
            actorId: SELF,
            channel: false,
          },
        })}
        engine={engineWith()}
      />,
    );
    expect(container.querySelector("details")).not.toHaveAttribute("open");
    const resolved = screen.getByRole("article", {
      name: "MCP sign-in Pending",
    });
    expect(resolved).toHaveTextContent("Approved by you");
    fireEvent.click(within(resolved).getByText("Request"));
    const exact = within(resolved).getByRole("region", {
      name: "Exact request",
    });
    expect(exact).toHaveTextContent(`"id": "${TRACKER.id}"`);
    expect(resolved.textContent.split(TRACKER.id)).toHaveLength(2);
  });

  it("shows another device's approval as running until its result", () => {
    const decision = { approve: true, actorId: 5n, expired: false };
    const engine = engineWith();
    const { rerender } = render(
      <ApprovalCard
        approval={approval("pair_node", { decision })}
        engine={engine}
      />,
    );
    const running = screen.getByRole("article", { name: /Running/u });
    expect(running).toHaveTextContent("Approved by another device");
    expect(running).not.toHaveTextContent(" · running");
    expect(within(running).queryByRole("button")).not.toBeInTheDocument();
    // What it exactly asks is only for a device that still may decide.
    expect(server.sent).toHaveLength(0);

    rerender(
      <ApprovalCard
        approval={approval("pair_node", {
          decision,
          outcome: { kind: "result", text: "ok", actorId: 5n, channel: false },
        })}
        engine={engine}
      />,
    );
    expect(
      screen.getByRole("article", { name: "Pair a new node Done" }),
    ).toBeInTheDocument();
  });
});

describe("a bot's request to sign in to an MCP server", () => {
  /** Shows the request; `resolve` shows it as the log has it afterwards. */
  function show(engine = engineWith()) {
    const card = (change?: Partial<Approval>) => (
      <ApprovalCard
        approval={approval("change_mcp_oauth", change)}
        engine={engine}
      />
    );
    const { container, rerender } = render(card());
    return {
      container,
      engine,
      resolve: (change: Partial<Approval>) => {
        rerender(card(change));
      },
    };
  }

  /** The page runs in an app that signs in itself, or in an older one. */
  function openInApp(signsIn = true) {
    const native =
      vi.fn<(command: string, args?: unknown) => Promise<unknown>>();
    native.mockResolvedValue(null);
    vi.stubGlobal("isTauri", true);
    mockIPC(native);
    if (signsIn) document.documentElement.dataset["croffleMcp"] = "true";
    return native;
  }

  /** A phone-sized viewport: no `min-width` query matches. */
  function onPhone() {
    vi.stubGlobal("matchMedia", (media: string) => ({
      matches: false,
      media,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }));
  }

  /** The request as the open sheet has it, parsed. */
  function exactInSheet(): unknown {
    const sheet = screen.getByRole("dialog", { name: "Request details" });
    const exact = within(sheet).getByRole("region", { name: "Exact request" });
    return JSON.parse(exact.textContent);
  }

  const read = () => screen.findByRole("button", { name: "Request details" });

  it.each([
    [
      "its button",
      () => {
        fireEvent.click(button("Close"));
      },
    ],
    [
      "Escape",
      () => {
        fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
      },
    ],
  ])(
    "on a phone, shows the exact request in a sheet that %s closes undecided",
    async (_, close) => {
      onPhone();
      askToSignIn({ client_id: "tracker-app", scope: "read write" });
      register(DECOY, TRACKER);
      const { container, engine } = show();
      const details = await read();
      // What the decision rests on does not wait for the sheet.
      for (const text of [TRACKER.url, "tracker-app", "read write"]) {
        expect(container).toHaveTextContent(text);
      }

      fireEvent.click(details);
      expect(exactInSheet()).toEqual({
        op: "change_mcp_oauth",
        body: {
          op: "start",
          id: TRACKER.id,
          client_id: "tracker-app",
          scope: "read write",
        },
      });
      // The message itself does not grow.
      expect(container).not.toHaveTextContent(TRACKER.id);

      close();
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
      await waitFor(() => {
        expect(details).toHaveFocus();
      });
      expect(sent("approve")).toHaveLength(0);
      expect(engine.decide).not.toHaveBeenCalled();

      expect(button(SIGN_IN)).toBeEnabled();
      fireEvent.click(button("Deny"));
      expect(engine.decide).toHaveBeenCalledExactlyOnceWith(approvalId, false);
    },
  );

  it("on a phone, closes the sheet once decided elsewhere and opens it again from the result", async () => {
    onPhone();
    askToSignIn();
    register(TRACKER);
    const { container, engine, resolve } = show();
    fireEvent.click(await read());
    const asked = exactInSheet();

    resolve({ decision: { approve: false, actorId: 5n, expired: false } });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    const denied = screen.getByRole("article", {
      name: "Tracker sign-in Denied",
    });
    // Its button is gone, so the focus goes to the card.
    await waitFor(() => {
      expect(denied).toHaveFocus();
    });

    const request = within(denied).getByRole("button", {
      name: "Request details Denied by another device",
    });
    fireEvent.click(request);
    expect(exactInSheet()).toEqual(asked);
    expect(asked).toEqual({
      op: "change_mcp_oauth",
      body: { op: "start", id: TRACKER.id },
    });
    expect(container).not.toHaveTextContent(TRACKER.id);

    fireEvent.click(button("Close"));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    await waitFor(() => {
      expect(request).toHaveFocus();
    });
    expect(sent("approve")).toHaveLength(0);
    expect(engine.decide).not.toHaveBeenCalled();
  });

  it("asks about the registered server and shows its ID only in the details", async () => {
    askToSignIn({ client_id: "tracker-app", scope: "read write" });
    register(DECOY, TRACKER);
    const { container } = show();
    expect(button(SIGN_IN)).toBeDisabled();

    const details = await read();
    expect(screen.getByRole("heading")).toHaveTextContent(
      /^Sign in to Tracker\?$/u,
    );
    expect(screen.getByText(TRACKER.url)).toBeInTheDocument();
    expect(container).not.toHaveTextContent(DECOY.name);
    expect(container).not.toHaveTextContent(DECOY.url);
    // What the bot chose itself is not left to the details.
    expect(screen.getByText("Client ID").nextElementSibling).toHaveTextContent(
      /^tracker-app$/u,
    );
    expect(screen.getByText("Scope").nextElementSibling).toHaveTextContent(
      /^read write$/u,
    );
    expect(container).not.toHaveTextContent(TRACKER.id);
    expect(container).not.toHaveTextContent(/Approval needed|Requested by/u);

    expect(details).toHaveAttribute("aria-expanded", "false");
    fireEvent.click(details);
    expect(details).toHaveAttribute("aria-expanded", "true");
    const exact = screen.getByRole("region", { name: "Exact request" });
    expect(JSON.parse(exact.textContent)).toEqual({
      op: "change_mcp_oauth",
      body: {
        op: "start",
        id: TRACKER.id,
        client_id: "tracker-app",
        scope: "read write",
      },
    });
    expect(container.textContent.split(TRACKER.id)).toHaveLength(2);
  });

  it("names no server when the engine does not know the requested one", async () => {
    askToSignIn();
    register(DECOY);
    const { container } = show();
    await read();

    expect(
      screen.getByRole("article", { name: "Sign in to an MCP server?" }),
    ).toHaveTextContent(
      `Name not available · Server ID ${TRACKER.id.slice(0, 8)}…`,
    );
    expect(container).not.toHaveTextContent(TRACKER.id);
    expect(container).not.toHaveTextContent(DECOY.name);
    expect(screen.queryByText("Client ID")).not.toBeInTheDocument();
    expect(screen.queryByText("Scope")).not.toBeInTheDocument();
    expect(button(SIGN_IN)).toBeEnabled();
  });

  it("shows hidden characters in the registered name before the decision", async () => {
    askToSignIn();
    register({ ...TRACKER, name: "Track\u202eer" });
    const { container } = show();
    await read();

    expect(screen.getByRole("heading")).toHaveTextContent("TrackU+202Eer");
    expect(container).not.toHaveTextContent("\u202e");
    expect(screen.getByText(/^Contains hidden characters/u)).toBeVisible();
  });

  it("points to the page that approved it only until the sign-in ended", () => {
    const { container, resolve } = show();
    const decision = { approve: true, actorId: 5n, expired: false };
    resolve({ decision });
    expect(screen.getByRole("article", { name: /Running/u })).toHaveTextContent(
      "continues only in the page that approved it",
    );
    resolve({
      decision,
      outcome: { kind: "result", text: "ok", actorId: 5n, channel: false },
    });
    expect(screen.getByRole("article", { name: /Done/u })).toBeInTheDocument();
    expect(container).not.toHaveTextContent("the page that approved it");
  });

  it("starts nothing when it is denied", async () => {
    const native = openInApp();
    askToSignIn();
    register(TRACKER);
    const { engine, resolve } = show();
    await read();

    fireEvent.click(button("Deny"));
    expect(engine.decide).toHaveBeenCalledExactlyOnceWith(approvalId, false);
    expect(screen.getByText(/^Decision sent\./u)).toBeInTheDocument();
    expect(button("Deny")).toBeDisabled();
    expect(button(SIGN_IN)).toBeDisabled();
    fireEvent.click(button(SIGN_IN));

    resolve({ decision: { approve: false, actorId: SELF, expired: false } });
    const denied = screen.getByRole("article", {
      name: "Tracker sign-in Denied",
    });
    expect(denied).toHaveTextContent("Denied by you");
    expect(
      within(denied).queryByRole("button", { name: /Deny|sign in/u }),
    ).not.toBeInTheDocument();
    expect(sent("approve")).toHaveLength(0);
    expect(native).not.toHaveBeenCalled();
  });

  it.each([
    [
      "Failed",
      "alert",
      /^The sign-in did not finish\./u,
      async () => {
        signInIs(false, "failed");
        await act(async () => {
          changed("test-key", [RpcMethod.MCP_OAUTH_GET]);
          await vi.advanceTimersByTimeAsync(0);
        });
      },
    ],
    [
      "Cancelled",
      "status",
      /^Sign-in cancelled\.$/u,
      () => {
        fireEvent.click(button("Cancel sign-in"));
        return Promise.resolve();
      },
    ],
    [
      "Expired",
      "status",
      /^Expired\. Ask the bot to start the sign-in again\.$/u,
      async () => {
        await act(() => vi.advanceTimersByTimeAsync(10 * 60_000));
      },
    ],
  ])("ends as %s with one line and no link", async (state, role, line, end) => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    askToSignIn();
    register(TRACKER);
    signInIs(true, null);
    server.approve = () => [200, { ok: true, private: { url: SIGN_IN_URL } }];
    show();
    await approve(SIGN_IN);
    await screen.findByRole("link");

    await end();
    const ended = await screen.findByRole("article", {
      name: `Tracker sign-in ${state}`,
    });
    // The line is all there is, not a second telling of the state.
    const panel = within(ended).getByRole("group", {
      name: "Only on this device",
    });
    expect(panel).toHaveTextContent(line);
    expect(within(panel).getByRole(role).textContent).toBe(panel.textContent);
    expect(within(ended).queryByRole("link")).not.toBeInTheDocument();
    expect(
      within(ended).queryByRole("button", { name: /sign[- ]in/u }),
    ).not.toBeInTheDocument();
  });

  it("lets the app approve it and open the page, once, and follows it here", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const native = openInApp();
    let opened: (answer: null) => void = () => undefined;
    native.mockReturnValue(
      new Promise<null>((resolve) => {
        opened = resolve;
      }),
    );
    askToSignIn();
    register(DECOY, TRACKER);
    signInIs(true, null);
    const { engine } = show();
    await approve(SIGN_IN);

    const starting = button("Starting sign-in…");
    expect(starting).toBeDisabled();
    expect(button("Deny")).toBeDisabled();
    fireEvent.click(starting);
    await act(async () => {
      opened(null);
      await Promise.resolve();
    });

    const pending = await screen.findByRole("article", {
      name: "Tracker sign-in Pending",
    });
    expect(
      within(pending).getByRole("group", { name: "Only on this device" }),
    ).toHaveTextContent(
      /^Finish in your browser within 10 minutes\.\s*Cancel sign-in$/u,
    );
    expect(within(pending).queryByRole("link")).not.toBeInTheDocument();
    expect(native).toHaveBeenCalledExactlyOnceWith("mcp_sign_in", {
      request: { id: TRACKER.id, approval_id: String(approvalId) },
    });
    // The app's approval is the only one.
    expect(sent("approve")).toHaveLength(0);
    expect(engine.decide).not.toHaveBeenCalled();
    expect(engine.refresh).toHaveBeenCalledOnce();

    signInIs(false, "connected");
    await act(async () => {
      changed("test-key", [RpcMethod.MCP_OAUTH_GET]);
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(
      screen.getByRole("article", { name: "Tracker sign-in Signed in" }),
    ).toBeInTheDocument();
  });

  it("does not use the approval up in an app that cannot sign in", async () => {
    const native = openInApp(false);
    askToSignIn();
    register(TRACKER);
    const { engine } = show();
    await read();

    expect(screen.getByText(/cannot open sign-in pages/u)).toBeVisible();
    expect(button(SIGN_IN)).toBeDisabled();
    fireEvent.click(button(SIGN_IN));
    expect(sent("approve")).toHaveLength(0);
    expect(native).not.toHaveBeenCalled();

    fireEvent.click(button("Deny"));
    expect(engine.decide).toHaveBeenCalledExactlyOnceWith(approvalId, false);
  });
});
