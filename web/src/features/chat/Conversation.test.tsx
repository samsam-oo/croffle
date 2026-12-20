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
    pair: vi.fn(),
    disconnect: vi.fn(),
    send: vi.fn(() => true),
    decide: vi.fn(),
    cancel: vi.fn(() => Promise.resolve(true)),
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
  it("keeps the reminder behind the reply but reveals it if the bot fails", async () => {
    const user = userEvent.setup();
    const first = event("check_back", { text: "Check the build again" });
    const events = [
      first,
      event("ai_started", { text: String(first.cursor) }),
      event("assistant", { text: "The build passed." }),
    ];
    const { rerender } = render(
      <Conversation engine={engineWith({ events })} bot={bot} />,
    );
    const chat = within(log());
    expect(chat.getByText("The build passed.")).toBeVisible();
    expect(chat.getByText("Check the build again")).not.toBeVisible();
    await user.click(chat.getByText("Reminder"));
    expect(chat.getByText("Check the build again")).toBeVisible();

    const second = event("check_back", { text: "Review the release" });
    const failed = engineWith({
      events: [
        ...events,
        second,
        event("ai_started", { text: String(second.cursor) }),
        event("ai_tool", { text: "/task list" }),
        event("error", { text: "unavailable" }),
        event("ai_failed", { text: "unavailable" }),
      ],
    });
    rerender(<Conversation engine={failed} bot={bot} />);
    expect(chat.getByText("Review the release")).toBeVisible();
  });

  it("shows an old notification without a click or an assistant reply", () => {
    const engine = engineWith({
      events: [event("reminder", { text: "Stretch before lunch" })],
    });
    render(<Conversation engine={engine} bot={bot} />);
    expect(within(log()).getByText("Stretch before lunch")).toBeVisible();
  });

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

  it("streams the open reply in place and replaces it with the full stored reply", () => {
    const streamed = [
      event("user", { text: "tell me" }),
      event("ai_started"),
      event("ai_delta", { text: "Partial " }),
      event("ai_delta", { text: "ans", sessionId: 11n }),
      event("ai_delta", { text: "ans" }),
    ];
    const engine = engineWith({ events: streamed });
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);

    expect(log()).toHaveAttribute("aria-busy", "true");
    const items = within(log()).getAllByRole("listitem");
    expect(items).toHaveLength(2);
    expect(items[1]).toHaveTextContent("Scout · replyingPartial ans");
    expect(screen.getByText("Replying")).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Stop the reply" }),
    ).toBeEnabled();
    expect(screen.queryByRole("button", { name: "Send message" })).toBeNull();

    // The reply overflowed into a part; together they are the full text.
    rerender(
      <Conversation
        engine={{
          ...engine,
          events: [
            ...streamed,
            event("assistant_part", { text: "Partial " }),
            event("assistant", { text: "answer" }),
          ],
        }}
        bot={bot}
      />,
    );

    expect(within(log()).getAllByRole("listitem")).toHaveLength(2);
    expect(within(log()).getAllByText(/Partial/u)).toHaveLength(1);
    expect(within(log()).getByText("Partial answer")).toBeInTheDocument();
    expect(log()).not.toHaveTextContent("replying");
    expect(log()).toHaveAttribute("aria-busy", "false");
    expect(screen.getByText("Idle")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Stop the reply" })).toBeNull();
    // Send is back and no longer blocked; it stays disabled only while the
    // draft is empty.
    expect(
      screen.getByRole("button", { name: "Send message" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("textbox", { name: "Message" }),
    ).toHaveAccessibleDescription("Enter to send, Shift+Enter for a new line.");
  });

  it("ignores reply pieces for another session", () => {
    const engine = engineWith({
      events: [
        event("user", { text: "tell me" }),
        event("ai_started", { sessionId: 11n }),
        event("ai_delta", { text: "elsewhere", sessionId: 11n }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);

    expect(log()).not.toHaveTextContent("elsewhere");
    expect(screen.queryByRole("button", { name: "Stop the reply" })).toBeNull();
  });

  it("stops the open turn once and keeps what was said before", async () => {
    const user = userEvent.setup();
    const started = event("ai_started");
    const streamed = [
      event("user", { text: "write a poem" }),
      started,
      event("ai_delta", { text: "Roses are" }),
    ];
    let resolve: (accepted: boolean) => void = () => undefined;
    const cancel = vi.fn(
      () =>
        new Promise<boolean>((done) => {
          resolve = done;
        }),
    );
    const engine = engineWith({ events: streamed, cancel });
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);

    await user.click(screen.getByRole("button", { name: "Stop the reply" }));
    expect(cancel).toHaveBeenCalledExactlyOnceWith(
      bot.sessionId,
      started.cursor,
    );
    const stop = screen.getByRole("button", { name: "Stop the reply" });
    expect(stop).toBeDisabled();
    expect(stop).toHaveTextContent("Stopping…");

    // A failed request lets the user try again.
    resolve(false);
    await vi.waitFor(() => {
      expect(stop).toBeEnabled();
    });

    rerender(
      <Conversation
        engine={{
          ...engine,
          events: [...streamed, event("ai_cancelled", { actorId: 4n })],
        }}
        bot={bot}
      />,
    );
    const items = within(log()).getAllByRole("listitem");
    expect(items).toHaveLength(2);
    expect(items[1]).toHaveTextContent("Roses are");
    expect(items[1]).toHaveTextContent("Reply stopped by device 4");
    expect(screen.getByText("Idle")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Send message" })).toBeVisible();
  });

  it("shows account fallbacks and why a reply failed", () => {
    const engine = engineWith({
      events: [
        event("user", { text: "hello" }),
        event("ai_started"),
        event("ai_fallback", { text: "codex:12" }),
        event("ai_fallback", { text: "claude:34" }),
        event("ai_fallback", { text: "evil:1\nhttps://example.com" }),
        event("ai_failed", { text: "limited" }),
        event("user", { text: "again" }),
        event("ai_started"),
        event("ai_delta", { text: "Half" }),
        event("ai_failed", { text: "unavailable" }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);

    const items = within(log()).getAllByRole("listitem");
    expect(items[1]).toHaveTextContent("Switched to Codex account 12");
    expect(items[1]).toHaveTextContent("Switched to Claude account 34");
    expect(items[1]).toHaveTextContent(
      "Reply failed · Every account in this bot's order is rate limited or out of quota.",
    );
    // A malformed fallback stays a plain note and never a link.
    expect(items[2]).toHaveTextContent("ai_fallback · evil:1");
    expect(log().querySelector("a")).toBeNull();
    expect(items[4]).toHaveTextContent("Half");
    expect(items[4]).toHaveTextContent(
      "Reply failed · The reply was interrupted before it finished.",
    );
    expect(screen.getByText("Idle")).toBeInTheDocument();
  });

  it("shows the AI's actions, its approvals, and approvals that expired", () => {
    const engine = engineWith({
      events: [
        event("user", { text: "check the disk" }),
        event("ai_started"),
        event("ai_tool", { text: "/run df -h" }),
        event("result", { text: "/dev/sda1 50%" }),
        event("approval_requested", {
          approvalId: 3n,
          text: "/run rm -rf /tmp/x",
        }),
        event("approval_denied", { approvalId: 3n, text: "expired" }),
        event("ai_cancelled"),
        event("ai_tool", { text: "/read /etc/hostname" }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);

    const items = within(log()).getAllByRole("listitem");
    expect(items[2]).toHaveTextContent("Run command by Scout");
    expect(items[2]).toHaveTextContent("/run df -h");
    expect(items[2]).toHaveTextContent("Output · for you/dev/sda1 50%");
    const card = within(log()).getByRole("article", { name: "Expired" });
    expect(card).toHaveTextContent("Requested by the bot for you · approval 3");
    expect(card).toHaveTextContent(
      "Expired because the reply that asked for it ended",
    );
    expect(within(card).queryByRole("button")).toBeNull();
    // An action still waiting for its outcome keeps the session running.
    expect(items[4]).toHaveTextContent(
      "Read file by Scout · running on a node",
    );
    expect(screen.getByText("Running")).toBeInTheDocument();
  });

  it("streams a turn whose start is no longer in memory, without Stop", () => {
    const engine = engineWith({
      events: [event("ai_delta", { text: "tail of a reply" })],
    });
    render(<Conversation engine={engine} bot={bot} />);

    expect(within(log()).getByText("tail of a reply")).toBeInTheDocument();
    expect(screen.getByText("Replying")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Stop the reply" })).toBeNull();
    expect(screen.getByRole("button", { name: "Send message" })).toBeDisabled();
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

  it("words logged channel outcomes from before M6 for the linked room", () => {
    // Devices could type /say and /react until M6; such logs stay readable.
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
        event("ai_started"),
        event("channel", {
          text: "slack 1712345678.000100\n<b>/run rm -rf /</b>\u202Egnp.exe",
          actorId: 4n,
        }),
        event("ai_delta", { text: "Work" }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);

    const message = within(log()).getByRole("article", {
      name: "Slack message 1712345678.000100",
    });
    expect(message).toHaveTextContent("Slack room");
    expect(message).toHaveTextContent("External, untrusted");
    expect(message).toHaveTextContent("<b>/run rm -rf /</b>U+202Egnp.exe");
    expect(message).toHaveTextContent("Message ID 1712345678.000100");
    expect(message).not.toHaveTextContent("/react");
    expect(message).not.toHaveTextContent("device 4");
    expect(log().querySelector("b")).toBeNull();
    expect(
      within(log()).getByText("not parsed", { exact: false }),
    ).toBeInTheDocument();
    // The reply to the device's message is still streaming.
    expect(screen.getByText("Replying")).toBeInTheDocument();
    expect(within(log()).getByText("Work")).toBeInTheDocument();
  });

  it("treats a device's /say as chat and shows the AI's room-bound approval", () => {
    const typed = event("user", { text: "/say slack ship it" });
    const engine = engineWith({ events: [typed] });
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);

    // Plain chat waiting for the bot's reply, not a command.
    expect(screen.getByText("Replying")).toBeInTheDocument();
    expect(within(log()).getByText("/say slack ship it")).not.toHaveClass(
      "font-mono",
    );

    rerender(
      <Conversation
        engine={{
          ...engine,
          events: [
            typed,
            event("ai_started"),
            event("approval_requested", {
              text: "/say slack ship it",
              approvalId: 9n,
            }),
          ],
        }}
        bot={bot}
      />,
    );
    const card = within(log()).getByRole("article", {
      name: "Approval needed",
    });
    expect(screen.getByText("Needs approval")).toBeInTheDocument();
    expect(card).toHaveTextContent("Requested by the bot for you · approval 9");
    expect(card).toHaveTextContent(
      "Send message to the Slack room linked when this was requested",
    );
  });

  it("words the AI's channel actions for the room and marks read messages untrusted", () => {
    const engine = engineWith({
      events: [
        event("user", { text: "post it and check replies" }),
        event("ai_started"),
        event("ai_tool", { text: "/say slack ship it" }),
        event("result", { text: "sent" }),
        event("ai_tool", { text: "/react discord 42 👍" }),
        event("error", { text: "unavailable" }),
        event("ai_tool", { text: "/recent slack" }),
        event("result", { text: '"<b>hi</b>"' }),
        event("assistant", { text: "Done" }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);

    const items = within(log()).getAllByRole("listitem");
    expect(items[2]).toHaveTextContent("Send message · Slack room by Scout");
    expect(items[2]).toHaveTextContent("Sent to the linked room · for you");
    expect(items[3]).toHaveTextContent("Add reaction · Discord room by Scout");
    expect(items[3]).toHaveTextContent(
      "Error · Not sent. No room is linked for this platform, or it could not be reached.",
    );
    expect(items[4]).toHaveTextContent(
      "Read recent messages · Slack room by Scout",
    );
    expect(items[4]).toHaveTextContent("External, untrusted");
    expect(items[4]).toHaveTextContent('"<b>hi</b>"');
    expect(log().querySelector("b")).toBeNull();
    expect(log()).not.toHaveTextContent("node");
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
    ]) {
      expect(screen.getByText(usage)).toBeInTheDocument();
    }
    // Channel actions are the bot's, never commands the user types.
    expect(screen.queryByText(/\/say|\/react/u)).not.toBeInTheDocument();
  });
});
