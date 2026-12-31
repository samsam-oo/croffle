import { create } from "@bufbuild/protobuf";
import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import type { Engine } from "../connection";
import type { Item as InboxItem } from "../inbox/api";
import { openChannelApprovals } from "../shell/navigation";
import type { AskRequest, Question } from "./asking/types";
import type { AskingView } from "./asking/useAsking";
import { ChannelApprovals } from "./ChannelApprovals";
import { useLocalAction } from "./manageLocal";

const me = 3n;
const SERVER = {
  id: "0f".repeat(16),
  name: "Tracker",
  url: "https://tracker.example.com/mcp",
  bot_ids: [2],
};

/** The questions still open, as the page holds them. */
function asked(...requests: readonly AskRequest[]): AskingView {
  return {
    requests,
    missed: new Set(),
    cards: [],
    settled: true,
    reload: vi.fn(() => Promise.resolve()),
    submit: vi.fn(() => Promise.resolve()),
  };
}

function question(
  id: string,
  title: string,
  session: string,
  changes: Partial<Question> = {},
): AskRequest {
  return {
    request_id: id.repeat(32),
    session_id: session,
    bot_id: "2",
    turn: "20",
    expires_at_ms: Date.now() + 60 * 60_000,
    prompt: {
      title,
      questions: [{ id: "q", type: "text", title, ...changes }],
    },
  };
}

type Answer = readonly [status: number, body: unknown];

/** An event of a channel's request, as the engine hands it to devices. */
function logged(
  kind: string,
  approvalId: bigint,
  actorId = me,
  op = "change_mcp_oauth",
) {
  return create(EventSchema, {
    cursor: approvalId * 10n + (kind === "approval_requested" ? 0n : 1n),
    kind,
    sessionId: 0n,
    botId: 2n,
    actorId,
    approvalId,
    text: kind === "approval_requested" ? `/manage ${op}` : "",
  });
}

/**
 * The engine holds `request`, which asks for `fields` and leaves `approved`
 * to this device; answers what the page sends for it, reviews left out.
 */
function hold(
  request: { readonly op: string; readonly body?: unknown },
  fields: readonly string[],
  approved: Record<string, unknown> = {},
) {
  const sent: Record<string, unknown>[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn((_path: string, init?: RequestInit) => {
      const body =
        typeof init?.body === "string"
          ? (JSON.parse(init.body) as Record<string, unknown>)
          : {};
      const review = body["action"] === "review";
      if (!review) sent.push(body);
      const answer = review ? { request, fields } : { ok: true, ...approved };
      return Promise.resolve(new Response(JSON.stringify(answer)));
    }),
  );
  return sent;
}

/** Shows the request for `op`, and answers how to log its approval. */
function showRequest(op: string, approvalId: bigint) {
  const requested = logged("approval_requested", approvalId, me, op);
  const view = render(
    <ChannelApprovals asking={asked()} engine={engineWith([requested])} />,
  );
  return () => {
    view.rerender(
      <ChannelApprovals
        asking={asked()}
        engine={engineWith([
          requested,
          logged("approval_approved", approvalId),
        ])}
      />,
    );
  };
}

async function approve(user: UserEvent) {
  const button = () => screen.getByRole("button", { name: "Approve" });
  await waitFor(() => {
    expect(button()).toBeEnabled();
  });
  await user.click(button());
}

/** The engine holds a request to sign in to `SERVER`, answered by `approve`. */
function askToSignIn(approve: () => Promise<Answer>) {
  let waiting = true;
  let pending = true;
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string, init?: RequestInit) => {
      const body =
        typeof init?.body === "string"
          ? (JSON.parse(init.body) as Record<string, unknown>)
          : {};
      let answer: Answer = [404, { error: "not_found" }];
      if (path === "/api/mcp") {
        answer = [200, { servers: [SERVER] }];
      } else if (path === "/api/mcp/oauth") {
        pending &&= body["op"] !== "cancel";
        answer = [
          200,
          {
            ok: true,
            enabled: true,
            redirect_uri: null,
            servers: [
              { id: SERVER.id, status: "none", pending, outcome: null },
            ],
          },
        ];
      } else if (path === "/api/manage" && body["action"] === "approve") {
        waiting = false;
        answer = await approve();
      } else if (path === "/api/manage") {
        answer = waiting
          ? [
              200,
              {
                request: {
                  op: "change_mcp_oauth",
                  body: { op: "start", id: SERVER.id },
                },
                fields: [],
              },
            ]
          : [409, { error: "conflict" }];
      }
      return new Response(JSON.stringify(answer[1]), { status: answer[0] });
    }),
  );
}

async function approveSignIn(user: UserEvent) {
  const approve = () =>
    screen.getByRole("button", { name: "Approve & sign in" });
  await waitFor(() => {
    expect(approve()).toBeEnabled();
  });
  await user.click(approve());
}

const panel = () =>
  screen.queryByRole("complementary", { name: "Channel approvals" });
const close = () => screen.queryByRole("button", { name: "Close" });

afterEach(() => {
  vi.unstubAllGlobals();
});

function engineWith(events: Engine["events"]): Engine {
  return {
    status: "online",
    error: null,
    deviceId: me,
    key: "",
    bots: [],
    nodes: [],
    defaultBrowser: false,
    devices: [],
    events,
    pair: vi.fn(),
    disconnect: vi.fn(),
    send: vi.fn(() => true),
    decide: vi.fn(),
    cancel: vi.fn(() => Promise.resolve(true)),
    grant: vi.fn(),
    revoke: vi.fn(),
    createBot: vi.fn(),
    refresh: vi.fn(),
  };
}

describe("ChannelApprovals", () => {
  it("shows a hidden channel request beside the app chat and decides it normally", async () => {
    const engine = engineWith([
      create(EventSchema, {
        cursor: 7n,
        kind: "approval_requested",
        sessionId: 0n,
        botId: 2n,
        actorId: me,
        approvalId: 29n,
        text: "/run date",
      }),
      create(EventSchema, {
        cursor: 8n,
        kind: "approval_requested",
        sessionId: 44n,
        botId: 2n,
        actorId: me,
        approvalId: 30n,
        text: "/run other-session",
      }),
    ]);
    const user = userEvent.setup();
    render(<ChannelApprovals asking={asked()} engine={engine} />);

    const panel = screen.getByRole("complementary", {
      name: "Channel approvals",
    });
    // Where a click on a notification leads.
    act(openChannelApprovals);
    expect(panel).toHaveFocus();
    expect(panel).toHaveTextContent("Run command");
    expect(panel).toHaveTextContent("date");
    expect(panel).toHaveTextContent("Requested via a channel");
    expect(panel).not.toHaveTextContent("you");
    expect(panel).not.toHaveTextContent("other-session");
    expect(
      screen.getByRole("heading", { name: "Approval needed" }),
    ).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Approve" }));

    expect(engine.decide).toHaveBeenCalledExactlyOnceWith(29n, true);
  });

  it("keeps the sign-in link of a request approved here until it is closed", async () => {
    let answer: (value: Answer) => void = () => undefined;
    askToSignIn(
      () =>
        new Promise((resolve) => {
          answer = resolve;
        }),
    );
    const requested = logged("approval_requested", 41n);
    const user = userEvent.setup();
    const view = render(
      <ChannelApprovals asking={asked()} engine={engineWith([requested])} />,
    );
    await approveSignIn(user);

    // The decision is logged before the engine answers with the link.
    const decided = [requested, logged("approval_approved", 41n)];
    view.rerender(
      <ChannelApprovals asking={asked()} engine={engineWith(decided)} />,
    );
    expect(panel()).toBeInTheDocument();
    expect(close()).toBeNull();
    await act(async () => {
      answer([
        200,
        {
          ok: true,
          private: { url: "https://login.example.com/authorize?state=made-up" },
        },
      ]);
      await Promise.resolve();
    });
    expect(
      await screen.findByRole("link", {
        name: "Continue to login.example.com",
      }),
    ).toHaveAttribute(
      "href",
      "https://login.example.com/authorize?state=made-up",
    );
    expect(close()).toBeNull();

    await user.click(screen.getByRole("button", { name: "Cancel sign-in" }));
    await user.click(await screen.findByRole("button", { name: "Close" }));
    expect(panel()).toBeNull();
  });

  it("tells why a request approved here did not run", async () => {
    askToSignIn(() => Promise.resolve([503, { error: "unavailable" }]));
    const requested = logged("approval_requested", 42n);
    const user = userEvent.setup();
    const view = render(
      <ChannelApprovals asking={asked()} engine={engineWith([requested])} />,
    );
    await approveSignIn(user);
    view.rerender(
      <ChannelApprovals
        asking={asked()}
        engine={engineWith([requested, logged("approval_approved", 42n)])}
      />,
    );
    expect(
      await screen.findByRole("article", {
        name: "Tracker sign-in Not confirmed",
      }),
    ).toHaveTextContent("The engine or the provider could not finish it.");

    await user.click(await screen.findByRole("button", { name: "Close" }));
    expect(panel()).toBeNull();
  });

  it("takes the token a channel's request needs, here alone", async () => {
    const config = { provider: "discord", name: "Home" };
    const sent = hold({ op: "change_channels", body: { op: "save", config } }, [
      "token",
    ]);
    const user = userEvent.setup();
    const approved = showRequest("change_channels", 44n);
    const token = await screen.findByLabelText("Bot token");
    await user.type(token, "fake-discord-token");
    await approve(user);
    approved();
    expect(
      await screen.findByRole("article", {
        name: "Save a channel connection Done",
      }),
    ).toBeInTheDocument();
    expect(sent).toEqual([
      {
        approval_id: 44,
        action: "approve",
        values: { token: "fake-discord-token" },
      },
    ]);
    await user.click(screen.getByRole("button", { name: "Close" }));
    expect(panel()).toBeNull();
  });

  it("keeps a pairing link of a request approved here until it is hidden", async () => {
    const token = "ab".repeat(32);
    hold({ op: "pair_node" }, [], { private: { token } });
    const user = userEvent.setup();
    const approved = showRequest("pair_node", 45n);
    await approve(user);
    approved();
    expect(await screen.findByLabelText("Pairing link")).toHaveTextContent(
      `/#pair=${token}`,
    );
    expect(close()).toBeNull();
    await user.click(screen.getByRole("button", { name: "Hide" }));
    expect(panel()).not.toHaveTextContent(token);
    await user.click(screen.getByRole("button", { name: "Close" }));
    expect(panel()).toBeNull();
  });

  it("does what a channel asked of this app and tells the engine", async () => {
    const run = vi.fn();
    function Theme() {
      useLocalAction("theme", run);
      return null;
    }
    render(<Theme />);
    const local = { op: "theme", theme: "dark" };
    const sent = hold({ op: "local", body: local }, [], { local });
    const user = userEvent.setup();
    const approved = showRequest("local", 46n);
    await approve(user);
    approved();
    expect(
      await screen.findByRole("article", {
        name: "Change the theme here Done",
      }),
    ).toBeInTheDocument();
    expect(run).toHaveBeenCalledExactlyOnceWith(local);
    await waitFor(() => {
      expect(sent).toEqual([
        { approval_id: 46, action: "approve", values: {} },
        { approval_id: 46, action: "complete", applied: true },
      ]);
    });
  });

  it.each(["approval_approved", "approval_denied"])(
    "drops a request that another device ended with %s",
    async (kind) => {
      askToSignIn(() => Promise.reject(new Error("never approved here")));
      const requested = logged("approval_requested", 43n);
      const view = render(
        <ChannelApprovals asking={asked()} engine={engineWith([requested])} />,
      );
      await screen.findByRole("heading", { name: "Sign in to Tracker?" });
      view.rerender(
        <ChannelApprovals
          asking={asked()}
          engine={engineWith([requested, logged(kind, 43n, 4n)])}
        />,
      );
      expect(panel()).toBeNull();
    },
  );

  const scout = { id: 2, name: "Scout", sessionId: 10n };
  const online = () => ({ ...engineWith([]), bots: [scout] });

  it("shows and answers a hidden channel's question, not one of a chat", async () => {
    const mine = question("a", "Which city?", "0");
    const asking = asked(mine, question("b", "Which color?", "44"));
    const user = userEvent.setup();
    render(<ChannelApprovals engine={online()} asking={asking} />);
    act(openChannelApprovals);
    expect(panel()).toHaveFocus();
    expect(panel()).toHaveTextContent("Scout asks");
    expect(panel()).not.toHaveTextContent("Which color?");
    await user.type(screen.getByRole("textbox"), "Seoul");
    await user.click(screen.getByRole("button", { name: "Send answer" }));
    expect(asking.submit).toHaveBeenCalledExactlyOnceWith({
      request_id: mine.request_id,
      status: "answered",
      answers: { q: { state: "answered", value: "Seoul" } },
    });
  });

  it("keeps what was entered while offline and behind Settings", async () => {
    const asking = asked(question("a", "Which city?", "0"));
    const user = userEvent.setup();
    const offline: Engine = { ...online(), status: "offline" };
    const view = render(<ChannelApprovals engine={offline} asking={asking} />);
    await user.type(screen.getByRole("textbox"), "Seoul");
    await user.click(screen.getByRole("button", { name: "Send answer" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Not connected");
    expect(asking.submit).not.toHaveBeenCalled();
    view.rerender(<ChannelApprovals engine={offline} asking={asking} inbox />);
    expect(panel()).toBeNull();
    view.rerender(<ChannelApprovals engine={offline} asking={asking} />);
    expect(screen.getByRole("textbox")).toHaveValue("Seoul");
  });

  it("opens only the question chosen in the Inbox, until it is closed", () => {
    const first = question("a", "Which city?", "0");
    const opened: Pick<InboxItem, "kind" | "target"> = {
      kind: "question",
      target: first.request_id,
    };
    const shown = (asking: AskingView) => (
      <ChannelApprovals
        engine={online()}
        asking={asking}
        inbox
        opened={opened}
      />
    );
    const other = question("b", "Which color?", "0");
    const view = render(shown(asked(first, other)));
    const dialog = screen.getByRole("dialog", { name: "Channel approvals" });
    expect(screen.getByRole("article")).toHaveFocus();
    expect(dialog).toHaveTextContent("Which city?");
    expect(dialog).not.toHaveTextContent("Which color?");
    view.rerender(shown(asked(other)));
    expect(dialog).toHaveTextContent(
      "This question is no longer waiting for an answer.",
    );
  });

  it("shows the bot's browser in its own chat for a step only the user can do", async () => {
    window.history.replaceState(null, "", "/chats/7");
    const step = question("a", "Solve the CAPTCHA", "0", {
      type: "single_select",
      take_control: true,
      options: [
        { id: "done", label: "Done" },
        { id: "skip", label: "Skip" },
      ],
    });
    render(<ChannelApprovals engine={online()} asking={asked(step)} />);
    await userEvent.click(screen.getByRole("button", { name: "Open browser" }));
    expect(window.location.pathname).toBe("/chats/10/browser/default");
  });

  it("offers to load a question that the log tells of again", async () => {
    const asking = { ...asked(), missed: new Set([0n]) };
    render(<ChannelApprovals engine={online()} asking={asking} />);
    await userEvent.click(
      screen.getByRole("button", { name: "Retry loading the question" }),
    );
    expect(asking.reload).toHaveBeenCalledOnce();
  });
});
