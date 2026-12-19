import { create } from "@bufbuild/protobuf";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import type { Bot, ChatEvent, Engine } from "../connection";
import { Conversation } from "./Conversation";

const SELF = 3n;
const bot: Bot = { id: 1, name: "Scout", sessionId: 10n };

let cursor = 0n;

function event(
  kind: string,
  fields: {
    text?: string;
    actorId?: bigint;
    approvalId?: bigint;
    sessionId?: bigint;
  } = {},
): ChatEvent {
  cursor += 1n;
  return create(EventSchema, {
    cursor,
    kind,
    botId: 1n,
    sessionId: fields.sessionId ?? bot.sessionId,
    text: fields.text ?? "",
    approvalId: fields.approvalId ?? 0n,
    actorId: fields.actorId ?? SELF,
  });
}

function engineWith(overrides: Partial<Engine> = {}): Engine {
  return {
    status: "online",
    error: null,
    deviceId: SELF,
    key: "",
    bots: [bot],
    nodes: [],
    devices: [
      { id: 3, kind: "device", revoked: false },
      { id: 4, kind: "device", revoked: false },
      { id: 5, kind: "device", revoked: true },
    ],
    events: [],
    stream: null,
    pair: vi.fn(),
    disconnect: vi.fn(),
    send: vi.fn(() => true),
    decide: vi.fn(),
    grant: vi.fn(),
    revoke: vi.fn(),
    createBot: vi.fn(),
    refresh: vi.fn(),
    ...overrides,
  };
}

function log() {
  return screen.getByRole("log", { name: "Conversation with Scout" });
}

describe("Conversation", () => {
  it("shows the session's messages from every device as plain text", () => {
    const engine = engineWith({
      events: [
        event("bot", { text: "Scout", sessionId: 0n }),
        event("session"),
        event("user", { text: "<b>hello</b>" }),
        event("assistant", { text: "hi\nthere" }),
        event("user", { text: "from the phone", actorId: 4n }),
        event("user", { text: "other bot", sessionId: 11n }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);

    const items = within(log()).getAllByRole("listitem");
    expect(items).toHaveLength(3);
    expect(items[0]).toHaveTextContent("You<b>hello</b>");
    expect(log().querySelector("b")).toBeNull();
    expect(items[1]).toHaveTextContent("Scouthi there");
    expect(items[2]).toHaveTextContent("From device 4from the phone");
    expect(log()).not.toHaveTextContent("other bot");
  });

  it("streams the open reply once and replaces it with the stored reply", () => {
    const user = event("user", { text: "tell me" });
    const engine = engineWith({
      events: [user],
      stream: { sessionId: bot.sessionId, text: "Partial ans" },
    });
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);

    expect(log()).toHaveAttribute("aria-busy", "true");
    expect(within(log()).getByText("Partial ans")).toBeInTheDocument();
    expect(screen.getByText("Replying")).toBeInTheDocument();

    // The stored reply arrives while the stream has not been cleared yet.
    rerender(
      <Conversation
        engine={{
          ...engine,
          events: [user, event("assistant", { text: "Partial answer" })],
        }}
        bot={bot}
      />,
    );

    expect(within(log()).getAllByText(/Partial/u)).toHaveLength(1);
    expect(within(log()).getByText("Partial answer")).toBeInTheDocument();
    expect(log()).toHaveAttribute("aria-busy", "false");
    expect(screen.getByText("Idle")).toBeInTheDocument();
  });

  it("ignores a stream for another session", () => {
    const engine = engineWith({
      events: [event("user", { text: "tell me" })],
      stream: { sessionId: 11n, text: "elsewhere" },
    });
    render(<Conversation engine={engine} bot={bot} />);

    expect(log()).not.toHaveTextContent("elsewhere");
  });

  it("links an approval to who asked, who decided, and the result", async () => {
    const user = userEvent.setup();
    const request = [
      event("user", { text: "/run rm -f build.log", actorId: 4n }),
      event("approval_requested", {
        text: "/run rm -f build.log",
        approvalId: 9n,
        actorId: 4n,
      }),
    ];
    const engine = engineWith({ events: request });
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);

    const card = screen.getByRole("article", { name: "Approval needed" });
    expect(card).toHaveTextContent("Requested by device 4 · approval 9");
    expect(card).toHaveTextContent("Run command on any online node");
    expect(card).toHaveTextContent("rm -f build.log");
    expect(screen.getByText("Needs approval")).toBeInTheDocument();

    await user.click(within(card).getByRole("button", { name: "Approve" }));

    expect(engine.decide).toHaveBeenCalledExactlyOnceWith(9n, true);
    expect(card).toHaveFocus();
    expect(
      within(card).getByRole("button", { name: "Approve" }),
    ).toBeDisabled();
    expect(within(card).getByRole("button", { name: "Deny" })).toBeDisabled();

    const approved = [
      ...request,
      event("approval_approved", { approvalId: 9n, actorId: 5n }),
    ];
    rerender(
      <Conversation engine={{ ...engine, events: approved }} bot={bot} />,
    );
    const running = screen.getByRole("article", { name: "Approved" });
    expect(running).toHaveTextContent(
      "Approved by device 5 (revoked) · running on a node",
    );
    expect(within(running).queryByRole("button")).not.toBeInTheDocument();
    expect(screen.getByText("Running")).toBeInTheDocument();

    rerender(
      <Conversation
        engine={{
          ...engine,
          events: [
            ...approved,
            event("result", {
              text: "removed\n[exit status 0]",
              approvalId: 9n,
              actorId: 5n,
            }),
          ],
        }}
        bot={bot}
      />,
    );
    const done = screen.getByRole("article", { name: "Approved" });
    expect(done).toHaveTextContent("Output · for device 5 (revoked)");
    expect(done).toHaveTextContent("[exit status 0]");
    expect(done).not.toHaveTextContent("running on a node");
    expect(within(log()).getAllByRole("listitem")).toHaveLength(2);
  });

  it("shows a denial by this device and no output", async () => {
    const user = userEvent.setup();
    const request = event("approval_requested", {
      text: "/read@2 .env",
      approvalId: 4n,
    });
    const engine = engineWith({ events: [request] });
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);

    await user.click(screen.getByRole("button", { name: "Deny" }));
    expect(engine.decide).toHaveBeenCalledExactlyOnceWith(4n, false);

    rerender(
      <Conversation
        engine={{
          ...engine,
          events: [request, event("approval_denied", { approvalId: 4n })],
        }}
        bot={bot}
      />,
    );
    const card = screen.getByRole("article", { name: "Denied" });
    expect(card).toHaveTextContent("Requested by you");
    expect(card).toHaveTextContent("Read file on node 2");
    expect(card).toHaveTextContent("Denied by you");
    expect(within(card).queryByRole("button")).not.toBeInTheDocument();
  });

  it("allows a decision again after the connection was lost", async () => {
    const user = userEvent.setup();
    const engine = engineWith({
      events: [
        event("approval_requested", { text: "/run sudo ls", approvalId: 2n }),
      ],
    });
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);

    await user.click(screen.getByRole("button", { name: "Approve" }));
    expect(screen.getByRole("button", { name: "Approve" })).toBeDisabled();

    rerender(
      <Conversation engine={{ ...engine, status: "offline" }} bot={bot} />,
    );
    expect(screen.getByRole("button", { name: "Approve" })).toBeDisabled();

    rerender(<Conversation engine={engine} bot={bot} />);
    expect(screen.getByRole("button", { name: "Approve" })).toBeEnabled();
  });

  it("reveals hidden characters in an action awaiting approval", () => {
    const engine = engineWith({
      events: [
        event("approval_requested", {
          text: "/write notes\u202Etxt.sh\nr\u200Dm -rf .",
          approvalId: 1n,
        }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);

    const card = screen.getByRole("article", { name: "Approval needed" });
    expect(card).toHaveTextContent("Write file on any online node");
    expect(card).toHaveTextContent("notesU+202Etxt.sh");
    expect(card).toHaveTextContent("rU+200Dm -rf .");
    expect(card).toHaveTextContent("Contains hidden characters");
  });

  it("shows results of allowed actions and readable errors", () => {
    const engine = engineWith({
      events: [
        event("user", { text: "/run printf ok" }),
        event("result", { text: "ok\n[exit status 0]" }),
        event("user", { text: "/run@9 ls" }),
        event("error", { text: "unavailable" }),
        event("user", { text: "/run pwd" }),
        event("result", { text: "" }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);

    const items = within(log()).getAllByRole("listitem");
    expect(items[1]).toHaveTextContent("Output · for you");
    expect(items[1]?.querySelector("pre")).toHaveTextContent(
      "ok [exit status 0]",
    );
    expect(items[3]).toHaveTextContent(
      "Error · Unavailable. No reply came back, or no online node has the needed scope.",
    );
    expect(items[5]).toHaveTextContent("No output");
  });

  it("words channel outcomes for the linked room, not for nodes", () => {
    const engine = engineWith({
      events: [
        event("user", { text: "/say slack ship it" }),
        event("result", { text: "sent" }),
        event("user", { text: "/react discord 42 👍" }),
        event("error", { text: "unavailable" }),
        event("user", { text: "/say telegram hi" }),
        event("approval_requested", {
          text: "/say telegram hi",
          approvalId: 7n,
        }),
        event("approval_approved", { approvalId: 7n, actorId: 4n }),
        event("error", { text: "conflict", approvalId: 7n }),
        event("user", { text: "/run ls" }),
        event("error", { text: "conflict" }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);

    const items = within(log()).getAllByRole("listitem");
    expect(items[1]).toHaveTextContent("Sent to the linked room · for you");
    expect(items[3]).toHaveTextContent(
      "Error · Not sent. No room is linked for this platform, or it could not be reached.",
    );
    expect(items[5]).toHaveTextContent(
      "Error · Not sent. The linked room changed since the approval.",
    );
    expect(items[7]).toHaveTextContent(
      "Error · Another turn or decision got there first.",
    );
    expect(log()).not.toHaveTextContent("node");
  });

  it("sends with Enter, keeps Shift+Enter lines, and clears only when accepted", async () => {
    const user = userEvent.setup();
    const send = vi.fn().mockReturnValueOnce(false).mockReturnValue(true);
    render(<Conversation engine={engineWith({ send })} bot={bot} />);

    const field = screen.getByRole("textbox", { name: "Message" });
    const button = screen.getByRole("button", { name: "Send message" });
    expect(button).toBeDisabled();

    await user.type(field, "/write a.txt{Shift>}{Enter}{/Shift}body");
    expect(field).toHaveValue("/write a.txt\nbody");

    await user.keyboard("{Enter}");
    expect(send).toHaveBeenLastCalledWith(bot.sessionId, "/write a.txt\nbody");
    expect(field).toHaveValue("/write a.txt\nbody");
    expect(field).toHaveAccessibleDescription(
      "Not sent. Check the connection and try again.",
    );

    await user.click(button);
    expect(send).toHaveBeenCalledTimes(2);
    expect(field).toHaveValue("");
    expect(field).toHaveAccessibleDescription(
      "Enter to send, Shift+Enter for a new line.",
    );
  });

  it("blocks sending while offline, during a reply, and over the size limit", async () => {
    const user = userEvent.setup();
    const engine = engineWith({ status: "offline" });
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);

    const field = screen.getByRole("textbox", { name: "Message" });
    await user.type(field, "draft{Enter}");
    expect(engine.send).not.toHaveBeenCalled();
    expect(field).toHaveValue("draft");
    expect(field).toHaveAccessibleDescription(
      "Offline. You can send once the engine reconnects.",
    );

    rerender(
      <Conversation
        engine={{ ...engine, status: "online", events: [event("user")] }}
        bot={bot}
      />,
    );
    expect(field).toHaveAccessibleDescription(
      "Wait for the reply to finish before sending.",
    );
    expect(screen.getByRole("button", { name: "Send message" })).toBeDisabled();

    rerender(
      <Conversation engine={{ ...engine, status: "online" }} bot={bot} />,
    );
    await user.clear(field);
    await user.click(field);
    await user.paste("é".repeat(8193));
    expect(field).toHaveAttribute("aria-invalid", "true");
    expect(field).toHaveAccessibleDescription(
      "Too long: 16386 of 16384 bytes.",
    );
    expect(screen.getByRole("button", { name: "Send message" })).toBeDisabled();
  });

  it("shows linked-room messages as external text that never ends a turn", () => {
    const engine = engineWith({
      events: [
        event("channel", { text: "discord bad id\nnot parsed" }),
        event("user", { text: "summarize" }),
        event("channel", {
          text: "slack 1712345678.000100\n<b>/run rm -rf /</b>\u202Egnp.exe",
          actorId: 4n,
        }),
      ],
      stream: { sessionId: bot.sessionId, text: "Work" },
    });
    render(<Conversation engine={engine} bot={bot} />);

    const message = within(log()).getByRole("article", {
      name: "Slack message 1712345678.000100",
    });
    expect(message).toHaveTextContent("Slack room");
    expect(message).toHaveTextContent("External, untrusted");
    expect(message).toHaveTextContent("<b>/run rm -rf /</b>U+202Egnp.exe");
    expect(message).toHaveTextContent("/react slack 1712345678.000100 <emoji>");
    expect(message).not.toHaveTextContent("device 4");
    expect(log().querySelector("b")).toBeNull();
    expect(
      within(log()).getByText("not parsed", { exact: false }),
    ).toBeInTheDocument();
    // The reply to the device's message is still streaming.
    expect(screen.getByText("Replying")).toBeInTheDocument();
    expect(within(log()).getByText("Work")).toBeInTheDocument();
  });

  it("runs /say like a command and shows its room-bound approval", () => {
    const engine = engineWith({
      events: [
        event("user", { text: "/say slack ship it" }),
        event("approval_requested", {
          text: "/say slack ship it",
          approvalId: 9n,
        }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);

    expect(screen.getByText("Needs approval")).toBeInTheDocument();
    expect(
      screen.getByText(/to the Slack room linked when this was requested/u),
    ).toBeInTheDocument();
    expect(screen.getByText("Send message")).toBeInTheDocument();
  });

  it("toggles command help for /run, /read, /write, and @node", async () => {
    const user = userEvent.setup();
    render(
      <Conversation
        engine={engineWith({ events: [event("user", { text: "hi" })] })}
        bot={bot}
      />,
    );

    const toggle = screen.getByRole("button", { name: "Command help" });
    expect(toggle).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByText("/run <command>")).not.toBeInTheDocument();

    await user.click(toggle);
    expect(toggle).toHaveAttribute("aria-expanded", "true");
    for (const usage of [
      "/run <command>",
      "/read <path>",
      "/write <path>",
      "/run@<node-id> …",
      "/say <platform> <text>",
      "/react <platform> <message-id> <emoji>",
    ]) {
      expect(screen.getByText(usage)).toBeInTheDocument();
    }
  });
});
