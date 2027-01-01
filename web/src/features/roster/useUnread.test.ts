import { create } from "@bufbuild/protobuf";
import { act, fireEvent, renderHook } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import {
  EventSchema,
  PostSchema,
} from "../../generated/croffle/v1/envelope_pb";
import type { ChatEvent, ChatRoom, Engine } from "../connection";
import { setUnreadCount } from "../../nativeNotifications";
import { useUnread, useUnreadBadge, type RoomSeats } from "./useUnread";

vi.mock(import("../../nativeNotifications"), async (importOriginal) => ({
  ...(await importOriginal()),
  setUnreadCount: vi.fn(),
}));

const DEVICE = 3n;
const OTHER_DEVICE = 4n;
const OPEN = 10;
const OTHER = 20;

type Feed = Pick<Engine, "events" | "deviceId" | "log" | "tail" | "markRead">;

function event(
  cursor: number,
  kind: string,
  extra: Partial<
    Pick<ChatEvent, "text" | "actorId" | "botId" | "imageCount" | "post">
  > & {
    readonly room?: number;
  } = {},
): ChatEvent {
  const { room = OTHER, ...fields } = extra;
  return create(EventSchema, {
    cursor: BigInt(cursor),
    kind,
    sessionId: BigInt(room),
    botId: 1n,
    actorId: DEVICE,
    text: "words",
    ...fields,
  });
}

/** What the log says once another device read what `mark` names. */
function read(cursor: number, mark: string): ChatEvent {
  return event(cursor, "chat_read", {
    room: 0,
    botId: 0n,
    actorId: OTHER_DEVICE,
    text: mark,
  });
}

/** The unread counts of an engine that is online with `history`. */
function follow(
  history: readonly ChatEvent[] = [],
  reading: number | null = null,
) {
  const markRead = vi.fn<NonNullable<Engine["markRead"]>>();
  let feed: Feed = {
    events: history,
    deviceId: DEVICE,
    log: 1,
    tail: 0n,
    markRead,
  };
  let readingId = reading;
  let seats: RoomSeats | undefined;
  const { result, rerender } = renderHook(
    (props: {
      readonly feed: Feed;
      readonly readingId: number | null;
      readonly seats: RoomSeats | undefined;
    }) => useUnread(props.feed, props.readingId, props.seats),
    { initialProps: { feed, readingId, seats } },
  );
  const show = () => {
    rerender({ feed, readingId, seats });
  };
  return {
    /** The chats told as read so far, each with the cursor. */
    reports: () =>
      markRead.mock.calls.map(([mark]) =>
        "chat" in mark ? [mark.chat, Number(mark.cursor)] : mark,
      ),
    counts: () => Object.fromEntries(result.current),
    current: () => result.current,
    /** Events that arrive together, as after a reconnect. */
    arrive: (...events: readonly ChatEvent[]) => {
      feed = { ...feed, events: [...feed.events, ...events] };
      show();
    },
    engine: (next: Partial<Feed>) => {
      feed = { ...feed, ...next };
      show();
    },
    read: (id: number | null) => {
      readingId = id;
      show();
    },
    seat: (next: RoomSeats) => {
      seats = next;
      show();
    },
  };
}

function setVisibility(state: DocumentVisibilityState) {
  vi.spyOn(document, "visibilityState", "get").mockReturnValue(state);
  act(() => {
    fireEvent(document, new Event("visibilitychange"));
  });
}

afterEach(() => {
  vi.restoreAllMocks();
});

describe("useUnread", () => {
  it("counts what arrives after the first replay, not the replay", () => {
    const unread = follow();
    unread.engine({ log: 2, tail: null });
    unread.engine({ events: [event(1, "assistant")], tail: 0n });
    expect(unread.counts()).toEqual({});

    unread.arrive(event(2, "assistant"));
    unread.arrive(event(3, "assistant"), event(4, "assistant", { room: 30 }));
    expect(unread.counts()).toEqual({ [OTHER]: 2, 30: 1 });
  });

  it("does not count a transcript imported from another device as new messages", () => {
    const unread = follow();
    unread.arrive(
      event(1, "import_user_part", { actorId: OTHER_DEVICE }),
      event(2, "import_user", { actorId: OTHER_DEVICE }),
      event(3, "import_assistant_part"),
      event(4, "import_assistant", { imageCount: 1 }),
    );
    expect(unread.counts()).toEqual({});
    unread.arrive(event(5, "assistant"));
    expect(unread.counts()).toEqual({ [OTHER]: 1 });
  });

  it("counts no message that was taken back, but the next one", () => {
    const unread = follow();
    unread.arrive(event(1, "assistant"), event(2, "assistant", { room: 30 }));
    unread.engine({
      events: [
        event(2, "assistant", { room: 30 }),
        event(3, "chat_rewound", { text: "1:1" }),
      ],
    });
    expect(unread.counts()).toEqual({ 30: 1 });
    unread.arrive(event(4, "assistant"));
    expect(unread.counts()).toEqual({ [OTHER]: 1, 30: 1 });
  });

  it("counts the reply a notice started, not the notice", () => {
    const unread = follow();
    unread.arrive(event(1, "notice"), event(2, "notice_sent", { room: 30 }));
    expect(unread.counts()).toEqual({});
    unread.arrive(event(3, "ai_started"), event(4, "assistant"));
    expect(unread.counts()).toEqual({ [OTHER]: 1 });
  });

  it("counts the first message of an empty log", () => {
    const unread = follow();
    unread.arrive(event(1, "assistant"));
    expect(unread.counts()).toEqual({ [OTHER]: 1 });
  });

  it("counts a reply once, when it is complete", () => {
    const unread = follow();
    unread.arrive(event(1, "ai_started", { text: "" }));
    unread.arrive(event(2, "ai_delta"));
    unread.arrive(event(3, "ai_tool"), event(4, "result"));
    unread.arrive(event(5, "assistant_part"));
    const before = unread.current();
    expect(before.size).toBe(0);

    unread.arrive(event(6, "assistant", { text: "\n" }));
    expect(unread.counts()).toEqual({ [OTHER]: 1 });
  });

  it("counts each group member's reply", () => {
    const unread = follow();
    unread.arrive(event(1, "assistant"), event(2, "assistant", { botId: 2n }));
    expect(unread.counts()).toEqual({ [OTHER]: 2 });
  });

  it("does not count a reply without words, or one that did not complete", () => {
    const unread = follow();
    unread.arrive(
      event(1, "assistant", { text: "" }),
      event(2, "ai_cancelled", { text: "" }),
      event(3, "ai_failed", { text: "unavailable" }),
    );
    expect(unread.counts()).toEqual({});
  });

  it("counts what others post in a room since the user came, once the room is known", () => {
    const post = (
      cursor: number,
      author: string,
      { authorBot = 0n, step = "message", batch = "", text = "Hello" } = {},
    ) =>
      event(cursor, step === "note" ? "post_note" : "post", {
        botId: 0n,
        text,
        post: create(PostSchema, {
          id: String(cursor),
          author,
          authorBot,
          step,
          batch,
          roomSeq: BigInt(cursor),
        }),
      });
    const { arrive, counts, seat, read } = follow([]);
    arrive(
      post(1, "kai"),
      post(2, "kai"),
      post(3, "me"),
      post(4, "me", { authorBot: 1n, step: "reply" }),
      post(5, "kai", { batch: "both" }),
      post(6, "kai", { batch: "both" }),
      post(7, "kai", { step: "confirm" }),
      post(8, "kai", { step: "note" }),
      // The bot chose to say nothing.
      post(9, "kai", { authorBot: 1n, step: "reply", text: "(no reply)" }),
    );
    expect(counts()).toEqual({});
    // The first was there before the user.
    seat(new Map([[OTHER, { me: "me", joinedAfter: 1 }]]));
    expect(counts()).toEqual({ [OTHER]: 3 });
    read(OTHER);
    expect(counts()).toEqual({});
  });

  it("counts images a bot sent without words", () => {
    const unread = follow();
    unread.arrive(
      event(1, "assistant_images", { text: "", imageCount: 2 }),
      event(2, "assistant", { text: "" }),
    );
    expect(unread.counts()).toEqual({ [OTHER]: 1 });
  });

  it("counts another device's messages, never this one's", () => {
    const unread = follow();
    unread.arrive(
      event(1, "user"),
      event(2, "user", { actorId: OTHER_DEVICE }),
    );
    expect(unread.counts()).toEqual({ [OTHER]: 1 });
  });

  it("keeps the same counts while nothing to read arrives", () => {
    const unread = follow();
    unread.arrive(event(1, "assistant"));
    const before = unread.current();
    unread.arrive(event(2, "ai_started"));
    unread.arrive(event(3, "ai_delta"));
    expect(unread.current()).toBe(before);
  });

  it("does not count the chat being read, and clears one once it opens", () => {
    const unread = follow([], OPEN);
    unread.arrive(event(1, "assistant", { room: OPEN }), event(2, "assistant"));
    expect(unread.counts()).toEqual({ [OTHER]: 1 });

    unread.read(OTHER);
    expect(unread.counts()).toEqual({});
    unread.read(OPEN);
    expect(unread.counts()).toEqual({});
  });

  it("counts for the last chat while a phone shows the list instead", () => {
    const unread = follow([], OPEN);
    unread.read(null);
    unread.arrive(event(1, "assistant", { room: OPEN }));
    expect(unread.counts()).toEqual({ [OPEN]: 1 });

    unread.read(OPEN);
    expect(unread.counts()).toEqual({});
  });

  it("counts for the open chat while the page is hidden, until it shows", () => {
    const unread = follow([], OPEN);
    setVisibility("hidden");
    unread.arrive(event(1, "assistant", { room: OPEN }), event(2, "assistant"));
    expect(unread.counts()).toEqual({ [OPEN]: 1, [OTHER]: 1 });

    setVisibility("visible");
    expect(unread.counts()).toEqual({ [OTHER]: 1 });
  });

  it("keeps its counts when old events leave the memory", () => {
    const unread = follow();
    unread.arrive(event(1, "assistant"), event(2, "assistant"));
    unread.engine({ events: [event(2, "assistant"), event(3, "assistant")] });
    expect(unread.counts()).toEqual({ [OTHER]: 3 });
  });

  it("clears what another device read and keeps what came after it", () => {
    const unread = follow();
    unread.arrive(
      event(1, "assistant"),
      event(2, "assistant", { room: 30 }),
      event(3, "assistant"),
    );
    unread.arrive(read(4, `chat:${String(OTHER)}:2`));
    expect(unread.counts()).toEqual({ [OTHER]: 1, 30: 1 });
    unread.arrive(event(5, "assistant"), read(6, `chat:${String(OTHER)}:3`));
    expect(unread.counts()).toEqual({ [OTHER]: 1, 30: 1 });
    unread.arrive(read(7, `chat:${String(OTHER)}:6`));
    expect(unread.counts()).toEqual({ 30: 1 });
  });

  it("ends at zero after a reconnect that brings messages and their mark", () => {
    const unread = follow([event(1, "assistant")]);
    unread.arrive(
      event(2, "assistant"),
      event(3, "assistant"),
      read(4, `chat:${String(OTHER)}:3`),
    );
    expect(unread.counts()).toEqual({});
  });

  it.each([
    "",
    "chat:20",
    "chat:20:",
    "chat:20:0",
    "chat:20:-9",
    "chat:20:9.5",
    "chat:x:9",
    "chat:20:9 ",
    "chat:20:9999999999999999",
    "room:20:9",
  ])("ignores the mark %j", (mark) => {
    const unread = follow();
    unread.arrive(event(1, "assistant"));
    unread.arrive(read(2, mark));
    expect(unread.counts()).toEqual({ [OTHER]: 1 });
  });

  it("takes what another device read off the app badge", () => {
    const chats = new Map([[OTHER, {} as ChatRoom]]);
    const initialProps: Feed = {
      events: [],
      deviceId: DEVICE,
      log: 1,
      tail: 0n,
    };
    const { rerender } = renderHook(
      (feed: Feed) => {
        useUnreadBadge(true, chats, useUnread(feed, null), undefined);
      },
      { initialProps },
    );
    const replies = [event(1, "assistant"), event(2, "assistant")];
    rerender({ ...initialProps, events: replies });
    expect(setUnreadCount).toHaveBeenLastCalledWith(2);
    rerender({
      ...initialProps,
      events: [...replies, read(3, `chat:${String(OTHER)}:2`)],
    });
    expect(setUnreadCount).toHaveBeenLastCalledWith(0);
  });

  it("tells once that a chat opened, with the newest cursor of any chat", () => {
    const unread = follow([event(1, "assistant"), event(2, "user")]);
    unread.arrive(event(3, "assistant", { room: 30 }));
    expect(unread.reports()).toEqual([]);
    unread.read(OTHER);
    unread.arrive(event(4, "assistant", { room: 30 }), event(5, "ai_started"));
    expect(unread.reports()).toEqual([[OTHER, 3]]);

    unread.read(null);
    unread.read(OTHER);
    expect(unread.reports()).toEqual([
      [OTHER, 3],
      [OTHER, 5],
    ]);
  });

  it("tells again of each message that arrives while the chat is read", () => {
    const unread = follow([event(1, "assistant")], OTHER);
    unread.arrive(event(2, "user"));
    unread.arrive(event(3, "ai_started"), event(4, "ai_delta"));
    unread.arrive(event(5, "assistant_images", { text: "" }));
    unread.arrive(event(6, "assistant"), event(7, "ai_started", { room: 30 }));
    expect(unread.reports()).toEqual([
      [OTHER, 1],
      [OTHER, 2],
      [OTHER, 5],
      [OTHER, 7],
    ]);
  });

  it("tells nothing while the page is hidden, until it shows", () => {
    setVisibility("hidden");
    const unread = follow([event(1, "assistant")], OTHER);
    unread.arrive(event(2, "assistant"));
    expect(unread.reports()).toEqual([]);
    setVisibility("visible");
    expect(unread.reports()).toEqual([[OTHER, 2]]);
  });

  it("tells nothing before the first replay is complete", () => {
    const unread = follow([], OTHER);
    unread.engine({ log: 2, tail: null });
    expect(unread.reports()).toEqual([]);
    unread.engine({ events: [event(1, "assistant")], tail: 0n });
    expect(unread.reports()).toEqual([[OTHER, 1]]);
  });

  it("starts over with the log, whose replay is history again", () => {
    const unread = follow();
    unread.arrive(event(8, "assistant"));
    expect(unread.counts()).toEqual({ [OTHER]: 1 });

    unread.engine({ events: [], log: 2, tail: null });
    expect(unread.counts()).toEqual({});
    unread.engine({ events: [event(1, "assistant")], tail: 0n });
    expect(unread.counts()).toEqual({});
    unread.arrive(event(2, "assistant"));
    expect(unread.counts()).toEqual({ [OTHER]: 1 });
  });
});
