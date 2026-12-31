import { create } from "@bufbuild/protobuf";
import { act, render, screen, within } from "@testing-library/react";
import type { ComponentProps } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import type { BotAvatar } from "../bots/BotAvatar";
import type { Bot, ChatEvent, ChatRoom, Engine } from "../connection";
import type { AskRequest } from "./asking/types";
import { Conversation } from "./Conversation";
import { SETTLED_MS } from "./useMoods";

vi.mock(import("../bots/BotAvatar"), () => ({
  BotAvatar: ({ name, mood, alive }: ComponentProps<typeof BotAvatar>) => (
    <span
      data-avatar={`${name} ${mood ?? "idle"}${alive === true ? " alive" : ""}`}
    />
  ),
}));

const scout: Bot = { id: 1, name: "Scout", sessionId: 10n };
const bots: readonly Bot[] = [
  scout,
  { id: 2, name: "Ada", sessionId: 20n },
  { id: 3, name: "Bo", sessionId: 30n },
];
const crew: ChatRoom = {
  id: 10,
  botId: 1,
  members: [1, 2, 3],
  title: "Crew",
  folderId: null,
  pinned: false,
  archived: false,
  activity: 1,
};

let cursor = 0n;

function event(
  kind: string,
  text = "",
  botId = 1n,
  fields: { sessionId?: bigint; approvalId?: bigint } = {},
): ChatEvent {
  cursor += 1n;
  return create(EventSchema, {
    cursor,
    kind,
    text,
    botId,
    sessionId: scout.sessionId,
    actorId: 3n,
    ...fields,
  });
}

function question(botId: number): AskRequest {
  return {
    request_id: "a".repeat(32),
    session_id: "10",
    bot_id: String(botId),
    turn: "1",
    expires_at_ms: Date.now() + 60_000,
    prompt: {
      title: "Which one?",
      questions: [{ id: "one", type: "boolean", title: "This one?" }],
    },
  };
}

interface Shown {
  readonly status?: Engine["status"];
  readonly asks?: readonly AskRequest[];
  readonly bot?: Bot;
}

/** Shows a chat, a group with a `room`, whose log then grows. */
function open(before: readonly ChatEvent[], room?: ChatRoom) {
  let events = before;
  let shown: Shown = {};
  const actions = {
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
  const view = () => (
    <Conversation
      engine={{
        status: shown.status ?? "online",
        error: null,
        deviceId: 3n,
        key: "",
        bots,
        nodes: [],
        defaultBrowser: false,
        devices: [],
        events,
        ...actions,
      }}
      bot={shown.bot ?? scout}
      room={room}
      asking={{
        requests: shown.asks ?? [],
        missed: new Set(),
        cards: [],
        settled: true,
        reload: vi.fn(),
        submit: vi.fn(),
      }}
    />
  );
  const { rerender } = render(view());
  return {
    log: (...more: readonly ChatEvent[]) => {
      events = [...events, ...more];
      rerender(view());
    },
    show: (next: Shown) => {
      shown = { ...shown, ...next };
      rerender(view());
    },
  };
}

const avatars = (within: HTMLElement) =>
  Array.from(
    within.querySelectorAll<HTMLElement>("[data-avatar]"),
    (each) => each.dataset["avatar"],
  );
const header = () => avatars(screen.getByRole("heading", { level: 2 }));
const rows = () => avatars(within(screen.getByRole("log")).getByRole("list"));
const wait = (ms: number) => {
  act(() => {
    vi.advanceTimersByTime(ms);
  });
};

beforeEach(() => {
  cursor = 0n;
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("the avatars of a direct chat", () => {
  it("follow a turn, and rest a moment after it ended well", () => {
    const chat = open([event("user", "Hello")]);
    expect(header()).toEqual(["Scout idle alive"]);
    chat.log(event("ai_started"));
    expect(header()).toEqual(["Scout thinking alive"]);
    expect(rows()).toEqual(["Scout thinking alive"]);

    chat.log(event("ai_tool", "/time"));
    expect(header()).toEqual(["Scout working alive"]);
    expect(rows()).toEqual(["Scout working alive"]);

    chat.log(event("result", "ok"), event("assistant", "Noon"));
    expect(header()).toEqual(["Scout done alive"]);
    expect(rows()).toEqual(["Scout done alive"]);
    wait(SETTLED_MS - 1);
    expect(header()).toEqual(["Scout done alive"]);
    wait(1);
    expect(header()).toEqual(["Scout idle alive"]);
    expect(rows()).toEqual(["Scout idle"]);
  });

  it("do not celebrate a reply that was there before", () => {
    const chat = open([
      event("user", "Hello"),
      event("ai_started"),
      event("assistant", "Hi"),
    ]);
    expect(header()).toEqual(["Scout idle alive"]);
    expect(rows()).toEqual(["Scout idle"]);

    // Nor one that ended while the connection was gone.
    chat.log(event("user", "And now?"), event("ai_started"));
    chat.show({ status: "offline" });
    expect(header()).toEqual(["Scout offline alive"]);
    expect(rows()).toEqual(["Scout idle", "Scout offline alive"]);
    chat.log(event("assistant", "Now"));
    chat.show({ status: "online" });
    expect(header()).toEqual(["Scout idle alive"]);
    expect(rows()).toEqual(["Scout idle", "Scout idle"]);
  });

  it.each([
    ["ai_failed", "blocked"],
    ["ai_cancelled", "stopped"],
  ])("keep what %s left until something new happens", (kind, mood) => {
    const chat = open([event("user", "Hello"), event("ai_started")]);
    chat.log(event(kind));
    expect(rows()).toEqual([`Scout ${mood} alive`]);
    wait(SETTLED_MS);
    expect(header()).toEqual([`Scout ${mood} alive`]);
    expect(rows()).toEqual([`Scout ${mood}`]);

    chat.log(event("user", "Again"));
    expect(header()).toEqual(["Scout idle alive"]);
    expect(rows()).toEqual(["Scout idle"]);
    chat.log(event("ai_started"));
    expect(rows()).toEqual(["Scout idle", "Scout thinking alive"]);
  });

  it("show a question over the turn that asks it, and an approval over both", () => {
    const chat = open([event("user", "Hello"), event("ai_started")]);
    chat.show({ asks: [question(1)] });
    expect(header()).toEqual(["Scout asking alive"]);
    chat.log(event("approval_requested", "/run ls", 1n, { approvalId: 7n }));
    expect(header()).toEqual(["Scout waiting alive"]);
    chat.show({ status: "offline" });
    expect(header()).toEqual(["Scout offline alive"]);
  });

  it("are not offline while the page first connects", () => {
    const chat = open([]);
    chat.show({ status: "connecting" });
    expect(header()).toEqual(["Scout idle alive"]);
  });

  it("leave nothing of a chat to the next one", () => {
    const chat = open([event("user", "Hello"), event("ai_started")]);
    chat.log(event("assistant", "Hi"));
    expect(header()).toEqual(["Scout done alive"]);
    chat.show({ bot: { ...scout, sessionId: 11n } });
    expect(header()).toEqual(["Scout idle alive"]);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("do not show what a guest does", () => {
    const chat = open([event("user", "@Ada Hello", 2n)]);
    chat.log(event("ai_started", "", 2n));
    expect(header()).toEqual(["Scout idle alive"]);
    expect(rows()).toEqual(["Ada thinking alive"]);
  });
});

describe("the avatars of a group", () => {
  it("show only the bot it is about", () => {
    const chat = open([event("user", "@Ada Hello", 2n)], crew);
    chat.log(event("ai_started", "", 2n));
    expect(header()).toEqual(["Scout idle alive", "Ada thinking alive"]);
    expect(rows()).toEqual(["Ada thinking alive"]);
    chat.log(event("ai_started", "", 1n));
    chat.show({ asks: [question(1)] });
    expect(header()).toEqual(["Scout asking alive", "Ada thinking alive"]);

    chat.log(event("assistant", "Hi", 2n));
    expect(header()).toEqual(["Scout asking alive", "Ada done alive"]);
    expect(rows()).toEqual(["Ada done alive", "Scout asking alive"]);
  });
});
