import { create } from "@bufbuild/protobuf";
import { act, fireEvent, renderHook } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import type { ChatEvent, Engine } from "../connection";
import { useUnread } from "./useUnread";

const DEVICE = 3n;
const OTHER_DEVICE = 4n;
const OPEN = 10;
const OTHER = 20;

type Feed = Pick<Engine, "events" | "deviceId" | "log" | "tail">;

function event(
  cursor: number,
  kind: string,
  extra: Partial<
    Pick<ChatEvent, "text" | "actorId" | "botId" | "imageCount">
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

/** The unread counts of an engine that is online with `history`. */
function follow(
  history: readonly ChatEvent[] = [],
  reading: number | null = null,
) {
  let feed: Feed = { events: history, deviceId: DEVICE, log: 1, tail: 0n };
  let readingId = reading;
  const { result, rerender } = renderHook(
    (props: { readonly feed: Feed; readonly readingId: number | null }) =>
      useUnread(props.feed, props.readingId),
    { initialProps: { feed, readingId } },
  );
  const show = () => {
    rerender({ feed, readingId });
  };
  return {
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
