import { create } from "@bufbuild/protobuf";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, assert, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import type { Bot, ChatEvent, ChatRoom, Engine } from "../connection";
import { navigate } from "../shell/navigation";
import { Conversation } from "./Conversation";

const bot: Bot = { id: 1, name: "Scout", sessionId: 10n };
const ada: Bot = { id: 2, name: "Ada", sessionId: 12n };

function room(id: number, botId: number, title: string): ChatRoom {
  return {
    id,
    botId,
    members: [],
    title,
    folderId: null,
    pinned: false,
    archived: false,
    activity: 0,
  };
}

/**
 * Each event as its kind, text, and bot, the chat's own unless given; its
 * cursor is its place, from 1.
 */
type Logged = readonly [kind: string, text?: string, botId?: bigint];

const from = (chat: string, text: string): Logged => [
  "notice",
  `Notice from bot ${chat}:\n\n${text}`,
];
const to = (chat: string, text: string, by: Bot): Logged => [
  "notice_sent",
  `Notice to bot ${chat}:\n\n${text}`,
  BigInt(by.id),
];
const SITE = 'Old name (#2), chat "Old title" (#12)';
const BACKUPS = 'Scout (#1), chat "Backups" (#13)';

/** Scout leads it, with Ada. */
const crew: ChatRoom = { ...room(20, 1, "Launch crew"), members: [1, 2] };

const long = `**Moved** to 11:00.\u202E\n${"The countdown needs it. ".repeat(6)}`;

/** The chat `among`, or Scout's own, with `log`. */
function conversationIn(
  among: ChatRoom | undefined,
  ...log: readonly Logged[]
) {
  const sessionId = among === undefined ? bot.sessionId : BigInt(among.id);
  const events: readonly ChatEvent[] = log.map(
    ([kind, text = "", botId = 1n], index) =>
      create(EventSchema, {
        cursor: BigInt(index + 1),
        kind,
        text,
        botId,
        sessionId,
        actorId: 3n,
      }),
  );
  const engine: Engine = {
    status: "online",
    error: null,
    deviceId: 3n,
    key: "",
    bots: [bot, ada],
    nodes: [],
    defaultBrowser: false,
    devices: [],
    tree: {
      chats: [
        room(10, 1, "Release"),
        room(12, 2, "Launch site"),
        room(13, 1, "Backups"),
        { ...room(14, 1, "Old plans"), archived: true },
        crew,
      ],
      folders: [],
    },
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
  return (
    <Conversation engine={engine} bot={{ ...bot, sessionId }} room={among} />
  );
}

const conversation = (...log: readonly Logged[]) =>
  conversationIn(undefined, ...log);

/** The stacks shown, each with its row and whether it is open. */
function stacks() {
  return Array.from(
    screen
      .getByRole("log")
      .querySelectorAll<HTMLElement>('[data-slot="notices"]'),
    (stack) => {
      const details = stack.querySelector("details");
      const summary = stack.querySelector("summary");
      assert.isNotNull(details);
      assert.isNotNull(summary);
      return { stack, details, summary };
    },
  );
}

/** The only stack there is. */
function onlyStack() {
  const [first, ...rest] = stacks();
  assert.isDefined(first);
  expect(rest).toEqual([]);
  return first;
}

afterEach(() => {
  navigate("chat", null, "replace");
});

describe("NoticeStack", () => {
  it("folds consecutive notices into one row with their number and the latest text", async () => {
    const user = userEvent.setup();
    render(
      conversation(
        ["user", "Hi"],
        from(SITE, long),
        [
          "notice_sent",
          'Notice to bot Scout (#1), chat "Gone" (#99):\n\nNoted',
        ],
        from(BACKUPS, "All seven runs are complete."),
        ["user", "Thanks"],
        from(BACKUPS, "One more run is done."),
      ),
    );
    const [three, single] = stacks();
    assert.isDefined(three);
    assert.isDefined(single);
    expect(stacks()).toHaveLength(2);
    expect(three.details.open).toBe(false);
    expect(three.summary).toHaveTextContent(
      "3 notices Notice: From Backups: All seven runs are complete.",
    );
    expect(single.summary).toHaveTextContent(
      /^Notice: From Backups: One more run is done\.$/u,
    );

    await user.click(three.summary);
    const entries = within(three.stack).getAllByRole("listitem");
    expect(entries).toHaveLength(3);
    // Whole, as plain text, with hidden characters shown.
    expect(entries[0]).toHaveTextContent(
      "From Launch site · Ada**Moved** to 11:00.U+202E The countdown",
    );
    expect(entries[1]).toHaveTextContent("To GoneNoted");
    expect(entries[2]).toHaveTextContent("From Backups");
    for (const entry of entries) {
      expect(entry).toBeVisible();
    }
  });

  it("takes a new notice in while open, without closing", async () => {
    const user = userEvent.setup();
    const { rerender } = render(conversation(from(SITE, "First")));
    const { details, summary } = onlyStack();
    await user.click(summary);
    expect(details.open).toBe(true);

    rerender(conversation(from(SITE, "First"), from(BACKUPS, "Second")));
    const joined = onlyStack();
    expect(joined.details).toBe(details);
    expect(joined.details.open).toBe(true);
    expect(joined.summary).toHaveTextContent("2 notices");
    expect(screen.getByText("First")).toBeVisible();
    expect(screen.getByText("Second", { selector: "p" })).toBeVisible();
  });

  it("opens and names the notice whose reply failed, right above that reply", () => {
    const waiting = [
      from(SITE, "First"),
      from(BACKUPS, "Second"),
      ["ai_started", "2"],
    ] as const;
    const { rerender } = render(conversation(...waiting));
    expect(onlyStack().details.open).toBe(false);

    rerender(
      conversation(
        ...waiting,
        ["ai_failed", "limited"],
        from(BACKUPS, "Third"),
      ),
    );
    // One that came in later is not of the same run.
    const [failed, later] = stacks();
    expect(stacks()).toHaveLength(2);
    expect(failed?.details.open).toBe(true);
    expect(later?.details.open).toBe(false);
    assert.isDefined(failed);
    const [first, second] = within(failed.stack).getAllByRole("listitem");
    expect(first).not.toHaveTextContent("reply failed");
    expect(second).toHaveTextContent("From Backups · reply failedSecond");
    expect(failed.stack.nextElementSibling).toHaveTextContent("Reply failed");
  });

  it("links to the other chat by its current name, without opening the row", async () => {
    const user = userEvent.setup();
    render(conversation(from(SITE, long)));
    const { details } = onlyStack();
    const link = screen.getByRole("link", { name: "Launch site" });
    expect(link).toHaveAttribute("href", "/chats/12");
    await user.click(link);
    expect(window.location.pathname).toBe("/chats/12");
    expect(details.open).toBe(false);
  });

  it("names a chat that is archived or gone without a link", () => {
    render(
      conversation(
        from('Scout (#1), chat "Plans" (#14)', "Archived"),
        ["user", "Hi"],
        from('Eve (#9), chat "Attic" (#99)', "Gone"),
        ["user", "Hello"],
        from("Eve (#9), chat (#98)", "Untitled"),
        ["user", "Bye"],
        from('Eve (#9), chat "General" (#97)', "Default"),
      ),
    );
    expect(stacks().map(({ summary }) => summary.textContent)).toEqual([
      "Notice: From Old plans: Archived",
      "Notice: From Attic · Eve: Gone",
      "Notice: From Chat with Eve: Untitled",
      "Notice: From Chat with Eve: Default",
    ]);
    expect(within(screen.getByRole("log")).queryAllByRole("link")).toHaveLength(
      0,
    );
  });

  it("names a group by its title, the member that sent it, and links to it", async () => {
    const user = userEvent.setup();
    render(
      conversation(
        from('Old name (#2), chat "Old crew" (#20)', "Moved to 11:00."),
      ),
    );
    const { stack, summary } = onlyStack();
    expect(summary).toHaveTextContent(
      "From Launch crew · Ada: Moved to 11:00.",
    );
    // It came in for the only bot here, which nothing has to name.
    expect(stack).not.toHaveTextContent("Scout");
    await user.click(screen.getByRole("link", { name: "Launch crew" }));
    expect(window.location.pathname).toBe("/chats/20");
  });

  it("does not name the bot of a direct chat over what it sent", () => {
    render(
      conversation(
        ["user", "Hi"],
        ["ai_started", "1"],
        to(SITE, "First", bot),
        ["assistant", "Done"],
      ),
    );
    expect(onlyStack().stack).toHaveTextContent(
      /^Notice: To Launch site · Ada: First/u,
    );
  });

  it("keeps what each member of a group sent apart, under its name", () => {
    render(
      conversationIn(
        crew,
        ["user", "Hi"],
        ["ai_started", "1", 1n],
        ["ai_started", "1", 2n],
        to(BACKUPS, "One", bot),
        to(SITE, "Two", ada),
        to(BACKUPS, "Three", ada),
        ["assistant", "Done", 1n],
        ["assistant", "Told both", 2n],
      ),
    );
    const [scouts, adas] = stacks();
    expect(stacks()).toHaveLength(2);
    // The bot of the other chat shows only where it is not the sender's.
    expect(scouts?.stack).toHaveTextContent(/^Notice: To Backups: One Scout/u);
    expect(adas?.stack).toHaveTextContent(
      /^2 notices Notice: To Backups · Scout: Three Ada/u,
    );
    // The words after them have the avatar, so they say the name again.
    expect(scouts?.stack.nextElementSibling).toHaveTextContent(/^ScoutDone/u);
    expect(adas?.stack.nextElementSibling).toHaveTextContent(/^AdaTold both/u);
  });

  it("does not repeat the member's name on a notice after its words", () => {
    render(
      conversationIn(
        crew,
        ["user", "@Ada hi", 2n],
        ["ai_started", "1", 2n],
        ["ai_boundary", "7", 2n],
        to(SITE, "First", ada),
        ["assistant", "Moved. Bye", 2n],
      ),
    );
    const { stack } = onlyStack();
    expect(stack.previousElementSibling).toHaveTextContent(/^AdaMoved\./u);
    expect(stack).toHaveTextContent(/^Notice: To Launch site: First/u);
  });

  it("gives the keyboard the row, then the links it shows", async () => {
    const user = userEvent.setup();
    render(conversation(from(SITE, "First"), from(BACKUPS, "Second")));
    const { summary } = onlyStack();
    // Closed, the links are out of reach; the row names the latest chat.
    expect(within(summary).queryByRole("link")).toBeNull();
    screen.getByRole("log").focus();
    await user.tab();
    expect(summary).toHaveFocus();
    await user.click(summary);
    await user.tab();
    expect(screen.getByRole("link", { name: "Launch site" })).toHaveFocus();
    await user.tab();
    expect(screen.getByRole("link", { name: "Backups" })).toHaveFocus();
    await user.keyboard("{Enter}");
    expect(window.location.pathname).toBe("/chats/13");
  });
});
