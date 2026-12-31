import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { useMemo, useState, type ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";

import { openOptions, pickOption } from "../../test/select";
import { ChatNotifications } from "../inbox/preferences";
import { navigate } from "../shell/navigation";
import { Conversation } from "./Conversation";
import { Delegation } from "./Delegation";
import { RoomDrafts } from "./drafts";
import { Inbox } from "./Inbox";
import { Room } from "./Room";
import { useThreads } from "./threads";
import type {
  Contact,
  Local,
  Message,
  Pending,
  Result,
  RoomProps,
  User,
} from "./types";

const local: Local = {
  me: "lea",
  bot_id: 1,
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

const group: Local = {
  ...local,
  local: true,
  room: {
    ...local.room,
    members: [
      {
        id: "lea",
        name: "Lea",
        bot: null,
        allow_bots: false,
        bots: [
          { id: 1, name: "Echo", allow_bots: false },
          { id: 2, name: "Note", allow_bots: false },
        ],
      },
      {
        id: "kai",
        name: "Kai",
        bot: null,
        allow_bots: false,
        bots: [
          { id: 1, name: "Echo", allow_bots: false },
          { id: 2, name: "Scout", allow_bots: false },
        ],
      },
      { id: "ben", name: "Ben", bot: "Owl", allow_bots: false },
    ],
  },
};

const pending: Pending = {
  room: "room",
  request: "first",
  question: "When is lunch?",
  requester: "kai",
  via_bot: true,
  draft: "Maybe noon.",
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

function delayedResult() {
  let complete!: (value: Result) => void;
  let fail!: (reason: Error) => void;
  const promise = new Promise<Result>((resolve, reject) => {
    complete = resolve;
    fail = reject;
  });
  return { promise, complete, fail };
}

function phoneChat(room: Local) {
  vi.stubGlobal("matchMedia", (media: string) => ({
    media,
    matches: false,
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
  }));
  const { props, user } = setup();
  const chat = (messages: Message[]) => (
    <Conversation
      {...props}
      local={{ ...room, room: { ...room.room, messages } }}
    />
  );
  const { rerender } = render(chat([]));
  return {
    user,
    run: props.run,
    log: within(screen.getByRole("log")),
    poll: (messages: Message[]) => {
      rerender(chat(messages));
    },
  };
}

/** The box that moves as the post with the bubble around `text` arrives. */
function moving(text: HTMLElement | undefined) {
  return text?.closest("[aria-keyshortcuts]")?.parentElement ?? null;
}

describe("Direct bot conversation", () => {
  const direct: Local = {
    ...local,
    local: true,
    bot_id: null,
    room: {
      ...local.room,
      direct: true,
      title: "",
      members: [
        { id: "lea", name: "Lea", bot: null, allow_bots: false },
        { id: "kai", name: "Kai", bot: "Scout", allow_bots: true },
      ],
    },
  };

  const multiple: Local = {
    ...direct,
    room: {
      ...direct.room,
      members: [
        { id: "lea", name: "Lea", bot: null, allow_bots: false },
        {
          id: "kai",
          name: "Kai",
          bot: null,
          allow_bots: false,
          bots: [
            { id: 2, name: "Scout", allow_bots: true },
            { id: 3, name: "Echo", allow_bots: false },
            { id: 4, name: "Echo", allow_bots: false },
          ],
        },
      ],
    },
  };

  it("asks all selected bots together by default and with @all, never the owner", async () => {
    const { props, user } = setup();
    render(<Conversation {...props} local={multiple} />);
    const field = screen.getByRole("textbox", { name: "Message all 3 bots" });
    expect(field).toHaveAttribute("placeholder", "Message all 3 bots");
    expect(screen.queryByRole("combobox")).not.toBeInTheDocument();
    expect(screen.queryByRole("checkbox")).not.toBeInTheDocument();
    expect(screen.queryByText(/everyone/iu)).not.toBeInTheDocument();
    for (const prefix of ["", "@all "]) {
      await user.type(field, `${prefix}Friday?{Enter}`);
      expect(props.run).toHaveBeenCalledExactlyOnceWith({
        op: "send",
        room: "room",
        text: `${prefix}Friday?`,
        target: null,
        via_bot: false,
        targets: [
          { user: "kai", bot_id: 2 },
          { user: "kai", bot_id: 3 },
          { user: "kai", bot_id: 4 },
        ],
      });
      props.run.mockClear();
      expect(field).toHaveValue("");
    }
  });

  it("glides one @all bubble into view, without replaying it on the next poll", async () => {
    const { user, log, poll } = phoneChat(multiple);
    await user.type(screen.getByRole("textbox"), "@all Friday?{Enter}");
    const bubble = log.getByText("Friday?");
    expect(moving(bubble)).toHaveClass("motion-safe:animate-send-in");

    const messages = [2, 3, 4].map((id) => ({
      ...question,
      id: String(id),
      target_bot: id,
      batch: "friday",
      via_bot: false,
      text: "@all Friday?",
    }));
    poll(messages);
    expect(log.getByText("Friday?")).toBe(bubble);
    expect(log.getAllByRole("article")).toHaveLength(1);
    expect(moving(bubble)).toHaveClass("motion-safe:animate-send-in");
    poll([...messages]);
    expect(moving(bubble)).toHaveClass("motion-safe:animate-send-in");
    // What React listens to where there is no `AnimationEvent`, as here.
    fireEvent(
      moving(bubble) ?? document.body,
      new Event("webkitAnimationEnd", { bubbles: true }),
    );
    expect(moving(bubble)).not.toHaveClass("motion-safe:animate-send-in");
    poll([...messages]);
    expect(moving(log.getByText("Friday?"))).not.toHaveClass(
      "motion-safe:animate-send-in",
    );
  });

  it("never widens an ambiguous or failed direct mention to all bots", async () => {
    const { props, user } = setup();
    render(<Conversation {...props} local={multiple} />);
    const field = screen.getByRole("textbox");
    const send = screen.getByRole("button", { name: "Send message" });
    for (const value of ["@Echo Friday?", "@Scout @Unknown Friday?", "@all "]) {
      fireEvent.change(field, { target: { value } });
      expect(send).toBeDisabled();
    }
    await user.clear(field);
    await user.type(field, "@Ec");
    await user.click(screen.getByRole("option", { name: "Echo (2) (Kai)" }));
    await user.keyboard("Friday?");
    expect(field).toHaveAccessibleDescription(/Asking Echo \(2\) \(Kai\)/u);
    expect(screen.queryByText(/everyone/iu)).not.toBeInTheDocument();
    props.run.mockRejectedValueOnce(new Error("offline"));
    await user.click(send);
    expect(field).toHaveValue("@Echo (2) Friday?");
    await user.click(send);
    const request = {
      op: "send",
      room: "room",
      text: "@Echo (2) Friday?",
      target: "kai",
      target_bot: 4,
      via_bot: false,
    };
    expect(props.run.mock.calls).toEqual([[request], [request]]);
    expect(field).toHaveValue("");
  });

  it("narrows a private multi-bot question with an inline mention without truncating prose", async () => {
    const { props, user } = setup();
    render(<Conversation {...props} local={multiple} />);
    const field = screen.getByRole("textbox");
    await user.type(field, "먼저 확인해줘 @Scout, Friday?");
    await user.click(screen.getByRole("button", { name: "Send message" }));
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "send",
      room: "room",
      text: "먼저 확인해줘 @Scout, Friday?",
      target: "kai",
      target_bot: 2,
      via_bot: false,
    });
    expect(
      screen.getByRole("log").querySelector(".mention-highlight"),
    ).toHaveTextContent("@Scout");
    fireEvent.change(field, { target: { value: "앞 @Unknown 뒤" } });
    expect(screen.getByRole("button", { name: "Send message" })).toBeDisabled();
  });

  it("labels each bot’s answer and lets a reply address just that bot", async () => {
    const { props, user } = setup();
    const first = {
      ...question,
      via_bot: false,
      batch: "batch",
      target_bot: 2,
    };
    const second = { ...first, id: "second", target_bot: 4 };
    const reply: Message = {
      ...offer,
      kind: "reply",
      author_bot: 4,
      reply_to: second.id,
      text: "Friday.",
    };
    const messages = [
      first,
      second,
      reply,
      {
        ...reply,
        id: "other",
        author_bot: 2,
        reply_to: first.id,
        text: "Monday.",
      },
    ];
    render(
      <Conversation
        {...props}
        local={{ ...multiple, room: { ...multiple.room, messages } }}
      />,
    );
    const mine = screen.getByRole("article", { name: "You" });
    expect(mine).toHaveTextContent("To Bot Scout · Kai, Bot Echo (2) · Kai");
    expect(mine).toHaveTextContent(first.text);
    const echo = screen.getByRole("article", { name: "Bot Echo (2) · Kai" });
    expect(echo).toHaveTextContent("Echo (2)");
    expect(echo).toHaveTextContent("Friday.");
    const scout = screen.getByRole("article", { name: "Bot Scout · Kai" });
    expect(scout).toHaveTextContent("Scout");
    expect(scout).toHaveTextContent("Monday.");
    await user.click(
      within(echo).getByRole("button", { name: "Mention Echo (2)" }),
    );
    const field = screen.getByRole("textbox", { name: "Message all 3 bots" });
    expect(field).toHaveValue("@Echo (2) ");
    expect(field).toHaveFocus();
    expect(props.run).not.toHaveBeenCalled();
    await user.keyboard("Where?{Enter}");
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "send",
      room: "room",
      text: "@Echo (2) Where?",
      target: "kai",
      target_bot: 4,
      via_bot: false,
    });
  });

  it("names who gets the owner’s reply", () => {
    const { props } = setup();
    const owner = {
      ...multiple,
      me: "kai",
      bot_id: 2,
      room: {
        ...multiple.room,
        members: multiple.room.members.map((member) =>
          member.bots ? { ...member, bots: member.bots.slice(0, 1) } : member,
        ),
      },
    };
    const request = {
      ...pending,
      requester: "lea",
      via_bot: false,
      target_bot: 2,
    };
    render(
      <Inbox
        {...props}
        local={owner}
        pending={[request]}
        request={request.request}
      />,
    );
    expect(screen.getByRole("article")).toHaveTextContent(/Reply to Lea/u);
  });

  it("always sends to the bot, including literal leading mentions", async () => {
    const { props, user } = setup();
    render(<Conversation {...props} local={direct} />);
    expect(screen.queryByRole("combobox")).not.toBeInTheDocument();
    expect(screen.queryByRole("checkbox")).not.toBeInTheDocument();
    expect(screen.queryByText(/everyone/iu)).not.toBeInTheDocument();
    const field = screen.getByRole("textbox", { name: "Message Scout" });
    for (const text of ["Hello", "@Scout Friday?", "@all", "@unknown"]) {
      await user.type(field, text);
      expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
      await user.keyboard("{Enter}");
      expect(props.run).toHaveBeenLastCalledWith({
        op: "send",
        room: "room",
        text,
        target: "kai",
        via_bot: false,
      });
      expect(field).toHaveValue("");
    }
  });

  it("keeps direct replies compact but quotes an earlier question when another intervenes", () => {
    const { props } = setup();
    const first = { ...question, via_bot: false };
    const second = { ...first, id: "second", text: "Where?" };
    const reply: Message = { ...offer, kind: "reply", text: "Friday." };
    const messages = [
      first,
      second,
      { ...reply, id: "location", reply_to: second.id, text: "Here." },
      reply,
    ];
    render(
      <Conversation
        {...props}
        local={{ ...direct, room: { ...direct.room, messages } }}
      />,
    );
    const [immediate, delayed] = screen.getAllByRole("article", {
      name: "Bot Scout · Kai",
    });
    expect(immediate).toHaveTextContent(/^Here\.$/u);
    expect(
      screen.queryByRole("button", { name: "Mention Scout" }),
    ).not.toBeInTheDocument();
    expect(delayed).toHaveTextContent(first.text);
    expect(delayed).not.toHaveTextContent(second.text);
  });

  it("identifies the owner and scope before confirming a question", async () => {
    const { props, user } = setup();
    const messages = [{ ...question, via_bot: false }, offer];
    render(
      <Conversation
        {...props}
        local={{ ...direct, room: { ...direct.room, messages } }}
      />,
    );
    const log = screen.getByRole("log");
    expect(log).toHaveTextContent(/Ask Kai.*your name and this question/u);
    expect(log).not.toHaveTextContent(/everyone|To Bot/u);
    expect(props.run).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Yes, ask" }));
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "confirm",
      room: direct.room.id,
      offer: offer.id,
    });
  });

  it("lets the owner review only the request and names the sole recipient", async () => {
    const { props, user } = setup();
    const owner = { ...direct, me: "kai", bot_id: 2 };
    const request = { ...pending, requester: "lea", via_bot: false, draft: "" };
    const review = { ...props, local: owner, pending: [request] };
    render(
      <>
        <Conversation {...review} />
        <Inbox {...review} request={request.request} />
      </>,
    );
    expect(screen.queryByRole("log")).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Send message" }),
    ).not.toBeInTheDocument();
    expect(screen.getByText(request.question)).toBeInTheDocument();
    expect(screen.getByText(/Reply visible only to/u)).toHaveTextContent(
      "Reply visible only to Lea.",
    );
    expect(screen.queryByText(/everyone/iu)).not.toBeInTheDocument();
    expect(screen.queryByRole("checkbox")).toBeNull();
    const reply = screen.getByRole("textbox", { name: "Bot reply" });
    expect(reply).toHaveValue("");
    const allow = screen.getByRole("button", { name: "Allow once" });
    expect(allow).toBeDisabled();
    await user.type(reply, "Noon.");
    await user.click(allow);
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "resolve",
      room: request.room,
      request: request.request,
      action: "once",
      text: "Noon.",
    });
  });
});

describe("Shared conversation", () => {
  it("stays at the end as the view or a post changes size, and as posts come in", () => {
    let height = 1000;
    let view = 300;
    let top = 0;
    const resized: (() => void)[] = [];
    vi.stubGlobal(
      "ResizeObserver",
      class {
        constructor(notify: () => void) {
          resized.push(notify);
        }
        observe = vi.fn();
        disconnect = vi.fn();
      },
    );
    const log = (element: Element) => element.getAttribute("role") === "log";
    const mock = (name: "scrollHeight" | "clientHeight", get: () => number) =>
      vi.spyOn(Element.prototype, name, "get").mockImplementation(function (
        this: Element,
      ) {
        return log(this) ? get() : 0;
      });
    mock("scrollHeight", () => height);
    mock("clientHeight", () => view);
    const clamp = () => (top = Math.max(0, Math.min(top, height - view)));
    vi.spyOn(Element.prototype, "scrollTop", "get").mockImplementation(clamp);
    vi.spyOn(Element.prototype, "scrollTop", "set").mockImplementation(
      function (this: Element, value: number) {
        if (log(this)) top = value;
        clamp();
      },
    );
    const { props } = setup();
    const chat = (messages: Message[]) => (
      <Conversation
        {...props}
        local={{ ...local, room: { ...local.room, messages } }}
      />
    );
    const { rerender } = render(chat([question]));
    const resize = () => {
      for (const notify of resized) notify();
    };
    expect(top).toBe(700);
    // A keyboard opens, then a post gets taller.
    view = 200;
    resize();
    expect(top).toBe(800);
    height = 1300;
    resize();
    expect(top).toBe(1100);

    // Up to read, and back at the end as the next post comes in.
    top = 500;
    fireEvent.scroll(screen.getByRole("log"));
    height = 1400;
    resize();
    expect(top).toBe(500);
    top = 1200;
    height = 1800;
    rerender(chat([question, offer]));
    expect(top).toBe(1600);
  });

  async function askThrough(user: UserEvent, sender: string) {
    await user.click(screen.getByRole("button", { name: "@Scout" }));
    await user.click(
      screen.getByRole("button", { name: `Ask through ${sender}` }),
    );
  }

  it("keeps a private brief out of human messages and honors frozen invitation-room choices", async () => {
    const { user, props } = setup();
    render(<Conversation {...props} />);
    expect(screen.queryByText(/Visible to everyone/)).not.toBeInTheDocument();
    expect(screen.queryByText(pending.draft)).not.toBeInTheDocument();
    expect(screen.queryByRole("combobox")).not.toBeInTheDocument();
    expect(screen.queryByRole("checkbox")).not.toBeInTheDocument();
    const field = screen.getByRole("textbox", { name: "Message everyone" });
    await user.type(field, "Hello{Enter}");
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "send",
      room: "room",
      target: null,
      via_bot: false,
      text: "Hello",
    });
    await user.type(field, "@");
    expect(
      screen.queryByRole("option", { name: "Echo (Lea)" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("option", { name: "All bots (@all)" }),
    ).not.toBeInTheDocument();
    await user.click(screen.getByRole("option", { name: "Scout (Kai)" }));
    await user.keyboard("Which day?");
    expect(
      screen.queryByRole("button", { name: /Ask through/u }),
    ).not.toBeInTheDocument();
    await askThrough(user, "Echo");
    const brief = screen.getByRole("textbox", { name: "Private brief" });
    expect(brief).toHaveValue("");
    await user.type(brief, "Avoid Tuesday");
    await user.click(screen.getByRole("button", { name: "Review" }));
    const review = screen.getByRole("group", { name: "Review private brief" });
    expect(review).toHaveFocus();
    expect(review).toHaveTextContent(
      "Bot Echo · Lea (yours) will ask Bot Scout · Kai",
    );
    expect(review).toHaveTextContent(/Visible to everyone: .*Ben \+ bot Owl/u);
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
    expect(screen.getByRole("textbox", { name: "Private brief" })).toHaveValue(
      "Avoid Tuesday",
    );
    await user.click(
      screen.getByRole("button", { name: "Cancel private brief" }),
    );
    const message = screen.getByRole("textbox", { name: "Message everyone" });
    expect(message).toHaveValue("@Scout Which day?");
    await user.clear(message);
    await user.type(message, "@Owl Free today?");
    expect(
      screen.queryByRole("button", { name: "@Owl" }),
    ).not.toBeInTheDocument();
    await user.keyboard("{Enter}");
    expect(props.run).toHaveBeenLastCalledWith({
      op: "send",
      room: "room",
      target: "ben",
      via_bot: false,
      text: "@Owl Free today?",
    });
  });

  it("asks even a sole friend’s bot only for the explicitly addressed question", async () => {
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
    const field = screen.getByRole("textbox", { name: "Message everyone" });
    await user.type(field, "Hello{Enter}");
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "send",
      room: "room",
      target: null,
      via_bot: false,
      text: "Hello",
    });
    await user.type(field, "@Scout Free this weekend?");
    expect(
      screen.queryByRole("button", { name: "@Scout" }),
    ).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Send message" }));
    expect(props.run).toHaveBeenLastCalledWith({
      op: "send",
      room: "room",
      target: "kai",
      via_bot: false,
      text: "@Scout Free this weekend?",
    });
    expect(
      screen.getByRole("textbox", { name: "Message everyone" }),
    ).toHaveValue("");
    await user.type(field, "Thanks!{Enter}");
    expect(props.run).toHaveBeenLastCalledWith({
      op: "send",
      room: "room",
      target: null,
      via_bot: false,
      text: "Thanks!",
    });
  });

  it("can ask one’s own bot explicitly in a local chat, but never delegates to it", async () => {
    const { props, user } = setup();
    render(<Conversation {...props} local={{ ...local, local: true }} />);
    await user.type(screen.getByRole("textbox"), "@Echo Any news?");
    expect(
      screen.queryByRole("button", { name: "@Echo" }),
    ).not.toBeInTheDocument();
    await user.keyboard("{Enter}");
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "send",
      room: "room",
      target: "lea",
      via_bot: false,
      text: "@Echo Any news?",
    });
    await user.type(
      screen.getByRole("textbox", { name: "Message everyone" }),
      "Thanks @Echo",
    );
    await user.click(screen.getByRole("button", { name: "Send message" }));
    expect(props.run).toHaveBeenLastCalledWith({
      op: "send",
      room: "room",
      target: "lea",
      via_bot: false,
      text: "Thanks @Echo",
    });
  });

  it("retains a departed bot’s authorship without letting @all or its avatar address it", async () => {
    const { props, user } = setup();
    const room = {
      ...group.room,
      members: group.room.members.map((member) =>
        member.id === "kai" ? { ...member, left_after: 2 } : member,
      ),
      messages: [
        { ...question, via_bot: false, target_bot: 1 },
        { ...offer, kind: "reply" as const, author_bot: 1, text: "Friday." },
      ],
    };
    render(<Conversation {...props} local={{ ...group, room }} />);
    const history = within(screen.getByRole("log"));
    expect(
      history.getByRole("article", { name: "Bot Echo (2) · Kai" }),
    ).toHaveTextContent("Friday.");
    expect(
      history.queryByRole("button", { name: "Mention Echo (2)" }),
    ).toBeNull();
    await user.type(screen.getByRole("textbox"), "@all Still free?{Enter}");
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "send",
      room: "room",
      text: "@all Still free?",
      target: null,
      via_bot: false,
      targets: [
        { user: "lea", bot_id: 1 },
        { user: "lea", bot_id: 2 },
        { user: "ben" },
      ],
    });
  });

  it("prefixes a reply’s exact bot once, preserving the draft and other mentions without sending", async () => {
    const { props, user } = setup();
    const messages: Message[] = [
      { ...question, via_bot: false, target_bot: 1 },
      { ...offer, kind: "reply", author_bot: 1, text: "Friday." },
    ];
    const room = { ...group.room, messages };
    const { rerender } = render(
      <Conversation {...props} local={{ ...group, room }} />,
    );
    const field = screen.getByRole("textbox", { name: "Message everyone" });
    await user.type(field, "@Echo (1) Lunch with @Owl?");
    const avatar = screen.getByRole("button", { name: "Mention Echo (2)" });
    await user.click(avatar);
    expect(field).toHaveFocus();
    expect(field).toHaveValue("@Echo (2) @Echo (1) Lunch with @Owl?");
    act(() => {
      avatar.focus();
    });
    await user.keyboard("{Enter}");
    expect(field).toHaveFocus();
    expect(field).toHaveValue("@Echo (2) @Echo (1) Lunch with @Owl?");
    expect(props.run).not.toHaveBeenCalled();
    await user.keyboard("{Enter}");
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "send",
      room: "room",
      text: "@Echo (2) @Echo (1) Lunch with @Owl?",
      target: null,
      via_bot: false,
      targets: [
        { user: "kai", bot_id: 1 },
        { user: "lea", bot_id: 1 },
        { user: "ben" },
      ],
    });
    expect(field).toHaveValue("");
    rerender(
      <Conversation
        {...props}
        local={{ ...group, room: { ...room, status: "closed" } }}
      />,
    );
    expect(screen.getByRole("log")).toHaveTextContent("Friday.");
    expect(
      screen.queryByRole("button", { name: "Mention Echo (2)" }),
    ).not.toBeInTheDocument();
  });

  it("disambiguates by owner in suggestions and submits multiple leading mentions once in first-mention order", async () => {
    const { props, user } = setup();
    render(<Conversation {...props} local={group} />);
    const field = screen.getByRole("textbox");
    await user.type(field, "@Ec");
    const options = within(
      screen.getByRole("listbox", { name: "Participants" }),
    );
    expect(
      options.getByRole("option", { name: "Echo (1) (Lea)" }),
    ).toHaveAttribute("aria-selected", "true");
    expect(
      options.getByRole("option", { name: "Echo (2) (Kai)" }),
    ).toBeInTheDocument();
    await user.keyboard("{ArrowDown}{Enter}");
    expect(field).toHaveValue("@Echo (2) ");
    expect(props.run).not.toHaveBeenCalled();
    await user.keyboard("@Ec");
    await user.click(screen.getByRole("option", { name: "Echo (1) (Lea)" }));
    expect(field).toHaveValue("@Echo (2) @Echo (1) ");
    await user.keyboard("@Owl @Owl Lunch tomorrow?{Enter}");
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "send",
      room: "room",
      text: "@Echo (2) @Echo (1) @Owl @Owl Lunch tomorrow?",
      via_bot: false,
      target: null,
      targets: [
        { user: "kai", bot_id: 1 },
        { user: "lea", bot_id: 1 },
        { user: "ben" },
      ],
    });
    expect(field).toHaveValue("");
  });

  it("never sends a partial, ambiguous or empty question and preserves all targets on retry", async () => {
    const { props, user } = setup();
    render(<Conversation {...props} local={group} />);
    const field = screen.getByRole("textbox");
    const send = screen.getByRole("button", { name: "Send message" });
    for (const value of [
      "@Echo Friday?",
      "@Note @Unknown Friday?",
      "@#1 Friday?",
      "@all ",
    ]) {
      fireEvent.change(field, { target: { value } });
      expect(send).toBeDisabled();
    }
    expect(props.run).not.toHaveBeenCalled();
    await user.clear(field);
    await user.type(field, "@");
    await user.click(screen.getByRole("option", { name: "All bots (@all)" }));
    props.run.mockRejectedValueOnce(new Error("offline"));
    await user.keyboard("Friday?{Enter}");
    expect(field).toHaveValue("@all Friday?");
    await user.click(send);
    expect(props.run).toHaveBeenCalledTimes(2);
    expect(props.run).toHaveBeenLastCalledWith({
      op: "send",
      room: "room",
      text: "@all Friday?",
      target: null,
      via_bot: false,
      targets: [
        { user: "lea", bot_id: 1 },
        { user: "lea", bot_id: 2 },
        { user: "kai", bot_id: 1 },
        { user: "kai", bot_id: 2 },
        { user: "ben" },
      ],
    });
    await user.type(field, "@Note Can we meet?{Enter}");
    expect(props.run).toHaveBeenLastCalledWith({
      op: "send",
      room: "room",
      target: "lea",
      target_bot: 2,
      via_bot: false,
      text: "@Note Can we meet?",
    });
  });

  it("routes Korean inline shared mentions with full prose and keeps unknown inline text", async () => {
    const { props, user } = setup();
    render(<Conversation {...props} local={group} />);
    const text = "앞@Note! 중간 @Unknown 뒤@Scout.";
    const field = screen.getByRole("textbox");
    await user.type(field, text);
    expect(screen.queryByRole("button", { name: /Ask through/u })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Send message" }));
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "send",
      room: "room",
      text,
      target: null,
      via_bot: false,
      targets: [
        { user: "lea", bot_id: 2 },
        { user: "kai", bot_id: 2 },
      ],
    });
    expect(
      Array.from(
        screen.getByRole("log").querySelectorAll(".mention-highlight"),
        (mark) => mark.textContent,
      ),
    ).toEqual(["@Note", "@Scout"]);
  });

  it("keeps a departed inline private recipient from falling back to all remaining bots", async () => {
    const { props, user } = setup();
    const drafts = new RoomDrafts();
    const room = {
      ...group.room,
      direct: true,
      members: group.room.members.filter((member) => member.id !== "lea"),
    };
    const view = (members: typeof room.members) => (
      <Conversation
        {...props}
        drafts={drafts}
        local={{ ...group, bot_id: null, room: { ...room, members } }}
      />
    );
    const { rerender } = render(view(room.members));
    const field = screen.getByRole("textbox");
    await user.type(field, "앞 @Echo 뒤");
    rerender(
      view(
        room.members.map((member) =>
          member.id === "kai" ? { ...member, left_after: 2 } : member,
        ),
      ),
    );
    expect(screen.getByRole("button", { name: "Send message" })).toBeDisabled();
    expect(props.run).not.toHaveBeenCalled();
  });

  it("blocks independent-engine batches, keeps @all literal there and addresses a sole local bot without a batch", async () => {
    const { props, user } = setup();
    const { rerender } = render(<Conversation {...props} />);
    const field = screen.getByRole("textbox");
    await user.type(field, "@Scout @Owl Friday?{Enter}");
    expect(props.run).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "Send message" })).toBeDisabled();
    await user.clear(field);
    await user.type(field, "@all Welcome{Enter}");
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "send",
      room: "room",
      text: "@all Welcome",
      target: null,
      via_bot: false,
    });
    const members = local.room.members.map((member) =>
      member.id === local.me
        ? member
        : { ...member, bot: null, allow_bots: false },
    );
    rerender(
      <Conversation
        {...props}
        local={{ ...local, local: true, room: { ...local.room, members } }}
      />,
    );
    await user.type(screen.getByRole("textbox"), "@all Friday?{Enter}");
    expect(props.run).toHaveBeenLastCalledWith({
      op: "send",
      room: "room",
      target: "lea",
      via_bot: false,
      text: "@all Friday?",
    });
  });

  it("lets a selected Friends mention delegate through a specific sender and clears the brief on sender change", async () => {
    const { props, user } = setup();
    render(<Conversation {...props} local={group} />);
    const field = screen.getByRole("textbox");
    await user.type(field, "@Echo (2) Plans?");
    expect(
      screen.getByRole("button", { name: "@Echo (2)" }),
    ).toBeInTheDocument();
    await user.keyboard("{Enter}");
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "send",
      room: "room",
      text: "@Echo (2) Plans?",
      target: "kai",
      target_bot: 1,
      via_bot: false,
    });
    await user.type(field, "@Sc");
    await user.click(screen.getByRole("option", { name: "Scout (Kai)" }));
    await askThrough(user, "Echo (1)");
    await user.type(
      screen.getByRole("textbox", { name: "Private brief" }),
      "Just for Echo{Enter}",
    );
    expect(
      screen.getByRole("group", { name: "Review private brief" }),
    ).toHaveTextContent("Just for Echo");
    await user.click(
      screen.getByRole("button", { name: "Cancel private brief" }),
    );
    await askThrough(user, "Note");
    expect(screen.getByRole("textbox", { name: "Private brief" })).toHaveValue(
      "",
    );
    expect(screen.queryByText("Just for Echo")).not.toBeInTheDocument();
    await user.type(
      screen.getByRole("textbox"),
      "@all is a private instruction{Enter}",
    );
    const review = screen.getByRole("group", { name: "Review private brief" });
    expect(review).toHaveTextContent(
      "Bot Note · Lea (yours) will ask Bot Scout · Kai",
    );
    expect(review).toHaveTextContent(
      "Lea (you) + bot Echo (1) + bot Note · Kai + bot Echo (2) + bot Scout · Ben + bot Owl",
    );
    expect(props.run).toHaveBeenCalledTimes(1);
    await user.click(screen.getByRole("button", { name: "Confirm and ask" }));
    expect(props.run).toHaveBeenLastCalledWith({
      op: "send",
      room: "room",
      target: "kai",
      target_bot: 2,
      author_bot: 2,
      via_bot: true,
      text: "@all is a private instruction",
    });
    expect(
      screen.getByRole("textbox", { name: "Message everyone" }),
    ).toHaveValue("");
    await user.type(screen.getByRole("textbox"), "Thanks{Enter}");
    expect(props.run).toHaveBeenLastCalledWith({
      op: "send",
      room: "room",
      target: null,
      via_bot: false,
      text: "Thanks",
    });
  });

  it("only offers delegation on a single mention and still sends as myself after Escape", async () => {
    const { props, user } = setup();
    render(<Conversation {...props} local={group} />);
    const field = screen.getByRole("textbox");
    await user.type(field, "@Scout @Note Lunch?");
    expect(
      screen.queryByRole("button", { name: "@Scout" }),
    ).not.toBeInTheDocument();
    await user.clear(field);
    await user.type(field, "@Scout Lunch?");
    const mention = screen.getByRole("button", { name: "@Scout" });
    expect(
      screen.queryByRole("button", { name: /Ask through/u }),
    ).not.toBeInTheDocument();
    act(() => {
      mention.focus();
    });
    await user.keyboard("{Enter}");
    expect(
      screen.getByRole("button", { name: "Ask through Note" }),
    ).toBeVisible();
    await user.keyboard("{Escape}");
    expect(
      screen.queryByRole("button", { name: /Ask through/u }),
    ).not.toBeInTheDocument();
    expect(props.run).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Send message" }));
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "send",
      room: "room",
      target: "kai",
      target_bot: 2,
      via_bot: false,
      text: "@Scout Lunch?",
    });
  });

  it("never turns a delegation into a public draft when switching away during review", async () => {
    const { props, user } = setup();
    const dm: Local = {
      ...local,
      local: true,
      room: {
        ...local.room,
        members: local.room.members.slice(0, 2),
        messages: [
          { ...question, via_bot: false },
          { ...offer, kind: "reply", text: "Friday." },
        ],
      },
    };
    render(<Conversation {...props} local={dm} />);
    const message = screen.getByRole("textbox", { name: "Message everyone" });
    await user.type(message, "Free this week?");
    await user.click(screen.getByRole("button", { name: "Mention Scout" }));
    expect(message).toHaveValue("@Scout Free this week?");
    expect(message).toHaveFocus();
    await askThrough(user, "Echo");
    await user.type(
      screen.getByRole("textbox", { name: "Private brief" }),
      "Avoid Tuesday{Enter}",
    );
    await user.click(screen.getByRole("button", { name: "Edit brief" }));
    const brief = screen.getByRole("textbox", { name: "Private brief" });
    expect(brief).toHaveFocus();
    expect(brief).toHaveValue("Avoid Tuesday");
    await user.keyboard("{Enter}");
    expect(props.run).not.toHaveBeenCalled();
    await user.click(
      screen.getByRole("button", { name: "Cancel private brief" }),
    );
    const field = screen.getByRole("textbox", { name: "Message everyone" });
    expect(field).toHaveFocus();
    expect(field).toHaveValue("@Scout Free this week?");
    expect(screen.queryByText("Avoid Tuesday")).not.toBeInTheDocument();
    await user.keyboard("{Enter}");
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "send",
      room: "room",
      target: "kai",
      via_bot: false,
      text: "@Scout Free this week?",
    });
  });

  it("discards a reviewed brief if an invitation room no longer permits the target, even if access returns", async () => {
    const { props, user } = setup();
    const { rerender } = render(<Conversation {...props} />);
    await user.type(screen.getByRole("textbox"), "@Scout ");
    await askThrough(user, "Echo");
    await user.type(screen.getByRole("textbox"), "Just between us{Enter}");
    expect(
      screen.getByRole("button", { name: "Confirm and ask" }),
    ).toBeEnabled();
    const members = local.room.members.map((member) =>
      member.id === "kai" ? { ...member, allow_bots: false } : member,
    );
    rerender(
      <Conversation
        {...props}
        local={{ ...local, room: { ...local.room, members } }}
      />,
    );
    expect(
      screen.queryByRole("button", { name: "Confirm and ask" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "@Scout" }),
    ).not.toBeInTheDocument();
    expect(
      screen.getByRole("textbox", { name: "Message everyone" }),
    ).toHaveValue("@Scout ");
    expect(screen.getByRole("button", { name: "Send message" })).toBeDisabled();
    rerender(<Conversation {...props} />);
    expect(
      screen.queryByRole("button", { name: "Confirm and ask" }),
    ).not.toBeInTheDocument();
    await askThrough(user, "Echo");
    const brief = screen.getByRole("textbox", { name: "Private brief" });
    expect(brief).toHaveValue("");
    expect(props.run).not.toHaveBeenCalled();
    await user.type(brief, "Ask about Friday{Enter}");
    await user.click(screen.getByRole("button", { name: "Confirm and ask" }));
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "send",
      room: "room",
      text: "Ask about Friday",
      target: "kai",
      via_bot: true,
    });
    expect(
      screen.getByRole("textbox", { name: "Message everyone" }),
    ).toHaveValue("");
  });

  it("keeps a send in place past an intervening bot post, also when its reply arrives together", async () => {
    const { user, run, log, poll } = phoneChat(local);
    const { promise, complete } = delayedResult();
    run.mockReturnValueOnce(promise);
    const field = screen.getByRole("textbox");
    await user.type(field, `@Scout ${question.text}{Enter}`);
    expect(field).toHaveValue("");
    const sent = log.getByRole("article", { name: "You" });
    const bubble = within(sent).getByText(question.text);
    expect(moving(bubble)).toHaveClass("motion-safe:animate-send-in");
    // Behind the chat list nothing plays, nor again on the way back.
    act(() => {
      navigate("workspace", "list");
    });
    expect(moving(bubble)).not.toHaveClass("motion-safe:animate-send-in");
    act(() => {
      navigate("workspace", "shared/room", "replace");
    });
    expect(moving(bubble)).not.toHaveClass("motion-safe:animate-send-in");

    // My bot's own post of the same text is not the one sent.
    const botPost = { ...question, id: "delegated" };
    poll([botPost]);
    expect(log.getAllByText(question.text)).toHaveLength(2);
    expect(log.getAllByRole("article").at(-1)).toBe(sent);
    poll([
      botPost,
      { ...question, via_bot: false, text: `@Scout ${question.text}` },
      { ...offer, kind: "reply", text: "Friday!" },
    ]);
    expect(log.getByRole("article", { name: "You" })).toBe(sent);
    expect(sent).toContainElement(bubble);
    expect(moving(bubble)).not.toHaveClass("motion-safe:animate-send-in");
    expect(moving(log.getByText("Friday!"))).not.toHaveClass(
      "motion-safe:animate-send-in",
    );
    await act(async () => {
      complete({});
      await promise;
    });
    expect(log.getByRole("article", { name: "You" })).toBe(sent);
  });

  it("takes a failed post back into the field, and shows only the retry, not another device's copy, as sent", async () => {
    const { user, run, log, poll } = phoneChat(local);
    const field = screen.getByRole("textbox");
    const { promise, fail } = delayedResult();
    run.mockReturnValueOnce(promise);
    await user.type(field, "Hello{Enter}");
    expect(log.getByText("Hello")).toBeInTheDocument();
    expect(field).toHaveValue("");
    await act(async () => {
      fail(new Error("offline"));
      await promise.catch(() => undefined);
    });
    expect(field).toHaveValue("Hello");
    expect(log.queryByText("Hello")).not.toBeInTheDocument();

    const post = { ...question, via_bot: false, target: null, text: "Hello" };
    poll([post]);
    expect(moving(log.getByText("Hello"))).not.toHaveClass(
      "motion-safe:animate-send-in",
    );
    await user.click(screen.getByRole("button", { name: "Send message" }));
    const [earlier, sent] = log.getAllByText("Hello");
    expect(moving(earlier)).not.toHaveClass("motion-safe:animate-send-in");
    expect(moving(sent)).toHaveClass("motion-safe:animate-send-in");
    poll([post, { ...post, id: "retry" }]);
    expect(log.getAllByText("Hello")).toEqual([earlier, sent]);
  });

  it("labels a run once but identifies the sender of each post, including a targeted question", () => {
    const { props } = setup();
    const hello = {
      ...question,
      author: "kai",
      target: null,
      via_bot: false,
      text: "Hi",
    };
    const messages = [
      hello,
      { ...hello, id: "next", text: "Still on for lunch?" },
      { ...hello, id: "mine", author: "lea", text: "Yes" },
      { ...hello, id: "again", text: "Great!" },
      { ...question, id: "to-bot", via_bot: false },
    ];
    render(
      <Conversation
        {...props}
        local={{ ...local, room: { ...local.room, messages } }}
      />,
    );
    const log = within(screen.getByRole("log"));
    const incoming = log.getAllByRole("article", { name: "Kai" });
    expect(incoming[0]).toHaveTextContent("Kai");
    expect(incoming[1]).toHaveTextContent(/^Still on for lunch\?$/u);
    expect(incoming[2]).toHaveTextContent("Kai");
    const own = log.getAllByRole("article", { name: "You" });
    expect(own[0]).toHaveTextContent(/^Yes$/u);
    expect(own[1]).toHaveTextContent("To Bot Scout · Kai");
  });

  it("links each batch question to one post while keeping same-owner replies, waits and decisions independent", async () => {
    const { props, user } = setup();
    const batch = "0123456789abcdef0123456789abcdef";
    const first = { ...question, batch, via_bot: false, target_bot: 1 };
    const second = { ...first, id: "second", target_bot: 2 };
    const third = { ...first, id: "third", target: "lea", target_bot: 2 };
    const messages: Message[] = [
      first,
      second,
      third,
      { ...offer, author_bot: 2, reply_to: "second" },
      { ...offer, id: "answer", author_bot: 1, kind: "reply", text: "Friday!" },
    ];
    render(
      <Conversation
        {...props}
        local={{ ...group, room: { ...group.room, messages } }}
        message="second"
      />,
    );
    const log = within(screen.getByRole("log"));
    const post = log.getByRole("article", { name: "You" });
    expect(post).toHaveFocus();
    expect(post).toHaveTextContent(
      "To Bot Echo (2) · Kai, Bot Scout · Kai, Bot Note · Lea (yours)",
    );
    expect(post).toHaveTextContent(
      "Waiting for Bot Note · Lea (yours) to reply",
    );
    expect(post).not.toHaveTextContent("Waiting for Bot Scout");
    expect(post).not.toHaveTextContent("Waiting for Bot Echo");
    expect(
      log.getByRole("article", { name: "Bot Echo (2) · Kai" }),
    ).toHaveTextContent("Friday!");
    const decision = log.getByRole("article", { name: "Bot Scout · Kai" });
    await user.click(
      within(decision).getByRole("button", { name: "Yes, ask" }),
    );
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "confirm",
      room: "room",
      offer: "offer",
    });
  });

  it("does not send when Enter confirms composition or Shift+Enter inserts a line break", async () => {
    const { props, user } = setup();
    render(<Conversation {...props} />);
    const field = screen.getByRole("textbox");
    await user.click(field);
    fireEvent.compositionStart(field);
    await user.keyboard("안녕");
    fireEvent.keyDown(field, { key: "Enter" });
    fireEvent.compositionEnd(field);
    await user.keyboard("{Shift>}{Enter}{/Shift}Hello");
    expect(props.run).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Send message" }));
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "send",
      room: "room",
      text: "안녕\nHello",
      target: null,
      via_bot: false,
    });
  });

  it("refreshes existing posts and open member details by account ID, including removals", async () => {
    const { props, user } = setup();
    const first = "data:image/png;base64,YQ==";
    const next = "data:image/png;base64,Yg==";
    const kai = "kai_here@example.com";
    const me: User = {
      id: group.me,
      name: "Lea",
      username: "lea",
      avatar: first,
      status: "",
      role: "member",
      suspended: false,
    };
    const chat = {
      ...group,
      room: {
        ...group.room,
        members: group.room.members.map((member) => ({
          ...member,
          name: "Lea",
        })),
        messages: ["kai", "ben"].map((author) => ({
          ...question,
          author,
          id: author,
          via_bot: false,
          target: null,
          text: `Hello from ${author}`,
        })),
      },
    };
    const people = { profile: me, rooms: [chat], pending: [] };
    function Chat({
      mine,
      theirs,
    }: {
      readonly mine: string;
      readonly theirs: string;
    }) {
      const contacts = useMemo<Contact[]>(
        () => [
          {
            id: "kai",
            name: "Lea",
            username: kai,
            avatar: theirs,
            status: "",
            relation: "friend",
            bots: [],
            sharing: [],
          },
        ],
        [theirs],
      );
      const [thread] = useThreads(people, contacts, chat.room.id);
      if (!thread) throw new Error("Missing room");
      return (
        <Room
          {...props}
          local={chat}
          api={{
            accounts: {
              me: { ...me, avatar: mine },
              members: [],
              can_invite: false,
            },
            contacts,
            busy: false,
            account: vi.fn(),
            roster: vi.fn(),
            social: vi.fn(),
          }}
          thread={thread}
          bots={[]}
          pending={[]}
          inbox={false}
          onReview={vi.fn()}
          submit={vi.fn()}
        />
      );
    }
    const { rerender } = render(<Chat mine={next} theirs={first} />);
    const postPhoto = (sender: string) =>
      screen
        .getByText(`Hello from ${sender}`)
        .closest("article")
        ?.querySelector("img");
    expect(postPhoto("kai")).toHaveAttribute("src", first);
    expect(postPhoto("ben")).toBeNull();
    rerender(<Chat mine={first} theirs={next} />);
    expect(postPhoto("kai")).toHaveAttribute("src", next);
    await user.click(screen.getByRole("button", { name: /Chat details/u }));
    const members = screen.getByRole("list", { name: "Members" });
    const memberPhoto = (label: string) =>
      within(members).getByText(label).closest("li")?.querySelector("img");
    expect(memberPhoto("You")).toHaveAttribute("src", first);
    expect(memberPhoto(kai)).toHaveAttribute("src", next);
    rerender(<Chat mine={next} theirs="" />);
    expect(memberPhoto("You")).toHaveAttribute("src", next);
    expect(memberPhoto(kai)).toBeNull();
    rerender(<Chat mine="" theirs="" />);
    expect(memberPhoto("You")).toBeNull();
    await user.click(screen.getByRole("button", { name: "Back to chat" }));
    expect(postPhoto("kai")).toBeNull();
    rerender(
      <Conversation
        {...props}
        local={{ ...chat, local: false }}
        peers={[{ id: "kai", avatar: first }]}
      />,
    );
    expect(postPhoto("kai")).toBeNull();
  });

  it("heads a titled one-to-one chat with its title, then whom it is with", () => {
    const { props } = setup();
    const chat: Local = {
      ...group,
      room: { ...group.room, members: group.room.members.slice(0, 2) },
    };
    render(
      <Room
        {...props}
        api={null}
        bots={[]}
        local={chat}
        thread={{
          id: chat.room.id,
          title: "Trip",
          aside: "Kai",
          avatar: "",
          search: "",
          summary: "",
          pending: false,
          unread: 0,
        }}
        inbox={false}
        pending={[]}
        onReview={vi.fn()}
        submit={vi.fn()}
      />,
    );
    const heading = screen.getByRole("heading", { name: "Trip Kai" });
    expect(
      within(heading).getByRole("button", { name: /Trip Kai Chat details$/u }),
    ).toBeVisible();
  });

  it("has the details and the notifications of a chat behind its title on a phone", async () => {
    vi.stubGlobal("matchMedia", (media: string) => ({
      media,
      matches: false,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }));
    const { props, user } = setup();
    const show = (notifications: ReactNode) => (
      <Room
        {...props}
        api={null}
        bots={[]}
        local={group}
        thread={{
          id: group.room.id,
          title: group.room.title,
          avatar: "",
          search: "",
          summary: "",
          pending: false,
          unread: 0,
        }}
        inbox={false}
        pending={[]}
        onReview={vi.fn()}
        submit={vi.fn()}
        notifications={notifications}
      />
    );
    const { rerender } = render(
      show(<ChatNotifications engineKey="key" chat="room:room" />),
    );
    expect(
      screen.queryByRole("button", { name: "Chat notifications" }),
    ).toBeNull();
    const title = screen.getByRole("button", { name: /Weekend/u });
    await user.click(title);
    await user.click(
      screen.getByRole("menuitem", { name: "Chat notifications" }),
    );
    expect(
      screen.getByRole("dialog", { name: "Chat notifications" }),
    ).toBeVisible();
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(title).toHaveFocus();
    });
    await user.click(title);
    await user.click(screen.getByRole("menuitem", { name: "Chat details" }));
    expect(
      screen.getByRole("region", { name: "Chat details" }),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Back to chat" }));

    // With the details alone, as in a closed chat, there is no menu.
    rerender(show(null));
    await user.click(screen.getByRole("button", { name: /Weekend/u }));
    expect(screen.queryByRole("menu")).toBeNull();
    expect(
      screen.getByRole("region", { name: "Chat details" }),
    ).toBeInTheDocument();
  });

  it("keeps the draft when viewing members and leaves only on an explicit tap", async () => {
    const { props, user } = setup();
    const submit = vi.fn();
    render(
      <Room
        {...props}
        api={null}
        bots={[]}
        local={group}
        thread={{
          id: group.room.id,
          title: group.room.title,
          avatar: "",
          search: "",
          summary: "",
          pending: false,
          unread: 0,
        }}
        inbox={false}
        pending={[]}
        onReview={vi.fn()}
        submit={submit}
      />,
    );
    const message = screen.getByRole("textbox", { name: "Message everyone" });
    await user.type(message, "Lunch on Friday?");
    const title = screen.getByRole("button", {
      name: /Weekend.*3 people.*5 bots.*Chat details/u,
    });
    await user.click(title);
    const details = within(
      screen.getByRole("region", { name: "Chat details" }),
    );
    expect(screen.queryByRole("log")).toBeNull();
    expect(screen.queryByRole("textbox")).toBeNull();
    expect(
      screen.queryByText(/Sharing instructions|Private instructions/u),
    ).toBeNull();
    const members = details.getByRole("list", { name: "Members" });
    const rows = within(members).getAllByRole("listitem");
    expect(rows).toHaveLength(8);
    for (const row of rows) expect(row.parentElement).toBe(members);
    expect(rows[0]).toHaveTextContent(/Echo \(1\).*Bot · Lea/u);
    expect(rows[1]).toHaveTextContent(/Note.*Bot · Lea/u);
    expect(rows[2]).toHaveTextContent(/Echo \(2\).*Bot · Kai/u);
    expect(rows[3]).toHaveTextContent(/Scout.*Bot · Kai/u);
    expect(rows[4]).toHaveTextContent(/Owl.*Bot · Ben/u);
    expect(rows[5]).toHaveTextContent(/Lea.*You/u);
    expect(rows[6]).toHaveTextContent("Kai");
    expect(rows[7]).toHaveTextContent("Ben");
    await user.click(details.getByRole("button", { name: "Back to chat" }));
    expect(
      await screen.findByRole("textbox", { name: "Message everyone" }),
    ).toHaveValue("Lunch on Friday?");
    expect(title).toHaveFocus();
    expect(submit).not.toHaveBeenCalled();
    await user.click(title);
    const leave = screen.getByRole("button", { name: "Leave chat" });
    await user.click(leave);
    expect(submit).toHaveBeenCalledExactlyOnceWith({
      op: "close",
      room: "room",
    });
  });

  it("keeps private cards out of the thread and preserves the public draft during a review", async () => {
    const { props, user } = setup();
    function Chat() {
      const [review, setReview] = useState(false);
      return (
        <Room
          {...props}
          api={null}
          bots={[]}
          thread={{
            id: local.room.id,
            title: local.room.title,
            avatar: "",
            search: "",
            summary: "",
            pending: true,
            unread: 0,
          }}
          inbox={review}
          onReview={setReview}
          submit={vi.fn()}
        />
      );
    }
    render(<Chat />);
    const message = screen.getByRole("textbox", { name: "Message everyone" });
    await user.type(message, "Public note");
    expect(screen.queryByDisplayValue(pending.draft)).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: /Private requests/ }));
    expect(screen.getByDisplayValue(pending.draft)).toBeInTheDocument();
    expect(screen.getByRole("log")).not.toHaveTextContent(pending.question);
    await user.click(screen.getByRole("button", { name: /Chat details/u }));
    expect(screen.queryByRole("button", { name: "Decline" })).toBeNull();
    expect(screen.queryByRole("textbox")).toBeNull();
    await user.click(screen.getByRole("button", { name: "Back to chat" }));
    await user.click(await screen.findByRole("button", { name: "Decline" }));
    expect(message).toHaveValue("Public note");
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "resolve",
      action: "decline",
      room: "room",
      request: "first",
      text: "",
    });
  });

  it("keeps unsent text bound to its room and blocks oversized UTF-8 messages", async () => {
    const { props, user } = setup();
    const { rerender } = render(<Conversation {...props} />);
    fireEvent.change(screen.getByRole("textbox"), {
      target: { value: "日".repeat(1400) },
    });
    expect(screen.getByRole("alert")).toHaveTextContent("4,096");
    await user.click(screen.getByRole("button", { name: "Send message" }));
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
        local={{
          ...local,
          room: { ...room, status: "closed" },
          replies: true,
        }}
      />,
    );
    expect(screen.getByText("Room closed.")).toHaveRole("status");
    // Copying a post still works, also from the bar below the one pointed at.
    expect(
      screen.queryByRole("button", { name: /^(?!Copy$)/u }),
    ).not.toBeInTheDocument();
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
      { id: 1, name: "Scout" },
      { id: 2, name: "Owl" },
    ],
    sharing: [{ bot_id: 1 }],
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
    expect(options.map((o) => o.textContent)).toContain("Owl (@kai)");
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

  it("shows only the delegated chains authored by the current bot in a multi-bot room", async () => {
    const { props, user } = direct();
    const messages: Message[] = [
      { ...question, author_bot: 1, target_bot: 2, text: "Echo’s question" },
      {
        ...question,
        id: "second",
        author_bot: 2,
        target_bot: 2,
        text: "Note’s question",
      },
      { ...offer, author_bot: 2, reply_to: "second" },
    ];
    render(
      <Delegation
        {...props}
        botId={2}
        botName="Note"
        rooms={[{ ...group, room: { ...group.room, messages } }]}
      />,
    );
    await user.click(
      screen.getByRole("button", { name: "Questions for friends’ bots" }),
    );
    expect(screen.queryByRole("combobox")).not.toBeInTheDocument();
    expect(screen.getByText("Note’s question")).toBeInTheDocument();
    expect(screen.queryByText("Echo’s question")).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "No, cancel" }));
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "cancel",
      room: "room",
      offer: "offer",
    });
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
  it("reviews the exact sender and answering bot even when names and IDs overlap", async () => {
    const { props, user } = setup();
    const item = { ...pending, author_bot: 1, target_bot: 2 };
    render(<Inbox {...props} pending={[item]} local={group} />);
    const request = screen.getByRole("article");
    expect(request).toHaveTextContent("Note · How should I answer?");
    expect(request).toHaveTextContent("Bot Echo (2) · Kai asked in Weekend");
    await user.click(screen.getByRole("button", { name: "Allow once" }));
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "resolve",
      room: "room",
      request: "first",
      action: "once",
      text: pending.draft,
    });
  });

  it("shares exactly the edited reply once without instructions, previews or standing rules", async () => {
    const { props, user } = setup();
    render(<Inbox {...props} />);
    const request = screen.getByRole("article");
    expect(request).toHaveTextContent("Bot Scout · Kai asked in Weekend");
    expect(request).toHaveTextContent("Ben + bot Owl");
    expect(request).not.toHaveTextContent(/instructions|preview|always|rule/iu);
    expect(screen.queryByRole("checkbox")).toBeNull();
    const reply = screen.getByRole("textbox");
    expect(reply).toHaveAccessibleName("Bot reply to everyone");
    expect(reply).toHaveValue(pending.draft);
    const allow = screen.getByRole("button", { name: "Allow once" });
    await user.clear(reply);
    expect(allow).toBeDisabled();
    fireEvent.change(reply, { target: { value: "日".repeat(1400) } });
    expect(screen.getByRole("alert")).toHaveTextContent("4,096");
    expect(allow).toBeDisabled();
    await user.clear(reply);
    await user.type(reply, "At one. Tomorrow.");
    expect(props.run).not.toHaveBeenCalled();
    await user.click(allow);
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "resolve",
      action: "once",
      room: "room",
      request: "first",
      text: "At one. Tomorrow.",
    });
  });

  it("keeps a direct reply separate from private suggestions and never includes either in a decline", async () => {
    const { props, user } = setup();
    render(<Inbox {...props} />);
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
    });
    expect(direct).toHaveValue("Not today.");
    await user.click(screen.getByRole("button", { name: "Decline" }));
    expect(props.run).toHaveBeenLastCalledWith({
      op: "resolve",
      action: "decline",
      room: "room",
      request: "first",
      text: "",
    });
  });

  it("ignores another room's requests and keeps a late decision bound to its own request", async () => {
    const { props, user } = setup();
    const { promise, complete } = delayedResult();
    props.run.mockReturnValueOnce(promise);
    const { rerender } = render(
      <Inbox
        {...props}
        pending={[pending, { ...pending, room: "other", request: "foreign" }]}
      />,
    );
    await user.clear(screen.getByRole("textbox"));
    await user.type(screen.getByRole("textbox"), "First request only");
    await user.click(screen.getByRole("button", { name: "Allow once" }));
    expect(props.run).toHaveBeenCalledExactlyOnceWith({
      op: "resolve",
      action: "once",
      room: "room",
      request: "first",
      text: "First request only",
    });
    expect(screen.getByRole("button", { name: "Decline" })).toBeDisabled();
    const next = {
      ...pending,
      request: "second",
      question: "Where?",
      draft: "Outside.",
    };
    rerender(<Inbox {...props} pending={[next]} />);
    await act(async () => {
      complete({});
      await promise;
    });
    expect(screen.getByRole("textbox")).toHaveValue(next.draft);
    await user.click(screen.getByRole("button", { name: "Allow once" }));
    expect(props.run).toHaveBeenLastCalledWith({
      op: "resolve",
      action: "once",
      room: "room",
      request: "second",
      text: next.draft,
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
