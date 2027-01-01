import { create } from "@bufbuild/protobuf";
import { act, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import type {
  ChatEvent,
  ChatHistory,
  Engine,
  HistoryPage,
} from "../connection";
import { settleArchive } from "./archive";
import { ChatHistories } from "./histories";
import { buildTimeline } from "./timeline";
import {
  KEPT,
  PAGE,
  WINDOW,
  useChatHistory,
  type ChatHistoryWindow,
} from "./useChatHistory";

const OWN = 10n;
const OTHER = 20n;
/** Global events the engine replays to a new connection. */
const RECENT = 100;

function event(
  cursor: number,
  kind = "user",
  sessionId = OWN,
  approvalId = 0n,
  botId = 1n,
): ChatEvent {
  return create(EventSchema, {
    cursor: BigInt(cursor),
    kind,
    botId,
    sessionId,
    approvalId,
    text: `${kind} ${String(cursor)}`,
  });
}

/** A log whose odd cursors belong to the open session, even to another. */
function interleaved(count: number): ChatEvent[] {
  return Array.from({ length: count }, (_, index) =>
    event(index + 1, "user", index % 2 === 0 ? OWN : OTHER),
  );
}

/** The engine's history endpoint over `log`. */
function answer(
  log: readonly ChatEvent[],
  sessionId: bigint,
  page: HistoryPage,
): ChatHistory {
  const own = log.filter((item) => item.sessionId === sessionId);
  if ("before" in page) {
    const below = own.filter((item) => item.cursor < page.before);
    return { events: below.slice(-PAGE), more: below.length > PAGE };
  }
  const above = own.filter((item) => item.cursor > page.after);
  return { events: above.slice(0, PAGE), more: above.length > PAGE };
}

function serve(log: readonly ChatEvent[]) {
  return vi.fn((sessionId: bigint, page: HistoryPage) =>
    Promise.resolve(answer(log, sessionId, page)),
  );
}

/** A history endpoint that answers only when told to. */
function deferred() {
  const pending: {
    sessionId: bigint;
    page: HistoryPage;
    resolve: (history: ChatHistory) => void;
    reject: (error: Error) => void;
  }[] = [];
  const history = vi.fn(
    (sessionId: bigint, page: HistoryPage) =>
      new Promise<ChatHistory>((resolve, reject) => {
        pending.push({ sessionId, page, resolve, reject });
      }),
  );
  return { history, pending };
}

/** What a fresh connection holds: the newest `RECENT` events. */
function recent(log: readonly ChatEvent[]): Partial<Engine> {
  const events = log.slice(-RECENT);
  return { events, tail: events[0]?.cursor ?? 0n };
}

function engineWith(overrides: Partial<Engine> = {}): Engine {
  return {
    status: "online",
    error: null,
    deviceId: 3n,
    key: "key",
    log: 1,
    bots: [],
    nodes: [],
    defaultBrowser: false,
    devices: [],
    events: [],
    tail: 0n,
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

function mount(engine: Engine, sessionId = OWN, histories?: ChatHistories) {
  return renderHook(
    (props: { engine: Engine; sessionId: bigint }) =>
      useChatHistory(props.engine, props.sessionId, histories),
    { initialProps: { engine, sessionId } },
  );
}

/** Lets answered history requests and the renders they cause settle. */
async function settle() {
  await act(async () => {
    // Enough for a message asked for that takes several pages in a row.
    for (let round = 0; round < 200; round += 1) {
      await Promise.resolve();
    }
  });
}

function cursors(events: readonly ChatEvent[]): number[] {
  return events.map((item) => Number(item.cursor));
}

/** The session's logged events from `events[0]` through its last one. */
function span(log: readonly ChatEvent[], events: readonly ChatEvent[]) {
  const first = events[0]?.cursor ?? 0n;
  const last = events.at(-1)?.cursor ?? 0n;
  return cursors(
    log.filter(
      (item) =>
        item.sessionId === OWN && item.cursor >= first && item.cursor <= last,
    ),
  );
}

describe("useChatHistory", () => {
  it("is the session's live events, never paged, without a history endpoint", () => {
    const events = interleaved(10);
    const { result } = mount(engineWith({ events }));

    expect(cursors(result.current.events)).toEqual([1, 3, 5, 7, 9]);
    expect(result.current.older).toBe(false);
    expect(result.current.newer).toBe(false);
    expect(result.current.loading).toBeNull();
  });

  it("updates reactions on an older window while the newer live tail is out of page", async () => {
    const log = interleaved(800);
    const current = engineWith({ ...recent(log), history: serve(log) });
    const { result, rerender } = mount(current);
    await settle();
    for (let page = 0; page < 5 && !result.current.newer; page += 1) {
      act(() => {
        result.current.loadOlder();
      });
      await settle();
    }
    expect(result.current.newer).toBe(true);
    const target = result.current.events[0];
    if (target === undefined) throw new Error("no history target");
    const reaction = create(EventSchema, {
      cursor: 900n,
      kind: "chat_react",
      sessionId: OWN,
      botId: 1n,
      actorId: 1n,
      text: `{"of":${String(target.cursor)},"emoji":"🇰🇷","on":true,"by":"bot"}`,
    });
    rerender({
      engine: {
        ...current,
        events: [...current.events, reaction],
        chatReactionChanges: new Map([[target.cursor, [reaction]]]),
      },
      sessionId: OWN,
    });
    expect(
      result.current.events.find(({ cursor }) => cursor === target.cursor)
        ?.chatReactions,
    ).toMatchObject({
      changed: 900n,
      reactions: [{ emoji: "🇰🇷", by: ["bot"] }],
    });
    expect(
      result.current.events.some(({ kind }) => kind === "chat_react"),
    ).toBe(false);
    expect(result.current.newer).toBe(true);
    expect(result.current.events.at(-1)?.cursor).toBeLessThan(900n);
  });

  it("keeps reaction-only history pages as cursor coverage without rendering notes", async () => {
    const reaction = create(EventSchema, {
      cursor: 41n,
      kind: "chat_react",
      sessionId: OWN,
      botId: 1n,
      actorId: 1n,
      text: '{"of":1,"emoji":"👍","on":true,"by":"user"}',
    });
    const reactions = Array.from({ length: PAGE }, (_, i) => ({
      ...reaction,
      cursor: BigInt(41 + i),
    }));
    const log = [
      event(1),
      ...reactions,
      ...interleaved(260).filter(({ cursor }) => cursor > 80n),
    ];
    const { result } = mount(
      engineWith({ ...recent(log), history: serve(log) }),
    );
    await settle();
    for (let page = 0; page < 4 && result.current.older; page += 1) {
      act(() => {
        result.current.loadOlder();
      });
      await settle();
    }
    expect(result.current.events[0]?.chatReactions).toMatchObject({
      changed: 80n,
      reactions: [{ emoji: "👍", by: ["user"] }],
    });
    expect(
      result.current.events.some(({ kind }) => kind === "chat_react"),
    ).toBe(false);
    expect(result.current.older).toBe(false);
  });

  it("fills a sparse session once from before the tail, showing its open turn's start until the page holds it", async () => {
    const log = [
      event(1, "session"),
      event(2, "user"),
      event(3, "ai_started"),
      event(4, "ai_delta"),
      ...Array.from({ length: 200 }, (_, index) =>
        event(index + 5, "user", OTHER),
      ),
    ];
    const history = serve(log);
    // The connection also holds the open turn's start, apart from the tail.
    const tail = recent(log);
    const events = [event(3, "ai_started"), ...(tail.events ?? [])];
    const { result } = mount(engineWith({ ...tail, events, history }));

    expect(cursors(result.current.events)).toEqual([3]);
    expect(result.current.loading).toBe("older");
    await settle();

    expect(history).toHaveBeenCalledTimes(1);
    expect(history).toHaveBeenCalledWith(OWN, { before: 105n });
    expect(cursors(result.current.events)).toEqual([1, 2, 3, 4]);
    expect(result.current.older).toBe(false);
    expect(result.current.newer).toBe(false);
    expect(result.current.loading).toBeNull();
  });

  it("spends no request when the tail already holds the session's start", async () => {
    const log = [
      ...Array.from({ length: 150 }, (_, index) =>
        event(index + 1, "user", OTHER),
      ),
      event(151, "session"),
      event(152, "user"),
    ];
    const history = serve(log);
    const { result } = mount(engineWith({ ...recent(log), history }));
    await settle();

    expect(history).not.toHaveBeenCalled();
    expect(cursors(result.current.events)).toEqual([151, 152]);
    expect(result.current.older).toBe(false);
    result.current.loadOlder();
    await settle();
    expect(history).not.toHaveBeenCalled();
  });

  it("pages up to the start and back down to the live tail within the window", async () => {
    const log = interleaved(600);
    const history = serve(log);
    const engine = engineWith({ ...recent(log), history });
    const { result, rerender } = mount(engine);

    // 50 of the session's events are live: enough, so nothing loads yet.
    await settle();
    expect(history).not.toHaveBeenCalled();
    expect(result.current.events).toHaveLength(50);
    expect(result.current.older).toBe(true);

    let pages = 0;
    while (result.current.older) {
      pages += 1;
      expect(pages).toBeLessThan(20);
      act(() => {
        result.current.loadOlder();
      });
      expect(result.current.loading).toBe("older");
      await settle();
      const { events } = result.current;
      expect(events.length).toBeLessThanOrEqual(WINDOW);
      expect(cursors(events)).toEqual(span(log, events));
    }
    expect(result.current.events[0]?.cursor).toBe(1n);
    expect(result.current.newer).toBe(true);

    pages = 0;
    while (result.current.newer) {
      pages += 1;
      expect(pages).toBeLessThan(20);
      act(() => {
        result.current.loadNewer();
      });
      await settle();
      const { events } = result.current;
      expect(events.length).toBeLessThanOrEqual(WINDOW);
      expect(cursors(events)).toEqual(span(log, events));
    }
    expect(result.current.events.at(-1)?.cursor).toBe(599n);
    expect(result.current.older).toBe(true);

    // Back at the tail, live events show again.
    const live = [...engine.events, event(601)];
    rerender({ engine: { ...engine, events: live }, sessionId: OWN });
    expect(result.current.events.at(-1)?.cursor).toBe(601n);
    expect(cursors(result.current.events)).toEqual(
      span([...log, event(601)], result.current.events),
    );
  });

  it("keeps live events that arrive while an older page loads, once each", async () => {
    const log = interleaved(600);
    const { history, pending } = deferred();
    const engine = engineWith({ ...recent(log), history });
    const { result, rerender } = mount(engine);

    act(() => {
      result.current.loadOlder();
    });
    expect(pending).toHaveLength(1);
    const events = [...engine.events, event(601), event(602, "user", OTHER)];
    rerender({ engine: { ...engine, events }, sessionId: OWN });
    expect(result.current.events.at(-1)?.cursor).toBe(601n);

    const request = pending[0];
    if (request === undefined) {
      throw new Error("no request");
    }
    act(() => {
      request.resolve(answer(log, OWN, request.page));
    });
    await settle();

    const all = [...log, event(601)];
    expect(result.current.events).toHaveLength(91);
    expect(cursors(result.current.events)).toEqual(
      span(all, result.current.events),
    );
    expect(result.current.events.at(-1)?.cursor).toBe(601n);
    expect(result.current.newer).toBe(false);
  });

  it("makes room for a live message during a fill without paging away from it or losing a pending approval", async () => {
    const approval = event(1, "approval_requested", OWN, 7n);
    const log = [
      approval,
      ...Array.from({ length: WINDOW + PAGE }, (_, index) => event(index + 2)),
    ];
    // Exactly one page fits when the request leaves, not when it returns.
    const tail = log.slice(PAGE - WINDOW);
    const { history, pending } = deferred();
    const engine = engineWith({
      events: [approval, ...tail],
      tail: tail[0]?.cursor ?? 0n,
      history,
    });
    const { result, rerender } = mount(engine);
    act(() => {
      result.current.loadOlder("fill");
    });
    const request = pending[0];
    if (request === undefined) {
      throw new Error("no request");
    }

    const live = event(log.length + 1);
    rerender({
      engine: { ...engine, events: [...engine.events, live] },
      sessionId: OWN,
    });
    request.resolve(answer(log, OWN, request.page));
    await settle();

    expect(cursors(result.current.events)).toEqual(
      cursors([approval, ...log.slice(1 - WINDOW), live]),
    );
    expect(result.current.older).toBe(true);
    expect(result.current.newer).toBe(false);
  });

  it("ignores a page for a session that is no longer open", async () => {
    const log = [
      event(1, "user"),
      ...Array.from({ length: 150 }, (_, index) =>
        event(index + 2, "user", OTHER),
      ),
      event(152, "session", 30n),
    ];
    const { history, pending } = deferred();
    const engine = engineWith({ ...recent(log), history });
    const { result, rerender } = mount(engine);
    expect(pending).toHaveLength(1);

    rerender({ engine, sessionId: 30n });
    act(() => {
      pending[0]?.resolve(answer(log, OWN, { before: 52n }));
    });
    await settle();
    expect(cursors(result.current.events)).toEqual([152]);
    expect(result.current.loading).toBeNull();

    // Back again, the session asks anew.
    rerender({ engine, sessionId: OWN });
    expect(pending).toHaveLength(2);
    expect(result.current.loading).toBe("older");
  });

  it("drops held history when the log is reloaded", async () => {
    const log = interleaved(600);
    const history = serve(log);
    const engine = engineWith({ ...recent(log), history });
    const { result, rerender } = mount(engine);
    act(() => {
      result.current.loadOlder();
    });
    await settle();
    expect(result.current.events).toHaveLength(90);

    const fresh = [event(1, "session"), event(2)];
    rerender({
      engine: { ...engine, log: 2, events: fresh, tail: 0n },
      sessionId: OWN,
    });
    expect(cursors(result.current.events)).toEqual([1, 2]);
    expect(result.current.older).toBe(false);
  });

  it("reports a failed page without retrying until asked", async () => {
    const log = [
      event(1, "user"),
      ...Array.from({ length: 150 }, (_, index) =>
        event(index + 2, "user", OTHER),
      ),
    ];
    const { history, pending } = deferred();
    const engine = engineWith({ ...recent(log), history });
    const { result, rerender } = mount(engine);
    act(() => {
      pending[0]?.reject(new Error("offline"));
    });
    await settle();
    rerender({
      engine: { ...engine, events: [...engine.events] },
      sessionId: OWN,
    });
    await settle();

    expect(result.current.failed).toBe("older");
    expect(result.current.loading).toBeNull();
    expect(history).toHaveBeenCalledTimes(1);

    act(() => {
      result.current.loadOlder();
    });
    expect(result.current.failed).toBeNull();
    expect(result.current.loading).toBe("older");
    act(() => {
      pending[1]?.resolve(answer(log, OWN, { before: 52n }));
    });
    await settle();
    expect(cursors(result.current.events)).toEqual([1]);
    expect(result.current.older).toBe(false);
  });

  it("bounds a long live session and keeps its open turn whole", () => {
    const users = Array.from({ length: 300 }, (_, index) => event(index + 1));
    const { result, rerender } = mount(
      engineWith({ events: users, history: serve(users) }),
    );
    expect(result.current.events).toHaveLength(WINDOW);
    expect(result.current.events.at(-1)?.cursor).toBe(300n);
    expect(result.current.older).toBe(true);
    expect(result.current.newer).toBe(false);

    const turn = [
      ...users.slice(0, 50),
      event(51, "ai_started"),
      ...Array.from({ length: 299 }, (_, index) =>
        event(index + 52, "ai_tool"),
      ),
    ];
    rerender({
      engine: engineWith({ events: turn, history: serve(turn) }),
      sessionId: OWN,
    });
    expect(cursors(result.current.events)).toEqual(cursors(turn));
  });

  it("compacts completed turns and hides one cut off above until its start loads", async () => {
    const log = [
      event(1, "user"),
      event(2, "ai_started"),
      event(3, "ai_delta"),
      event(4, "assistant_part"),
      event(5, "assistant"),
      ...Array.from({ length: 36 }, (_, index) => event(index + 6)),
      event(42, "ai_started"),
      event(43, "ai_delta"),
      event(44, "ai_cancelled"),
      ...Array.from({ length: 150 }, (_, index) =>
        event(index + 45, "user", OTHER),
      ),
    ];
    const history = serve(log);
    const { result } = mount(engineWith({ ...recent(log), history }));
    await settle();

    // The page holds the end of the first turn without its start.
    expect(history).toHaveBeenLastCalledWith(OWN, { before: 95n });
    expect(result.current.events[0]?.cursor).toBe(6n);
    expect(result.current.older).toBe(true);

    act(() => {
      result.current.loadOlder();
    });
    await settle();
    // Asked from the held start, not from the first shown event.
    expect(history).toHaveBeenLastCalledWith(OWN, { before: 5n });
    expect(cursors(result.current.events.slice(0, 5))).toEqual([1, 2, 4, 5, 6]);
    // A stopped turn keeps its pieces.
    expect(cursors(result.current.events.slice(-3))).toEqual([42, 43, 44]);
    expect(result.current.older).toBe(false);
  });

  it("keeps where a legacy reply cut off above breaks around tool calls once its start loads", async () => {
    const log = [
      event(1, "session"),
      event(2, "user"),
      event(3, "ai_started"),
      event(4, "ai_delta"),
      event(5, "ai_tool"),
      event(6, "ai_delta"),
      event(7, "approval_requested", OWN, 1n),
      event(8, "ai_delta"),
      event(9, "assistant"),
      ...Array.from({ length: 96 }, (_, index) =>
        event(index + 10, "user", OTHER),
      ),
    ];
    const history = serve(log);
    const { result } = mount(engineWith({ ...recent(log), history }));
    // Without its start the pieces are all that place the tool calls.
    expect(cursors(result.current.events)).toEqual([6, 7, 8, 9]);
    await settle();

    expect(history).toHaveBeenCalledWith(OWN, { before: 6n });
    expect(
      result.current.events.map((item) => [Number(item.cursor), item.kind]),
    ).toEqual([
      [1, "session"],
      [2, "user"],
      [3, "ai_started"],
      [4, "ai_boundary"],
      [5, "ai_tool"],
      [6, "ai_boundary"],
      [7, "approval_requested"],
      [9, "assistant"],
    ]);
    // Offsets of the whole reply: each piece is "ai_delta N", 10 units.
    expect(result.current.events[3]?.text).toBe("10");
    expect(result.current.events[5]?.text).toBe("20");
  });

  it("joins outcomes to the steps they name across a page border", async () => {
    const log = [
      event(1, "session"),
      event(2, "user"),
      event(3, "ai_started"),
      event(4, "ai_tool"),
      event(5, "ai_tool"),
      create(EventSchema, { ...event(6, "error"), callId: 5n }),
      create(EventSchema, { ...event(7, "result"), callId: 4n }),
      event(8, "assistant"),
      ...Array.from({ length: 98 }, (_, index) =>
        event(index + 9, "user", OTHER),
      ),
    ];
    const history = serve(log);
    const { result } = mount(engineWith({ ...recent(log), history }));
    // The live tail starts between the steps and what came of them.
    expect(cursors(result.current.events)).toEqual([7, 8]);
    expect(
      buildTimeline(result.current.events, OWN).map(({ type }) => type),
    ).toEqual(["reply"]);
    await settle();

    expect(
      buildTimeline(result.current.events, OWN).flatMap((item) =>
        item.type === "tool" ? [[item.key, item.outcome?.text]] : [],
      ),
    ).toEqual([
      ["4", "result 7"],
      ["5", "error 6"],
    ]);
  });

  it("keeps a pending approval from before the tail ahead of the live window, once, until decided", async () => {
    const log = [
      event(1, "session"),
      event(2, "approval_requested", OWN, 7n),
      ...Array.from({ length: 600 }, (_, index) =>
        event(index + 3, "user", index % 2 === 0 ? OWN : OTHER),
      ),
    ];
    const history = serve(log);
    // The connection holds the pending request apart from the tail.
    const tail = recent(log);
    const request = event(2, "approval_requested", OWN, 7n);
    const live = [request, ...(tail.events ?? [])];
    const engine = engineWith({ ...tail, events: live, history });
    const { result, rerender } = mount(engine);
    /** The window's span, with the request ahead of it at the live tail. */
    const check = () => {
      const { events, newer } = result.current;
      const shown = cursors(events);
      if (newer || shown[0] !== 2 || shown[1] === 3) {
        expect(shown).toEqual(span(log, events));
      } else {
        expect(shown).toEqual([2, ...span(log, events.slice(1))]);
      }
      if (!newer) {
        expect(shown).toContain(2);
      }
    };

    await settle();
    expect(history).not.toHaveBeenCalled();
    expect(cursors(result.current.events.slice(0, 2))).toEqual([2, 503]);
    expect(result.current.older).toBe(true);

    let pages = 0;
    while (result.current.older) {
      pages += 1;
      expect(pages).toBeLessThan(20);
      act(() => {
        result.current.loadOlder();
      });
      await settle();
      check();
    }
    expect(cursors(result.current.events.slice(0, 3))).toEqual([1, 2, 3]);
    expect(result.current.newer).toBe(true);

    pages = 0;
    while (result.current.newer) {
      pages += 1;
      expect(pages).toBeLessThan(20);
      act(() => {
        result.current.loadNewer();
      });
      await settle();
      check();
    }
    // Back at the tail, the window holds the session's last 240 events.
    expect(cursors(result.current.events.slice(0, 2))).toEqual([2, 123]);

    const decided = event(603, "approval_approved", OWN, 7n);
    rerender({
      engine: { ...engine, events: [...engine.events, decided] },
      sessionId: OWN,
    });
    expect(cursors(result.current.events)).not.toContain(2);
    expect(result.current.events.at(-1)?.cursor).toBe(603n);
  });

  it.each([
    { calls: 153, screen: false, other: 0 },
    { calls: 200, screen: true, other: 90 },
  ])(
    "recovers the question and both sides of $calls calls on open, paging, jump and return",
    async ({ calls, screen, other }) => {
      const log = Array.from({ length: WINDOW + PAGE }, (_, index) =>
        event(index + 1),
      );
      const append = (kind: string, text: string) => {
        log.push({ ...event(log.length + 1, kind), text });
      };
      const run = (count: number) => {
        for (let index = 0; index < count; index += 1) {
          append("ai_tool", "/time");
          if (screen) {
            append("ai_screen", "1:4");
          }
          append("result", "12:00");
        }
      };
      // The last page needed for the question overlaps a different list.
      append("user", "Previous question");
      append("ai_started", "");
      run(PAGE);
      append("assistant", "Previous answer");

      const question = event(log.length + 1);
      log.push(question);
      append("ai_started", "");
      const first = 7;
      run(first);
      const intro = "Checking 𝑡.";
      const outro = "That's all.";
      append("ai_delta", intro);
      append("ai_boundary", String(intro.length));
      run(calls - first);
      append("assistant", intro + outro);
      log.push({ ...event(log.length + 1), text: "Again?", imageCount: 1 });
      append("ai_started", "");
      append("ai_delta", "No.");
      append("assistant", "No.");
      for (let index = 0; index < other; index += 1) {
        log.push(event(log.length + 1, "user", OTHER));
      }

      const history = serve(log);
      const engine = engineWith({ ...recent(log), history });
      const { result, rerender } = mount(engine, OWN, new ChatHistories());
      const check = () => {
        expect(result.current.newer).toBe(false);
        expect(result.current.older).toBe(true);
        expect(result.current.loading).toBeNull();
        const items = buildTimeline(result.current.events, OWN);
        const start = items.findIndex(
          (item) => item.key === String(question.cursor),
        );
        const rows = items.slice(start).map((item) => {
          if (item.type === "reply" || item.type === "user") {
            return item.text;
          }
          return item.type;
        });
        expect(rows).toEqual([
          question.text,
          ...Array.from({ length: first }, () => "tool"),
          intro,
          ...Array.from({ length: calls - first }, () => "tool"),
          outro,
          "Again?",
          "No.",
        ]);
      };
      await settle();
      check();
      // Stop at the page containing the question, even with earlier tools.
      const missing = Number(engine.tail ?? 0n) - Number(question.cursor);
      expect(history).toHaveBeenCalledTimes(Math.ceil(missing / PAGE));

      rerender({ engine, sessionId: OTHER });
      rerender({ engine, sessionId: OWN });
      await settle();
      check();

      const pageAway = async () => {
        for (let pass = 0; !result.current.newer; pass += 1) {
          expect(pass).toBeLessThan(log.length / PAGE);
          act(() => {
            result.current.loadOlder();
          });
          await settle();
        }
        expect(result.current.events.at(-1)?.text).not.toBe("No.");
      };
      await pageAway();
      for (let pass = 0; result.current.newer; pass += 1) {
        expect(pass).toBeLessThan(log.length / PAGE);
        act(() => {
          result.current.loadNewer();
        });
        await settle();
      }
      check();

      await pageAway();
      act(() => {
        result.current.jumpToLatest();
      });
      await settle();
      check();
    },
  );

  it("loads the question when the first event of a page is the tool turn's start", async () => {
    const log = [event(1), event(2, "ai_started")];
    while (log.length < RECENT + PAGE) {
      log.push(event(log.length + 1, "ai_tool"));
    }
    log.push(event(log.length + 1, "assistant"));
    const history = serve(log);
    const { result } = mount(engineWith({ ...recent(log), history }));
    await settle();
    expect(result.current.events[0]?.cursor).toBe(1n);
    expect(history).toHaveBeenLastCalledWith(OWN, { before: 2n });
    expect(result.current.older).toBe(false);
  });

  it("stops filling a pathological run, then pages past it only on request", async () => {
    const log = [
      event(1),
      event(2, "ai_started"),
      ...Array.from({ length: 1500 }, (_, index) =>
        event(index + 3, index % 2 === 0 ? "ai_tool" : "ai_delta"),
      ),
      event(1503, "ai_cancelled"),
    ];
    const history = serve(log);
    const { result } = mount(engineWith({ ...recent(log), history }));
    await settle();
    const latest = cursors(result.current.events);
    expect(latest.at(-1)).toBe(log.length);
    expect(result.current.full).toBe(true);
    expect(result.current.loading).toBeNull();
    expect(result.current.older).toBe(true);
    const requests = history.mock.calls.length;
    expect(requests).toBeLessThan((log.length - RECENT) / PAGE);
    act(() => {
      result.current.loadOlder("fill");
    });
    await settle();
    expect(history).toHaveBeenCalledTimes(requests);
    act(() => {
      result.current.loadOlder();
    });
    await settle();
    expect(result.current.newer).toBe(true);
    expect(result.current.events[0]?.cursor).toBe(
      BigInt(log.length - latest.length - PAGE + 1),
    );
    act(() => {
      result.current.loadNewer();
    });
    await settle();
    expect(cursors(result.current.events)).toEqual(latest);
    expect(history).toHaveBeenCalledTimes(requests + 2);
  });

  it("bounds automatic requests even when compaction drops entire pages", async () => {
    const log = [
      event(1),
      event(2, "ai_started"),
      ...Array.from({ length: 2000 }, (_, index) =>
        event(index + 3, "ai_delta"),
      ),
      { ...event(2003, "ai_boundary"), text: "1" },
      event(2004, "ai_tool"),
      event(2005, "assistant"),
    ];
    const history = serve(log);
    const { result } = mount(engineWith({ ...recent(log), history }));
    await settle();

    const requests = history.mock.calls.length;
    expect(requests).toBeLessThan((log.length - RECENT) / PAGE);
    expect(result.current.full).toBe(true);
    expect(result.current.older).toBe(true);
    expect(result.current.loading).toBeNull();
    act(() => {
      result.current.loadOlder("fill");
    });
    await settle();
    expect(history).toHaveBeenCalledTimes(requests);
    act(() => {
      result.current.loadOlder();
    });
    await settle();
    expect(history).toHaveBeenCalledTimes(requests + 1);
    expect(history).toHaveBeenLastCalledWith(OWN, {
      before: BigInt(log.length - RECENT - requests * PAGE + 1),
    });
    expect(result.current.events.at(-1)?.cursor).toBe(2005n);
  });

  it("joins a live completion to a paged tool run without losing legacy splits", async () => {
    const start = event(2, "ai_started");
    const intro = "A word before the calls.";
    const log = [
      event(1),
      start,
      { ...event(3, "ai_delta"), text: intro },
      ...Array.from({ length: 300 }, (_, index) =>
        event(index + 4, index % 2 === 0 ? "ai_tool" : "result"),
      ),
    ];
    const tail = recent(log);
    const engine = engineWith({
      ...tail,
      events: [start, ...(tail.events ?? [])],
      history: serve(log),
    });
    const { result, rerender } = mount(engine);
    await settle();
    expect(cursors(result.current.events)).toEqual(cursors(log));

    const answer = { ...event(304, "assistant"), text: intro + "After." };
    rerender({
      engine: { ...engine, events: [...engine.events, answer] },
      sessionId: OWN,
    });
    const items = buildTimeline(result.current.events, OWN);
    const replies = items.filter((item) => item.type === "reply");
    expect(replies.map((reply) => reply.text)).toEqual([intro, "After."]);
    expect(result.current.events[0]?.cursor).toBe(1n);
    expect(result.current.events.at(-1)?.cursor).toBe(answer.cursor);
  });

  it("keeps an open turn's start ahead of a long live tail until the turn ends, never apart from it", async () => {
    const log = [
      event(1, "session"),
      event(2, "ai_started"),
      ...Array.from({ length: 1200 }, (_, index) =>
        event(index + 3, "ai_tool"),
      ),
    ];
    const history = serve(log);
    const engine = engineWith({ events: log.slice(1), tail: 3n, history });
    const { result, rerender } = mount(engine);

    const pinned = cursors(result.current.events);
    const first = result.current.events[1]?.cursor ?? 0n;
    expect(result.current.full).toBe(true);
    expect(pinned[0]).toBe(2);
    expect(first).toBeGreaterThan(3n);
    expect(pinned.at(-1)).toBe(log.length);
    expect(result.current.older).toBe(true);

    act(() => {
      result.current.loadOlder();
    });
    await settle();
    // Apart from the live tail: only the held span, without the start.
    expect(history).toHaveBeenLastCalledWith(OWN, { before: first });
    expect(result.current.newer).toBe(true);
    expect(cursors(result.current.events)).toEqual(
      span(log, result.current.events),
    );
    expect(result.current.events[0]?.cursor).toBe(first - BigInt(PAGE));

    act(() => {
      result.current.jumpToLatest();
    });
    expect(cursors(result.current.events)).toEqual(pinned);

    const ended = [...engine.events, event(log.length + 1, "ai_cancelled")];
    rerender({ engine: { ...engine, events: ended }, sessionId: OWN });
    expect(cursors(result.current.events)).not.toContain(2);
    expect(result.current.events.at(-1)?.kind).toBe("ai_cancelled");
  });

  it("hides each bot's turn cut off at the front up to its own end", () => {
    const log = [
      ...Array.from({ length: 100 }, (_, index) => event(index + 1)),
      event(101, "ai_started"),
      event(102, "ai_started", OWN, 0n, 2n),
      event(103, "ai_started", OWN, 0n, 3n),
      ...Array.from({ length: 6 }, (_, index) =>
        event(index + 104, "ai_delta", OWN, 0n, BigInt((index % 3) + 1)),
      ),
      event(110, "ai_failed", OWN, 0n, 2n),
      event(111, "ai_cancelled"),
      event(112, "ai_delta", OWN, 0n, 3n),
      event(113, "ai_cancelled", OWN, 0n, 3n),
      ...Array.from({ length: 237 }, (_, index) => event(index + 114)),
    ];
    const { result } = mount(engineWith({ events: log, history: serve(log) }));

    // The window holds 104 on, pieces aside: bots 1 and 2 are cut off at the
    // front, and bot 3's turn, cut off too, ends past both of theirs.
    expect(result.current.events[0]?.cursor).toBe(114n);
    expect(result.current.events.at(-1)?.cursor).toBe(350n);
    expect(result.current.older).toBe(true);
  });

  it("keeps a pending approval of a turn cut off at the front", () => {
    const log = [
      ...Array.from({ length: 100 }, (_, index) => event(index + 1)),
      event(101, "ai_started"),
      ...Array.from({ length: 5 }, (_, index) =>
        event(index + 102, "ai_delta"),
      ),
      event(107, "approval_requested", OWN, 9n),
      event(108, "approval_requested", OWN, 10n),
      event(109, "approval_denied", OWN, 10n),
      event(110, "ai_delta"),
      event(111, "ai_failed"),
      ...Array.from({ length: 236 }, (_, index) => event(index + 112)),
    ];
    const { result } = mount(engineWith({ events: log, history: serve(log) }));

    // The window holds 102 on; the cut-off turn hides up to its end.
    expect(cursors(result.current.events.slice(0, 2))).toEqual([107, 112]);
    expect(result.current.events.at(-1)?.cursor).toBe(347n);
    expect(result.current.older).toBe(true);
  });

  it("keeps the start of every bot's open turn in a long live group window", () => {
    // Bots 1 and 2 answer one message at once, their calls interleaved.
    const log = [
      ...Array.from({ length: 50 }, (_, index) => event(index + 1)),
      event(51, "ai_started"),
      event(52, "ai_started", OWN, 0n, 2n),
      ...Array.from({ length: 300 }, (_, index) =>
        event(index + 53, "ai_tool", OWN, 0n, index % 2 === 0 ? 1n : 2n),
      ),
    ];
    const { result } = mount(engineWith({ events: log, history: serve(log) }));

    // Neither turn nor the messages they answer age out behind their calls.
    expect(cursors(result.current.events)).toEqual(cursors(log));
    expect(result.current.older).toBe(false);
  });

  it("keeps a bot's pieces streaming ahead while another bot's reply above ends, across pages", async () => {
    // Bot 2 is still answering; bot 1 answered the same message alongside.
    const log = [
      event(1, "session"),
      event(2, "user"),
      event(3, "ai_started"),
      event(4, "ai_started", OWN, 0n, 2n),
      ...Array.from({ length: 200 }, (_, index) =>
        event(index + 5, "ai_delta", OWN, 0n, index % 2 === 0 ? 1n : 2n),
      ),
      event(205, "assistant"),
      ...Array.from({ length: 100 }, (_, index) =>
        event(index + 206, "ai_delta", OWN, 0n, 2n),
      ),
    ];
    // The live log as compacted, with bot 2's open start ahead of its tail.
    const compacted = log.filter(
      (item) => item.kind !== "ai_delta" || item.botId !== 1n,
    );
    const history = serve(log);
    const engine = engineWith({
      events: [
        event(4, "ai_started", OWN, 0n, 2n),
        ...compacted.filter((item) => item.cursor >= 150n),
      ],
      tail: 150n,
      history,
    });
    const { result } = mount(engine);
    /** Every logged event of bot 2's open turn from the window's start on. */
    const check = () => {
      const shown = cursors(result.current.events);
      expect(shown[0]).toBe(4);
      expect(shown.slice(1)).toEqual(
        cursors(
          compacted.filter(
            (item) => item.cursor >= (result.current.events[1]?.cursor ?? 0n),
          ),
        ),
      );
    };

    // Pieces fill no window, so the messages above load at once. Bot 1's
    // turn is cut off above, but hiding it would hide bot 2's pieces too.
    expect(result.current.loading).toBe("older");
    expect(result.current.events[1]?.cursor).toBe(150n);

    let pages = 0;
    while (result.current.older) {
      // Bot 1's pieces in each page go with its completed reply.
      check();
      pages += 1;
      expect(pages).toBeLessThan(10);
      act(() => {
        result.current.loadOlder();
      });
      await settle();
    }
    expect(result.current.newer).toBe(false);
    expect(cursors(result.current.events)).toEqual(cursors(compacted));
  });

  it("returns to the live tail on jumpToLatest", async () => {
    const log = interleaved(600);
    const history = serve(log);
    const { result } = mount(engineWith({ ...recent(log), history }));
    for (let page = 0; page < 6; page += 1) {
      act(() => {
        result.current.loadOlder();
      });
      await settle();
    }
    expect(result.current.newer).toBe(true);

    act(() => {
      result.current.jumpToLatest();
    });
    expect(result.current.newer).toBe(false);
    expect(result.current.events).toHaveLength(50);
    expect(result.current.events.at(-1)?.cursor).toBe(599n);
  });

  it("recovers a whole imported message even if the only replayed piece is its final event", async () => {
    const chunks = Array.from({ length: 64 }, (_, index) =>
      event(index + 2, "import_user_part"),
    );
    const end = event(66, "import_user");
    end.createdAtMs = 1700000000123n;
    end.imageCount = 1;
    const log = [
      event(1, "session"),
      ...chunks,
      end,
      ...Array.from({ length: RECENT - 1 }, (_, index) =>
        event(index + 67, "user", OTHER),
      ),
    ];
    const { result } = mount(
      engineWith({ ...recent(log), history: serve(log) }),
    );
    expect(buildTimeline(result.current.events, OWN)).toEqual([]);
    await settle();
    expect(buildTimeline(result.current.events, OWN)).toMatchObject([
      {
        type: "import_user",
        key: "66",
        text: chunks.map((chunk) => chunk.text).join("") + end.text,
        images: 1,
        createdAtMs: Number(end.createdAtMs),
      },
    ]);
  });

  describe("with a message asked for", () => {
    interface Props {
      engine: Engine;
      sessionId: bigint;
      target: bigint | null;
    }
    const open = (
      engine: Engine,
      target: number,
      histories?: ChatHistories,
    ) => {
      const initialProps: Props = {
        engine,
        sessionId: OWN,
        target: BigInt(target),
      };
      return renderHook(
        (props: Props) =>
          useChatHistory(
            props.engine,
            props.sessionId,
            histories,
            props.target,
          ),
        { initialProps },
      );
    };
    const others = (from: number, count: number) =>
      Array.from({ length: count }, (_, index) =>
        event(from + index, "user", OTHER),
      );
    /** The text the chat shows for the message at `cursor`, if it shows. */
    const shown = (
      result: { readonly current: ChatHistoryWindow },
      live: readonly ChatEvent[],
      cursor: number,
    ) => {
      const { events, newer } = result.current;
      const loaded = buildTimeline(events, OWN);
      const items = newer
        ? settleArchive(loaded, buildTimeline(live, OWN)).items
        : loaded;
      const item = items.findLast(({ key }) => Number(key) === cursor);
      return item !== undefined && "text" in item ? item.text : undefined;
    };

    it("opens a long imported answer by its final cursor and reassembles it from either direction", async () => {
      const before = Array.from({ length: 60 }, (_, index) => event(index + 1));
      const parts = Array.from({ length: 64 }, (_, index) =>
        event(index + 61, "import_assistant_part"),
      );
      const answer = event(125, "import_assistant");
      const text = parts.map((part) => part.text).join("") + answer.text;
      const log = [
        ...before,
        ...parts,
        answer,
        ...Array.from({ length: RECENT - 1 }, (_, index) => event(index + 126)),
      ];
      const engine = engineWith({ ...recent(log), history: serve(log) });
      // The terminal event alone in the live tail is not a complete message.
      const linked = open(engine, 125);
      await settle();
      expect(linked.result.current.target).toBe(125n);
      expect(shown(linked.result, engine.events, 125)).toBe(text);
      linked.unmount();

      const latest = mount(engine);
      expect(shown(latest.result, engine.events, 125)).toBeUndefined();
      act(() => {
        latest.result.current.loadOlder();
      });
      await settle();
      expect(shown(latest.result, engine.events, 125)).toBe(text);
      latest.unmount();

      // From a link above it, the next page consists entirely of chunks.
      const earlier = open(engine, 21);
      await settle();
      act(() => {
        earlier.result.current.loadNewer();
      });
      await settle();
      expect(shown(earlier.result, engine.events, 125)).toBe(text);
    });

    it("moves straight to an old message, then pages both ways without a gap", async () => {
      const log = interleaved(2000);
      const history = serve(log);
      const { result } = open(engineWith({ ...recent(log), history }), 801);

      expect(result.current.seeking).toBe("loading");
      expect(result.current.loading).toBeNull();
      expect(result.current.events.at(-1)?.cursor).toBe(1999n);
      await settle();

      expect(history.mock.calls).toEqual([
        [OWN, { before: 801n }],
        [OWN, { after: 800n }],
      ]);
      expect(result.current.seeking).toBeNull();
      expect(cursors(result.current.events)).toEqual(
        Array.from({ length: 2 * PAGE }, (_, index) => 721 + 2 * index),
      );
      expect(result.current.older).toBe(true);
      expect(result.current.newer).toBe(true);

      act(() => {
        result.current.loadOlder();
      });
      await settle();
      act(() => {
        result.current.loadNewer();
      });
      await settle();
      const { events } = result.current;
      expect(events).toHaveLength(4 * PAGE);
      expect(cursors(events)).toEqual(span(log, events));

      // Paged far away, the window does not go back to the message.
      for (let page = 0; page < 8; page += 1) {
        act(() => {
          result.current.loadNewer();
        });
        await settle();
      }
      expect(cursors(result.current.events)).not.toContain(801);
      expect(result.current.seeking).toBeNull();
    });

    it("asks for nothing when the latest or kept messages show it", async () => {
      const log = interleaved(600);
      const history = serve(log);
      const engine = engineWith({ ...recent(log), history });
      const { result, rerender } = open(engine, 551, new ChatHistories());
      expect(result.current.seeking).toBeNull();
      expect(result.current.newer).toBe(false);
      await settle();
      expect(history).not.toHaveBeenCalled();

      act(() => {
        result.current.loadOlder();
      });
      await settle();
      expect(history).toHaveBeenCalledTimes(1);
      rerender({ engine, sessionId: OTHER, target: null });
      // Before the live tail, among the messages kept of the chat.
      rerender({ engine, sessionId: OWN, target: 451n });
      expect(result.current.seeking).toBeNull();
      expect(cursors(result.current.events)).toContain(451);
      await settle();
      expect(history).toHaveBeenCalledTimes(1);
    });

    it("joins the live log when nothing newer is left out, and follows it", async () => {
      const log = [
        ...Array.from({ length: 60 }, (_, index) => event(index + 1)),
        ...others(61, 150),
      ];
      const engine = engineWith({ ...recent(log), history: serve(log) });
      const { result, rerender } = open(engine, 50);
      await settle();
      expect(cursors(result.current.events)).toEqual(
        Array.from({ length: 51 }, (_, index) => index + 10),
      );
      expect(result.current.newer).toBe(false);

      const events = [...engine.events, event(211)];
      rerender({ engine: { ...engine, events }, sessionId: OWN, target: 50n });
      expect(result.current.events.at(-1)?.cursor).toBe(211n);
      expect(result.current.events[0]?.cursor).toBe(10n);
    });

    it("stays apart from a live log that dropped events while it loaded", async () => {
      const log = [event(1), event(2), ...others(3, 150)];
      const { history, pending } = deferred();
      const engine = engineWith({ ...recent(log), history });
      const { result, rerender } = open(engine, 1);
      rerender({
        engine: { ...engine, events: others(300, 100), tail: 300n },
        sessionId: OWN,
        target: 1n,
      });
      act(() => {
        for (const { page, resolve } of pending) {
          resolve(answer(log, OWN, page));
        }
      });
      await settle();
      expect(result.current.seeking).toBeNull();
      expect(cursors(result.current.events)).toEqual([1, 2]);
      expect(result.current.newer).toBe(true);
    });

    it.each([
      ["of another chat", 802],
      ["past the end of the log", 5000],
    ])("keeps the latest messages for one %s", async (_, target) => {
      const log = interleaved(2000);
      const engine = engineWith({ ...recent(log), history: serve(log) });
      const { result } = open(engine, target);
      await settle();
      expect(result.current.seeking).toBe("missing");
      expect(result.current.newer).toBe(false);
      expect(result.current.events.at(-1)?.cursor).toBe(1999n);
      act(() => {
        result.current.loadOlder();
      });
      await settle();
      expect(result.current.events).toHaveLength(50 + PAGE);
      expect(result.current.seeking).toBe("missing");
    });

    it("says when it failed and looks again only when asked", async () => {
      const log = interleaved(2000);
      const { history, pending } = deferred();
      const engine = engineWith({ ...recent(log), history });
      const { result, rerender } = open(engine, 801);
      act(() => {
        pending[0]?.resolve(answer(log, OWN, { before: 801n }));
        pending[1]?.reject(new Error("offline"));
      });
      await settle();
      rerender({ engine: { ...engine }, sessionId: OWN, target: 801n });
      await settle();
      expect(result.current.seeking).toBe("failed");
      expect(result.current.failed).toBeNull();
      expect(result.current.events.at(-1)?.cursor).toBe(1999n);
      expect(pending).toHaveLength(2);

      act(() => {
        result.current.retryTarget?.();
      });
      expect(result.current.seeking).toBe("loading");
      expect(pending).toHaveLength(4);
      act(() => {
        for (const { page, resolve } of pending.slice(2)) {
          resolve(answer(log, OWN, page));
        }
      });
      await settle();
      expect(result.current.seeking).toBeNull();
      expect(cursors(result.current.events)).toContain(801);
    });

    it("waits for the connection before it looks", async () => {
      const log = interleaved(2000);
      const history = serve(log);
      const engine = engineWith({ ...recent(log), history });
      const { result, rerender } = open(
        { ...engine, status: "connecting", events: [], tail: null },
        801,
      );
      await settle();
      expect(result.current.seeking).toBe("loading");
      expect(history).not.toHaveBeenCalled();
      rerender({ engine, sessionId: OWN, target: 801n });
      await settle();
      expect(result.current.seeking).toBeNull();
      expect(cursors(result.current.events)).toContain(801);
    });

    it("ignores the pages of a message no longer asked for", async () => {
      const log = interleaved(2000);
      const { history, pending } = deferred();
      const engine = engineWith({ ...recent(log), history });
      const { result, rerender } = open(engine, 401);
      rerender({ engine, sessionId: OWN, target: 1201n });
      expect(pending).toHaveLength(4);
      const reply = (requests: typeof pending) => {
        act(() => {
          for (const { page, resolve } of requests) {
            resolve(answer(log, OWN, page));
          }
        });
        return settle();
      };
      await reply(pending.slice(0, 2));
      expect(result.current.seeking).toBe("loading");
      expect(result.current.events.at(-1)?.cursor).toBe(1999n);
      await reply(pending.slice(2));
      expect(cursors(result.current.events)).toContain(1201);

      // Nor does a link closed while it loads move the window.
      rerender({ engine, sessionId: OWN, target: 401n });
      expect(result.current.seeking).toBe("loading");
      rerender({ engine, sessionId: OWN, target: null });
      expect(result.current.seeking).toBeNull();
      await reply(pending.slice(4));
      expect(cursors(result.current.events)).toContain(1201);
    });

    it("gives up on it when the reader jumps to the latest messages", async () => {
      const log = interleaved(2000);
      const { history, pending } = deferred();
      const engine = engineWith({ ...recent(log), history });
      const { result, rerender } = open(engine, 801);
      act(() => {
        result.current.jumpToLatest();
      });
      expect(result.current.seeking).toBeNull();
      act(() => {
        for (const { page, resolve } of pending) {
          resolve(answer(log, OWN, page));
        }
      });
      await settle();
      expect(result.current.newer).toBe(false);
      expect(result.current.events.at(-1)?.cursor).toBe(1999n);
      expect(pending).toHaveLength(2);

      // The link opened again looks again.
      rerender({ engine, sessionId: OWN, target: null });
      rerender({ engine, sessionId: OWN, target: 801n });
      expect(result.current.seeking).toBe("loading");
    });

    it("looks again when the log is reloaded", async () => {
      const log = interleaved(2000);
      const history = serve(log);
      const engine = engineWith({ ...recent(log), history });
      const { result, rerender } = open(engine, 801);
      await settle();
      rerender({
        engine: { ...engine, log: 2 },
        sessionId: OWN,
        target: 801n,
      });
      expect(result.current.seeking).toBe("loading");
      await settle();
      expect(result.current.seeking).toBeNull();
      expect(cursors(result.current.events)).toContain(801);
      expect(history).toHaveBeenCalledTimes(4);
    });

    it("follows a reply through its tool calls to its first words", async () => {
      const log = [
        ...Array.from({ length: 100 }, (_, index) => event(index + 1)),
        event(101, "ai_started"),
        ...Array.from({ length: 100 }, (_, index) =>
          event(index + 102, "ai_tool"),
        ),
        event(202, "ai_delta"),
        event(203, "assistant"),
        ...Array.from({ length: 200 }, (_, index) => event(index + 204)),
        ...others(404, 150),
      ];
      const history = serve(log);
      const engine = engineWith({ ...recent(log), history });
      const { result } = open(engine, 101);
      await settle();
      expect(result.current.seeking).toBeNull();
      expect(shown(result, engine.events, 101)).toBe("assistant 203");
      expect(history.mock.calls.map(([, page]) => page)).toEqual([
        { before: 101n },
        { after: 100n },
        { after: 140n },
        { after: 180n },
      ]);
      expect(result.current.newer).toBe(true);
    });

    it("slides within the window to the first words of a reply after hundreds of tool calls", async () => {
      const log = [
        ...Array.from({ length: 50 }, (_, index) => event(index + 1)),
        event(51, "ai_started"),
        event(52, "ai_started", OWN, 0n, 2n),
        // Another bot of the group speaks first, in the window reached.
        ...Array.from({ length: 800 }, (_, index) =>
          index === 400
            ? event(453, "assistant", OWN, 0n, 2n)
            : event(index + 53, "ai_tool"),
        ),
        event(853, "ai_delta"),
        event(854, "assistant"),
        ...Array.from({ length: 100 }, (_, index) => event(index + 855)),
        ...others(955, 150),
      ];
      const engine = engineWith({ ...recent(log), history: serve(log) });
      const { result } = open(engine, 51);
      await settle();
      expect(result.current.seeking).toBeNull();
      expect(result.current.target).toBe(854n);
      expect(shown(result, engine.events, 854)).toBe("assistant 854");
      const { events } = result.current;
      expect(result.current.full).toBe(true);
      expect(cursors(events)).toEqual(
        span(log, events).filter((cursor) => cursor !== 853),
      );
    });

    it("pauses in a very long reply and goes on from there when asked", async () => {
      const log = [
        event(1, "ai_started"),
        ...Array.from({ length: 900 }, (_, index) =>
          event(index + 2, "ai_tool"),
        ),
        event(902, "assistant"),
        ...others(903, 150),
      ];
      const history = serve(log);
      const engine = engineWith({ ...recent(log), history });
      const { result } = open(engine, 1);
      const seeks = () =>
        history.mock.calls.flatMap(([, page]) =>
          "after" in page ? [Number(page.after)] : [],
        );
      await settle();
      expect(result.current.seeking).toBe("failed");
      expect(result.current.target).toBeNull();
      expect(seeks()).toHaveLength(21);
      expect(seeks().at(-1)).toBe(800);

      act(() => {
        result.current.retryTarget?.();
      });
      await settle();
      expect(seeks().slice(21)).toEqual([840, 880]);
      expect(result.current.seeking).toBeNull();
      expect(result.current.target).toBe(902n);
      expect(shown(result, engine.events, 902)).toBe("assistant 902");
      expect(result.current.full).toBe(true);
      expect(result.current.events[0]?.cursor).toBeGreaterThan(1n);
    });

    it("follows no turn for an event that is no message", async () => {
      const log = [
        event(1, "ai_started"),
        ...Array.from({ length: 900 }, (_, index) =>
          event(index + 2, "ai_tool"),
        ),
        ...others(902, 150),
      ];
      const history = serve(log);
      const { result } = open(engineWith({ ...recent(log), history }), 100);
      await settle();
      expect(result.current.seeking).toBe("missing");
      const seeks = history.mock.calls.filter(([, page]) => "after" in page);
      expect(seeks).toHaveLength(1);
    });

    it("shows a group reply whose words follow another bot's start cut off at the end", async () => {
      const log = [
        ...Array.from({ length: 50 }, (_, index) => event(index + 1)),
        event(51, "ai_started"),
        event(52, "ai_started", OWN, 0n, 2n),
        event(53, "ai_delta"),
        event(54, "assistant"),
        ...Array.from({ length: 200 }, (_, index) =>
          event(index + 55, "ai_tool", OWN, 0n, 2n),
        ),
        ...others(255, 150),
      ];
      const engine = engineWith({ ...recent(log), history: serve(log) });
      const { result } = open(engine, 51);
      await settle();
      expect(result.current.newer).toBe(true);
      expect(shown(result, engine.events, 51)).toBe("assistant 54");
    });

    it("loads the message a reply took in, however many pieces lie between", async () => {
      const pieces = Array.from({ length: 100 }, (_, index) =>
        event(index + 3, "ai_delta"),
      );
      const offset = pieces.reduce((sum, piece) => sum + piece.text.length, 0);
      const log = [
        event(1, "ai_started"),
        event(2, "user"),
        ...pieces,
        { ...event(103, "ai_steered"), text: `2:${String(offset)}` },
        event(104, "ai_delta"),
        event(105, "ai_cancelled"),
        ...others(106, 150),
      ];
      const engine = engineWith({ ...recent(log), history: serve(log) });
      const { result } = open(engine, 103);
      await settle();
      expect(result.current.seeking).toBeNull();
      expect(result.current.target).toBe(103n);
      expect(shown(result, engine.events, 103)).toBe("ai_delta 104");
    });

    it("finds the reply a piece compacted away belongs to", async () => {
      const log = [
        event(1, "user"),
        event(2, "ai_started"),
        ...Array.from({ length: 20 }, (_, index) =>
          event(index + 3, "ai_delta"),
        ),
        event(23, "assistant"),
        event(24, "user"),
        ...others(25, 150),
      ];
      const engine = engineWith({ ...recent(log), history: serve(log) });
      const { result } = open(engine, 10);
      await settle();
      expect(result.current.seeking).toBeNull();
      expect(result.current.target).toBe(2n);
      expect(shown(result, engine.events, 2)).toBe("assistant 23");
    });

    it("finds it in the live events, or not at all, without a history endpoint", () => {
      const events = interleaved(10);
      const engine = engineWith({ events });
      const { result, rerender } = open(engine, 5);
      expect(result.current.seeking).toBeNull();
      rerender({ engine, sessionId: OWN, target: 6n });
      expect(result.current.seeking).toBe("missing");
    });
  });

  describe("without anything coming and going", () => {
    /** Events of another session, from cursor `from` through `to`. */
    const others = (from: number, to: number) =>
      Array.from({ length: to - from + 1 }, (_, index) =>
        event(from + index, "user", OTHER),
      );

    it("keeps the messages above a long reply while its pieces come in and once it is stored", () => {
      const asked = [
        ...Array.from({ length: 10 }, (_, index) => event(index + 1)),
        event(11, "ai_started"),
      ];
      const pieces = Array.from({ length: 300 }, (_, index) =>
        event(index + 12, "ai_delta"),
      );
      const history = serve(asked);
      const engine = engineWith({ events: asked, history });
      const { result, rerender } = mount(engine);

      const streamed = [...asked, ...pieces];
      rerender({ engine: { ...engine, events: streamed }, sessionId: OWN });
      expect(cursors(result.current.events)).toEqual(cursors(streamed));
      expect(result.current.older).toBe(false);

      const stored = [...asked, event(312, "assistant")];
      rerender({ engine: { ...engine, events: stored }, sessionId: OWN });
      expect(cursors(result.current.events)).toEqual(cursors(stored));
      expect(history).not.toHaveBeenCalled();
    });

    it("restores a stopped tool turn and keeps it while a new reply streams below", async () => {
      const log = [
        event(1, "ai_started"),
        ...Array.from({ length: 24 }, (_, index) =>
          event(index + 2, "ai_tool"),
        ),
        event(26, "ai_cancelled"),
        ...Array.from({ length: 15 }, (_, index) => event(index + 27)),
        ...others(42, 191),
      ];
      const engine = engineWith({ ...recent(log), history: serve(log) });
      const { result, rerender } = mount(engine);
      await settle();
      expect(result.current.events[0]?.cursor).toBe(1n);

      const events = [
        ...engine.events,
        event(192, "ai_started"),
        ...Array.from({ length: 60 }, (_, index) =>
          event(index + 193, "ai_delta"),
        ),
      ];
      rerender({ engine: { ...engine, events }, sessionId: OWN });
      expect(result.current.events[0]?.cursor).toBe(1n);
      expect(result.current.events.at(-1)?.cursor).toBe(252n);
    });

    it("goes on with one request while the connection drops and the live log moves on", async () => {
      const log = [event(1), ...others(2, 151)];
      const { history, pending } = deferred();
      const engine = engineWith({ ...recent(log), history });
      const { result, rerender } = mount(engine);

      rerender({ engine: { ...engine, status: "offline" }, sessionId: OWN });
      expect(result.current.loading).toBe("older");
      rerender({
        engine: { ...engine, events: others(60, 160), tail: 60n },
        sessionId: OWN,
      });
      expect(result.current.loading).toBe("older");
      expect(pending).toHaveLength(1);

      act(() => {
        pending[0]?.resolve(answer(log, OWN, { before: 52n }));
      });
      await settle();
      expect(cursors(result.current.events)).toEqual([1]);
      expect(result.current.loading).toBeNull();
      expect(pending).toHaveLength(1);
    });

    it("keeps loaded messages while other chats push the live log past them", async () => {
      const log = [event(1), ...others(2, 151)];
      const history = serve(log);
      const engine = engineWith({ ...recent(log), history });
      const { result, rerender } = mount(engine);
      await settle();

      for (const [from, to] of [
        [140, 300],
        [290, 450],
        [440, 600],
      ] as const) {
        rerender({
          engine: { ...engine, events: others(from, to), tail: BigInt(from) },
          sessionId: OWN,
        });
        expect(cursors(result.current.events)).toEqual([1]);
        expect(result.current.loading).toBeNull();
      }
      expect(history).toHaveBeenCalledTimes(1);
    });

    it("shows a chat's messages at once on coming back, with what came in meanwhile", async () => {
      const log = [
        event(1, "session"),
        event(2),
        event(3, "approval_requested", OWN, 7n),
        ...others(4, 200),
      ];
      const history = serve(log);
      const engine = engineWith({ ...recent(log), history });
      const { result, rerender } = mount(engine, OWN, new ChatHistories());
      await settle();
      expect(cursors(result.current.events)).toEqual([1, 2, 3]);

      rerender({ engine, sessionId: OTHER });
      expect(cursors(result.current.events)).not.toContain(1);
      // Another device decided meanwhile: no stale request comes back.
      const events = [
        ...engine.events,
        event(201, "approval_denied", OWN, 7n),
        event(202),
      ];
      rerender({ engine: { ...engine, events }, sessionId: OWN });
      expect(cursors(result.current.events)).toEqual([1, 2, 3, 201, 202]);
      expect(result.current.loading).toBeNull();
      await settle();
      expect(history).toHaveBeenCalledTimes(1);
    });

    it.each<[string, Partial<Engine>]>([
      ["the live log dropped events since", { tail: 202n }],
      ["the log was reloaded", { log: 2 }],
      ["another engine is paired", { key: "other" }],
    ])("loads a chat anew on coming back when %s", async (_, change) => {
      const log = [event(1), ...others(2, 200)];
      const { history, pending } = deferred();
      const engine = engineWith({ ...recent(log), history });
      const { result, rerender } = mount(engine, OWN, new ChatHistories());
      act(() => {
        pending[0]?.resolve(answer(log, OWN, { before: 101n }));
      });
      await settle();
      expect(cursors(result.current.events)).toEqual([1]);

      rerender({ engine, sessionId: OTHER });
      const events = others(202, 210);
      const now = { ...engine, events, tail: 200n, ...change };
      rerender({ engine: now, sessionId: OWN });
      expect(result.current.events).toEqual([]);
      expect(result.current.loading).toBe("older");
    });

    it("keeps only the latest messages of a chat left, the rest loading from there", async () => {
      const log = interleaved(600);
      const engine = engineWith({ ...recent(log), history: serve(log) });
      const { result, rerender } = mount(engine, OWN, new ChatHistories());
      for (let page = 0; page < 3; page += 1) {
        act(() => {
          result.current.loadOlder();
        });
        await settle();
      }
      expect(result.current.events).toHaveLength(50 + 3 * PAGE);

      rerender({ engine, sessionId: OTHER });
      rerender({ engine, sessionId: OWN });
      expect(result.current.events).toHaveLength(KEPT);
      expect(result.current.events.at(-1)?.cursor).toBe(599n);
      expect(result.current.older).toBe(true);
      act(() => {
        result.current.loadOlder();
      });
      await settle();
      expect(result.current.events).toHaveLength(KEPT + PAGE);
      expect(cursors(result.current.events)).toEqual(
        span(log, result.current.events),
      );
    });

    it.each([true, false])(
      "keeps the older messages on a jump to a quiet chat's end until it loads (%s)",
      async (loads) => {
        const log = [
          ...Array.from({ length: 300 }, (_, index) => event(index + 1)),
          ...others(301, 500),
        ];
        const slow = deferred();
        let wait = false;
        const history = vi.fn((sessionId: bigint, page: HistoryPage) =>
          wait
            ? slow.history(sessionId, page)
            : Promise.resolve(answer(log, sessionId, page)),
        );
        const { result } = mount(engineWith({ ...recent(log), history }));
        await settle();
        for (let page = 0; page < 6; page += 1) {
          act(() => {
            result.current.loadOlder();
          });
          await settle();
        }
        expect(result.current.newer).toBe(true);
        const shown = cursors(result.current.events);

        wait = true;
        act(() => {
          result.current.jumpToLatest();
        });
        expect(cursors(result.current.events)).toEqual(shown);
        expect(result.current.loading).toBe("newer");

        act(() => {
          if (loads) {
            slow.pending[0]?.resolve(answer(log, OWN, { before: 401n }));
          } else {
            slow.pending[0]?.reject(new Error("offline"));
          }
        });
        await settle();
        expect(result.current.newer).toBe(false);
        expect(result.current.loading).toBeNull();
        expect(result.current.failed).toBe(loads ? null : "older");
        expect(result.current.events).toHaveLength(loads ? PAGE : 0);
        expect(result.current.older).toBe(true);
      },
    );
  });

  it("loads the chat again after messages were taken back, showing the rest meanwhile", async () => {
    const log = Array.from({ length: 6 }, (_, index) => event(index + 1));
    const { history, pending } = deferred();
    const { result, rerender } = mount(
      engineWith({ events: log, tail: 0n, history }),
    );
    expect(cursors(result.current.events)).toEqual([1, 2, 3, 4, 5, 6]);

    const rewound = create(EventSchema, {
      ...event(7, "chat_rewound"),
      text: "4:3",
    });
    rerender({
      engine: engineWith({ events: [rewound], tail: 0n, history }),
      sessionId: OWN,
    });
    expect(cursors(result.current.events)).toEqual([1, 2, 3, 7]);
    expect(result.current.loading).toBeNull();
    expect(pending.map(({ page }) => page)).toEqual([{ before: 7n }]);

    // The engine kept the end of a reply that was running then.
    pending[0]?.resolve({
      events: [event(1), event(2), event(3), event(5)],
      more: false,
    });
    await settle();
    expect(cursors(result.current.events)).toEqual([1, 2, 3, 5, 7]);
    expect(result.current.older).toBe(false);
  });

  it("shows a reply that ended after the first message taken back whole meanwhile", () => {
    const log = [
      event(1, "user"),
      event(2, "ai_started"),
      event(3, "ai_tool"),
      event(4, "user"),
      event(5, "result"),
      event(6, "assistant"),
      create(EventSchema, { ...event(7, "ai_started"), text: "4" }),
      event(8, "assistant"),
    ];
    const { history } = deferred();
    const { result, rerender } = mount(
      engineWith({ events: log, tail: 0n, history }),
    );
    const rewound = create(EventSchema, {
      ...event(9, "chat_rewound"),
      text: "4:2",
    });
    rerender({
      engine: engineWith({ events: [rewound], tail: 0n, history }),
      sessionId: OWN,
    });
    expect(cursors(result.current.events)).toEqual([1, 2, 3, 5, 6, 9]);
  });

  it("keeps the older pages a reader loaded as messages after them are taken back", async () => {
    const log = Array.from({ length: 200 }, (_, index) => event(index + 1));
    const history = serve(log.slice(0, 190));
    const tail = { events: log.slice(150), tail: 151n, history };
    const { result, rerender } = mount(engineWith(tail));
    for (let page = 0; page < 2; page += 1) {
      act(() => {
        result.current.loadOlder();
      });
      await settle();
    }
    expect(cursors(result.current.events)[0]).toBe(71);

    const rewound = create(EventSchema, {
      ...event(201, "chat_rewound"),
      text: "191:10",
    });
    rerender({
      engine: engineWith({ ...tail, events: [rewound] }),
      sessionId: OWN,
    });
    await settle();
    expect(cursors(result.current.events)).toEqual([
      ...cursors(log.slice(70, 190)),
      201,
    ]);
    expect(result.current.newer).toBe(false);
  });

  it("does not show again what was taken back while the chat was closed", async () => {
    const log = Array.from({ length: 6 }, (_, index) => event(index + 1));
    const history = serve(log.slice(0, 3));
    const histories = new ChatHistories();
    const first = mount(
      engineWith({ events: log, tail: 0n, history }),
      OWN,
      histories,
    );
    first.unmount();
    const rewound = create(EventSchema, {
      ...event(7, "chat_rewound"),
      text: "4:3",
    });
    const { result } = mount(
      engineWith({ events: [rewound], tail: 0n, history }),
      OWN,
      histories,
    );
    await settle();
    expect(cursors(result.current.events)).toEqual([1, 2, 3, 7]);
  });

  it("gets what a fork was copied with from its history, though the live log reaches back before it", async () => {
    const copied = [event(50), event(51)];
    const live = [event(3, "user", OTHER), event(60)];
    const history = serve([...copied, event(60)]);
    const engine = engineWith({ events: live, tail: 0n, history });
    const { result } = renderHook(() =>
      useChatHistory(engine, OWN, undefined, null, 51n),
    );
    await settle();
    expect(cursors(result.current.events)).toEqual([50, 51, 60]);
    expect(history).toHaveBeenCalledWith(OWN, { before: 52n });
  });
});
