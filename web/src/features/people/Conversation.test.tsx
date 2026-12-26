import { act, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";

import { openOptions, pickOption } from "../../test/select";
import { Conversation } from "./Conversation";
import { Delegation } from "./Delegation";
import { Inbox } from "./Inbox";
import { Room } from "./Room";
import type { Contact, Local, Message, Pending, RoomProps } from "./types";

const local: Local = {
  me: "lea",
  bot_id: 1,
  rules: "Only share meeting times.",
  revision: 1,
  room: {
    id: "room",
    title: "Weekend",
    host: "lea",
    status: "active",
    members: [
      { id: "lea", name: "Lea", bot: "Echo", allow_bots: true },
      { id: "kai", name: "Kai", bot: "Scout", allow_bots: true },
      { id: "ben", name: "Ben", bot: "Owl", allow_bots: false },
    ],
    messages: [],
  },
};

const pending: Pending = {
  room: "room",
  request: "first",
  question: "When is lunch?",
  requester: "kai",
  via_bot: true,
  draft: "Maybe noon.",
  rule: "Share lunch plans.",
};

const question: Message = {
  id: "question",
  author: "lea",
  kind: "message",
  target: "kai",
  reply_to: null,
  text: "What day works?",
  via_bot: true,
};
const offer: Message = {
  id: "offer",
  author: "kai",
  kind: "offer",
  target: null,
  reply_to: question.id,
  text: "Shall I ask?",
  via_bot: true,
};

function setup() {
  const run = vi.fn<RoomProps["run"]>().mockResolvedValue({});
  return {
    user: userEvent.setup(),
    props: { run, local, busy: false, pending: [pending] },
  };
}

describe("Shared conversation", () => {
  it("keeps a private brief out of human messages and honors each destination's bot opt-in", async () => {
    const { user, props } = setup();
    render(<Conversation {...props} />);
    expect(
      screen.getByText(/Visible to everyone/).parentElement,
    ).toHaveTextContent("Ben + bot Owl");
    expect(screen.queryByText(pending.draft)).not.toBeInTheDocument();
    await user.type(screen.getByRole("textbox"), "Hello{Enter}");
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "send",
      room: "room",
      target: null,
      via_bot: false,
      text: "Hello",
    });
    const select = screen.getByRole("combobox");
    const options = await openOptions(user, select);
    expect(options.map((o) => o.textContent)).not.toContain("Ask Echo (Lea)");
    await pickOption(user, select, "Ask Scout (Kai)");
    await user.click(
      screen.getByRole("checkbox", { name: /Ask through my bot, Echo/ }),
    );
    await user.type(
      screen.getByRole("textbox", { name: "Private brief" }),
      "Avoid Tuesday",
    );
    await user.click(screen.getByRole("button", { name: "Review" }));
    expect(props.run).toHaveBeenCalledTimes(1);
    expect(screen.getByRole("log")).not.toHaveTextContent("Avoid Tuesday");
    props.run.mockRejectedValueOnce(new Error("offline"));
    await user.click(screen.getByRole("button", { name: "Confirm and ask" }));
    expect(props.run).toHaveBeenLastCalledWith({
      op: "send",
      room: "room",
      target: "kai",
      via_bot: true,
      text: "Avoid Tuesday",
    });
    expect(screen.getByRole("textbox")).toHaveValue("Avoid Tuesday");
    await user.click(screen.getByRole("checkbox"));
    expect(screen.getByRole("textbox")).toHaveValue("");
    await pickOption(user, select, "Ask Owl (Ben)");
    expect(screen.queryByRole("checkbox")).not.toBeInTheDocument();
    await user.type(screen.getByRole("textbox"), "Free today?{Enter}");
    expect(props.run).toHaveBeenLastCalledWith({
      op: "send",
      room: "room",
      target: "ben",
      via_bot: false,
      text: "Free today?",
    });
  });

  it("opens a local bot DM addressed to that bot but lets the person message the whole chat instead", async () => {
    const { props, user } = setup();
    const dm = {
      ...local,
      local: true,
      bot_id: null,
      room: {
        ...local.room,
        members: [
          { id: "lea", name: "Lea", bot: null, allow_bots: false },
          { id: "kai", name: "Kai", bot: "Scout", allow_bots: true },
        ],
      },
    };
    render(<Conversation {...props} local={dm} />);
    await user.type(
      screen.getByRole("textbox", { name: "Question for the bot" }),
      "Free this weekend?{Enter}",
    );
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "send",
      room: "room",
      target: "kai",
      via_bot: false,
      text: "Free this weekend?",
    });
    await pickOption(
      user,
      screen.getByRole("combobox"),
      "Everyone (no bot reply)",
    );
    await user.type(screen.getByRole("textbox"), "Thanks!{Enter}");
    expect(props.run).toHaveBeenLastCalledWith({
      op: "send",
      room: "room",
      target: null,
      via_bot: false,
      text: "Thanks!",
    });
  });

  it("never turns a delegation into a public draft when switching away during review", async () => {
    const { props, user } = setup();
    const dm = {
      ...local,
      local: true,
      room: { ...local.room, members: local.room.members.slice(0, 2) },
    };
    render(<Conversation {...props} local={dm} />);
    await user.type(
      screen.getByRole("textbox", { name: "Private brief" }),
      "Avoid Tuesday{Enter}",
    );
    expect(props.run).not.toHaveBeenCalled();
    await user.click(screen.getByRole("checkbox"));
    expect(screen.getByRole("textbox")).toHaveValue("");
    expect(screen.queryByText("Avoid Tuesday")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Send" })).toBeDisabled();
  });

  it("keeps private cards out of the thread and preserves the public draft during a review", async () => {
    const { props, user } = setup();
    function Chat() {
      const [review, setReview] = useState(false);
      return (
        <Room {...props} inbox={review} onReview={setReview} submit={vi.fn()} />
      );
    }
    render(<Chat />);
    const message = screen.getByRole("textbox", { name: "Message everyone" });
    await user.type(message, "Public note");
    expect(screen.queryByDisplayValue(pending.draft)).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: /Private requests/ }));
    expect(screen.getByDisplayValue(pending.draft)).toBeInTheDocument();
    expect(screen.getByRole("log")).not.toHaveTextContent(pending.question);
    await user.click(screen.getByRole("button", { name: "Decline" }));
    expect(message).toHaveValue("Public note");
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "resolve",
      action: "decline",
      room: "room",
      request: "first",
      text: "",
      rule: "",
    });
  });

  it("keeps unsent text bound to its room and blocks oversized UTF-8 messages", async () => {
    const { props, user } = setup();
    const { rerender } = render(<Conversation {...props} />);
    fireEvent.change(screen.getByRole("textbox"), {
      target: { value: "日".repeat(1400) },
    });
    expect(screen.getByRole("alert")).toHaveTextContent("4,096");
    await user.click(screen.getByRole("button", { name: "Send" }));
    expect(props.run).not.toHaveBeenCalled();
    rerender(
      <Conversation
        {...props}
        local={{ ...local, room: { ...local.room, id: "other" } }}
      />,
    );
    expect(screen.getByRole("textbox")).toHaveValue("");
  });

  it("opens an offer that arrives after the room does, without sending anything or refocusing on a poll", () => {
    const { props } = setup();
    const { rerender } = render(<Conversation {...props} message={offer.id} />);
    const messages = [
      question,
      offer,
      { ...question, id: "newer", text: "Another question" },
    ];
    const current = { ...local, room: { ...local.room, messages } };
    rerender(<Conversation {...props} local={current} message={offer.id} />);
    expect(document.activeElement).toHaveTextContent("Yes, ask");
    expect(document.activeElement).not.toHaveTextContent("Another question");
    const field = screen.getByRole("textbox");
    field.focus();
    const updated = {
      ...local,
      room: {
        ...local.room,
        messages: [...messages, { ...question, id: "newest" }],
      },
    };
    rerender(<Conversation {...props} local={updated} message={offer.id} />);
    expect(field).toHaveFocus();
    expect(props.run).not.toHaveBeenCalled();
  });

  it("only the original requester's owner can decide a specific offer, including one from delegation", async () => {
    const { user, props } = setup();
    const messages: Message[] = [
      question,
      { ...question, id: "other", author: "ben", text: "Is Friday good?" },
      offer,
      { ...offer, id: "theirs", reply_to: "other" },
    ];
    const room = { ...local.room, messages };
    const { rerender } = render(
      <Conversation {...props} local={{ ...local, room }} />,
    );
    const log = screen.getByRole("log");
    expect(log).toHaveTextContent("Bot Echo · Lea (yours)");
    expect(log).toHaveTextContent("Bot Scout · Kai");
    expect(props.run).not.toHaveBeenCalled();
    props.run.mockRejectedValueOnce(new Error("offline"));
    await user.click(screen.getByRole("button", { name: "No, cancel" }));
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "cancel",
      room: "room",
      offer: "offer",
    });
    await user.click(screen.getByRole("button", { name: "Yes, ask" }));
    expect(props.run).toHaveBeenLastCalledWith({
      op: "confirm",
      room: "room",
      offer: "offer",
    });
    const confirm: Message = {
      ...offer,
      id: "yes",
      author: "lea",
      kind: "confirm",
      reply_to: "offer",
      text: "Please ask.",
      via_bot: false,
    };
    rerender(
      <Conversation
        {...props}
        local={{
          ...local,
          room: { ...room, messages: [...messages, confirm] },
        }}
      />,
    );
    expect(
      screen.queryByRole("button", { name: "Yes, ask" }),
    ).not.toBeInTheDocument();
    expect(log).toHaveTextContent(/Waiting for .*Kai to reply/u);
    rerender(
      <Conversation
        {...props}
        local={{ ...local, room: { ...room, status: "closed" } }}
      />,
    );
    expect(screen.getByRole("status")).toHaveTextContent("Room closed");
    expect(screen.queryByRole("button")).not.toBeInTheDocument();
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    expect(log).toHaveTextContent(question.text);
    expect(log).not.toHaveTextContent("Waiting for");
  });
});

describe("Delegation in a private bot chat", () => {
  const friend: Contact = {
    id: "kai",
    username: "kai",
    name: "Kai",
    status: "",
    avatar: "",
    relation: "friend",
    bots: [
      { id: 1, name: "Scout", allow_bots: true },
      { id: 2, name: "Owl", allow_bots: false },
    ],
    sharing: [{ bot_id: 1, allow_bots: false, rules: "Only free times" }],
  };

  function direct() {
    const { props, user } = setup();
    return {
      user,
      props: {
        botId: 1,
        botName: "Echo",
        contacts: [friend, { ...friend, id: "ben", username: "ben" }],
        rooms: [],
        busy: false,
        chat: vi
          .fn<(user: string, bot: number, via: number) => Promise<string>>()
          .mockResolvedValue("room"),
        run: props.run,
      },
    };
  }

  it("sends nothing until confirmed, then shows only this bot’s delegated chains and follows the exact offer", async () => {
    const { user, props } = direct();
    const { rerender } = render(<Delegation {...props} />);
    await user.click(
      screen.getByRole("button", { name: "Ask a friend’s bot" }),
    );
    const select = screen.getByRole("combobox");
    const options = await openOptions(user, select);
    expect(options.map((o) => o.textContent)).not.toContain("Owl (@kai)");
    await pickOption(user, select, "Scout (@kai)");
    await user.type(screen.getByRole("textbox"), "Avoid Tuesday{Enter}");
    expect(props.chat).not.toHaveBeenCalled();
    expect(props.run).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Confirm and ask" }));
    expect(props.chat).toHaveBeenCalledExactlyOnceWith("kai", 1, 1);
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "send",
      room: "room",
      text: "Avoid Tuesday",
      target: "kai",
      via_bot: true,
    });
    expect(screen.getByRole("textbox")).toHaveValue("");
    const unrelated = {
      ...question,
      id: "another",
      via_bot: false,
      text: "Other question",
    };
    const dm = {
      ...local,
      local: true,
      room: {
        ...local.room,
        members: local.room.members.slice(0, 2),
        messages: [question, unrelated, offer],
      },
    };
    const other = {
      ...dm,
      bot_id: 2,
      room: {
        ...dm.room,
        id: "other",
        messages: [{ ...question, text: "Another bot" }],
      },
    };
    rerender(<Delegation {...props} rooms={[dm, other]} />);
    expect(screen.getByText(question.text)).toBeInTheDocument();
    expect(screen.queryByText(unrelated.text)).not.toBeInTheDocument();
    expect(screen.queryByText("Another bot")).not.toBeInTheDocument();
    expect(screen.queryByText("Avoid Tuesday")).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Yes, ask" }));
    expect(props.run).toHaveBeenLastCalledWith({
      op: "confirm",
      room: "room",
      offer: "offer",
    });
    const confirm: Message = {
      ...question,
      id: "yes",
      kind: "confirm",
      reply_to: offer.id,
      target: null,
      via_bot: false,
      text: "Please ask.",
    };
    const answer: Message = {
      ...offer,
      id: "answer",
      kind: "decision",
      reply_to: confirm.id,
      text: "Wednesday works.",
    };
    const room = {
      ...dm.room,
      messages: [...dm.room.messages, confirm, answer],
    };
    rerender(<Delegation {...props} rooms={[{ ...dm, room }]} />);
    expect(screen.getByText(answer.text)).toBeInTheDocument();
    expect(screen.queryByText(offer.text)).not.toBeInTheDocument();
  });

  it("discards the brief if access is revoked even when another friend has the same bot number", async () => {
    const { user, props } = direct();
    const { rerender } = render(<Delegation {...props} />);
    await user.click(
      screen.getByRole("button", { name: "Ask a friend’s bot" }),
    );
    const select = screen.getByRole("combobox");
    await pickOption(user, select, "Scout (@kai)");
    await user.type(screen.getByRole("textbox"), "For Kai only{Enter}");
    rerender(
      <Delegation
        {...props}
        contacts={[
          { ...friend, sharing: [] },
          { ...friend, id: "ben", username: "ben" },
        ]}
      />,
    );
    expect(screen.queryByText("Confirm and ask")).not.toBeInTheDocument();
    await pickOption(user, select, "Scout (@ben)");
    expect(screen.getByRole("textbox")).toHaveValue("");
    expect(props.run).not.toHaveBeenCalled();
    expect(props.chat).not.toHaveBeenCalled();
  });
});

describe("Private inbox", () => {
  it("previews private instructions without granting anything, then shares exactly the edited reply once", async () => {
    const { props, user } = setup();
    props.run.mockResolvedValueOnce({ text: "At one." });
    render(<Inbox {...props} />);
    const request = screen.getByRole("article");
    expect(request).toHaveTextContent("Bot Scout · Kai asked in Weekend");
    expect(request).toHaveTextContent("Ben + bot Owl");
    expect(screen.getByRole("textbox")).toHaveValue(pending.draft);
    await user.click(screen.getByRole("button", { name: "Give instructions" }));
    await user.type(
      screen.getByRole("textbox", { name: "Private instructions" }),
      "After my appointment",
    );
    await user.click(screen.getByRole("button", { name: "Preview reply" }));
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "preview",
      room: "room",
      request: "first",
      text: "After my appointment",
    });
    const reply = screen.getByRole("textbox", {
      name: "Bot reply to everyone",
    });
    expect(reply).toHaveValue("At one.");
    await user.type(reply, " Tomorrow.");
    await user.click(screen.getByRole("button", { name: "Allow once" }));
    expect(props.run).toHaveBeenLastCalledWith({
      op: "resolve",
      action: "once",
      room: "room",
      request: "first",
      text: "At one. Tomorrow.",
      rule: "",
    });
  });

  it("requires a reviewed nonempty always rule that fits alongside existing rules", async () => {
    const { props, user } = setup();
    render(<Inbox {...props} local={{ ...local, rules: "a".repeat(4089) }} />);
    await user.click(
      screen.getByRole("checkbox", { name: "Always allow in this room" }),
    );
    const rule = screen.getByRole("textbox", {
      name: "Rule to add for this room",
    });
    expect(rule).toHaveValue(pending.rule);
    const allow = screen.getByRole("button", { name: "Allow always" });
    expect(allow).toBeDisabled();
    await user.clear(rule);
    expect(allow).toBeDisabled();
    await user.type(rule, "Lunch.");
    await user.click(allow);
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "resolve",
      action: "always",
      room: "room",
      request: "first",
      text: pending.draft,
      rule: "Lunch.",
    });
  });

  it("keeps a direct reply separate from private suggestions and never includes either in a decline", async () => {
    const { props, user } = setup();
    render(<Inbox {...props} />);
    await user.click(screen.getByRole("checkbox"));
    await user.click(screen.getByRole("button", { name: "Answer directly" }));
    const direct = screen.getByRole("textbox");
    expect(direct).toHaveValue("");
    await user.type(direct, "Not today.");
    props.run.mockRejectedValueOnce(new Error("offline"));
    await user.click(screen.getByRole("button", { name: "Send as myself" }));
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "resolve",
      action: "direct",
      room: "room",
      request: "first",
      text: "Not today.",
      rule: "",
    });
    expect(direct).toHaveValue("Not today.");
    await user.click(screen.getByRole("button", { name: "Decline" }));
    expect(props.run).toHaveBeenLastCalledWith({
      op: "resolve",
      action: "decline",
      room: "room",
      request: "first",
      text: "",
      rule: "",
    });
  });

  it("drops another room's requests and a late preview when the first request has gone away", async () => {
    const { props, user } = setup();
    let complete: ((value: { text: string }) => void) | undefined;
    props.run.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          complete = resolve;
        }),
    );
    const { rerender } = render(
      <Inbox
        {...props}
        pending={[pending, { ...pending, room: "other", request: "foreign" }]}
      />,
    );
    await user.click(screen.getByRole("button", { name: "Give instructions" }));
    await user.type(screen.getByRole("textbox"), "First request only");
    await user.click(screen.getByRole("button", { name: "Preview reply" }));
    expect(screen.getByRole("button", { name: "Decline" })).toBeDisabled();
    const next = {
      ...pending,
      request: "second",
      question: "Where?",
      draft: "Outside.",
    };
    rerender(<Inbox {...props} pending={[next]} />);
    await act(async () => {
      complete?.({ text: "Stale preview" });
      await Promise.resolve();
    });
    expect(screen.getByRole("textbox")).toHaveValue(next.draft);
    await user.click(screen.getByRole("button", { name: "Allow once" }));
    expect(props.run).toHaveBeenLastCalledWith({
      op: "resolve",
      action: "once",
      room: "room",
      request: "second",
      text: next.draft,
      rule: "",
    });
    rerender(
      <Inbox
        {...props}
        local={{ ...local, room: { ...local.room, status: "closed" } }}
      />,
    );
    expect(screen.queryByRole("button")).not.toBeInTheDocument();
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
  });
});
