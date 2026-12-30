import { create } from "@bufbuild/protobuf";
import { act, renderHook } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import type { BotWaitPage, Engine } from "../connection";
import { RequestError } from "../connection/http";
import type { BotWait } from "./botWaits";
import {
  BOT_WAITS_EVENT_MS,
  BOT_WAITS_REFRESH_MS,
  useBotWaits,
} from "./useBotWaits";

function wait(job = 12, fields: Partial<BotWait> = {}): BotWait {
  return {
    handoff_id: job,
    job_id: job,
    source_bot_id: 1,
    target_bot_id: 2,
    target_session_id: 20,
    source_turn: 4,
    created_at_ms: 1000,
    source_bot_name: "Scout",
    target_bot_name: "Mochi",
    target_session_title: null,
    target_hidden: true,
    source_rewound: false,
    report_turn: null,
    ended_at_ms: null,
    state: "waiting",
    phase: "pending",
    handoff_state: "open",
    reply_truncated: false,
    ...fields,
  };
}

function page(
  waits: readonly BotWait[],
  next_before: string | null = null,
  session_id = 10,
): BotWaitPage {
  return { session_id, title: null, hidden: false, waits, next_before };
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

interface HookProps {
  engine: Engine;
  sessionId: bigint;
  visible: boolean;
  revision?: bigint;
}

function mount(engine: Engine, sessionId = 10n, visible = true) {
  const initialProps: HookProps = { engine, sessionId, visible };
  return renderHook(
    (props: HookProps) =>
      useBotWaits(
        props.engine,
        props.sessionId,
        props.visible,
        props.revision ?? 0n,
      ),
    {
      initialProps,
    },
  );
}

async function settle() {
  await act(async () => {
    await Promise.resolve();
  });
}

function event(cursor: number, kind: string, sessionId = 10n) {
  return create(EventSchema, {
    cursor: BigInt(cursor),
    kind,
    sessionId,
    botId: 1n,
  });
}

afterEach(() => {
  vi.useRealTimers();
});

describe("useBotWaits", () => {
  it("pages all handoffs once, preserving within-handoff order and omitting rewound/cancelled work", async () => {
    const first = wait(12, { handoff_id: 9 });
    const second = wait(8, { handoff_id: 9 });
    const load = vi
      .fn<NonNullable<Engine["botWaits"]>>()
      .mockResolvedValueOnce(page([first], "9:1"))
      .mockResolvedValueOnce(
        page([second, wait(7, { source_rewound: true })], "7:1"),
      )
      .mockResolvedValueOnce(page([wait(6, { handoff_state: "cancelled" })]));
    const { result } = mount(engineWith({ botWaits: load }));
    await settle();
    expect(result.current).toEqual([first, second]);
    expect(load.mock.calls.map((call) => call.slice(0, 2))).toEqual([
      [10n, null],
      [10n, "9:1"],
      [10n, "7:1"],
    ]);
  });

  it("refreshes old open pages without walking terminal history again, then stops polling", async () => {
    vi.useFakeTimers();
    const done = wait(30, {
      state: "done",
      phase: "done",
      handoff_state: "done",
      report_turn: 60,
    });
    const middle = wait(20, {
      state: "done",
      phase: "done",
      handoff_state: "done",
      report_turn: 50,
    });
    const open = wait(10);
    let ended = false;
    const load = vi.fn<NonNullable<Engine["botWaits"]>>((_session, before) => {
      if (before === null) return Promise.resolve(page([{ ...done }], "30:1"));
      if (before === "30:1") return Promise.resolve(page([middle], "20:1"));
      return Promise.resolve(
        page([
          ended
            ? {
                ...open,
                state: "done",
                phase: "done",
                handoff_state: "done",
                report_turn: 40,
              }
            : open,
        ]),
      );
    });
    const { result } = mount(engineWith({ botWaits: load }));
    await settle();
    const terminal = result.current[0];
    load.mockClear();
    ended = true;
    await act(async () => {
      await vi.advanceTimersByTimeAsync(BOT_WAITS_REFRESH_MS);
    });
    expect(load.mock.calls.map((call) => call[1])).toEqual([null, "20:1"]);
    expect(result.current[0]).toBe(terminal);
    expect(result.current.at(-1)?.state).toBe("done");
    load.mockClear();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(3 * BOT_WAITS_REFRESH_MS);
    });
    expect(load).not.toHaveBeenCalled();
  });

  it("coalesces source outcomes, ignores tokens and unrelated chats, and keeps unchanged identity", async () => {
    vi.useFakeTimers();
    const row = wait();
    const load = vi.fn<NonNullable<Engine["botWaits"]>>(() =>
      Promise.resolve(page([{ ...row }])),
    );
    let source = engineWith({ botWaits: load });
    const { result, rerender } = mount(source);
    await settle();
    const original = result.current;
    for (let index = 1; index <= 20; index += 1) {
      source = {
        ...source,
        events: [...source.events, event(index, "ai_delta")],
      };
      rerender({ engine: source, sessionId: 10n, visible: true });
    }
    source = {
      ...source,
      events: [...source.events, event(21, "assistant", 999n)],
    };
    rerender({ engine: source, sessionId: 10n, visible: true });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(BOT_WAITS_EVENT_MS);
    });
    expect(load).toHaveBeenCalledTimes(1);
    for (let index = 22; index <= 26; index += 1) {
      source = {
        ...source,
        events: [...source.events, event(index, "result")],
      };
      rerender({ engine: source, sessionId: 10n, visible: true });
    }
    await act(async () => {
      await vi.advanceTimersByTimeAsync(BOT_WAITS_EVENT_MS);
    });
    expect(load).toHaveBeenCalledTimes(2);
    expect(result.current).toBe(original);
  });

  it("discovers new head pages without dropping or reordering older cached jobs", async () => {
    vi.useFakeTimers();
    const first = wait(20, { handoff_state: "done" });
    const older = wait(10, { handoff_state: "done" });
    let updated = false;
    const load = vi.fn<NonNullable<Engine["botWaits"]>>((_session, before) => {
      if (before === null)
        return Promise.resolve(
          updated ? page([wait(40)], "40:1") : page([first], "20:1"),
        );
      if (before === "40:1")
        return Promise.resolve(page([wait(30), { ...first }], "20:1"));
      return Promise.resolve(page([older]));
    });
    const source = engineWith({ botWaits: load });
    const { result, rerender } = mount(source);
    await settle();
    const previous = result.current;
    load.mockClear();
    updated = true;
    rerender({
      engine: { ...source, events: [event(99, "result")] },
      sessionId: 10n,
      visible: true,
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(BOT_WAITS_EVENT_MS);
    });
    expect(load.mock.calls.map((call) => call[1])).toEqual([null, "40:1"]);
    expect(result.current.map((row) => row.job_id)).toEqual([40, 30, 20, 10]);
    expect(result.current[2]).toBe(previous[0]);
    expect(result.current[3]).toBe(previous[1]);
  });

  it("finds an open head row pushed onto another page before declaring it missing", async () => {
    vi.useFakeTimers();
    const original = wait(10);
    let updated = false;
    const load = vi.fn<NonNullable<Engine["botWaits"]>>((_session, before) => {
      if (!updated) return Promise.resolve(page([original]));
      if (before === null)
        return Promise.resolve(
          page([wait(30, { handoff_state: "done" })], "30:1"),
        );
      return Promise.resolve(page([{ ...original, phase: "running" }]));
    });
    const { result } = mount(engineWith({ botWaits: load }));
    await settle();
    updated = true;
    await act(async () => {
      await vi.advanceTimersByTimeAsync(BOT_WAITS_REFRESH_MS);
    });
    expect(result.current.map((row) => row.job_id)).toEqual([30, 10]);
    expect(result.current[1]?.phase).toBe("running");
  });

  it("ends a deleted open status rather than keeping it forever", async () => {
    vi.useFakeTimers();
    const load = vi
      .fn<NonNullable<Engine["botWaits"]>>()
      .mockResolvedValueOnce(page([wait()]))
      .mockResolvedValue(page([]));
    const { result } = mount(engineWith({ botWaits: load }));
    await settle();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(BOT_WAITS_REFRESH_MS);
    });
    expect(result.current).toEqual([]);
    load.mockClear();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(BOT_WAITS_REFRESH_MS);
    });
    expect(load).not.toHaveBeenCalled();
  });

  it("reacts to target outcomes and reconnects without waiting for a source event", async () => {
    vi.useFakeTimers();
    let row = wait();
    const load = vi.fn<NonNullable<Engine["botWaits"]>>(() =>
      Promise.resolve(page([row])),
    );
    const source = engineWith({ botWaits: load });
    const { result, rerender } = mount(source);
    await settle();
    row = { ...row, phase: "running" };
    rerender({
      engine: { ...source, events: [event(5, "ai_started", 20n)] },
      sessionId: 10n,
      visible: true,
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(BOT_WAITS_EVENT_MS);
    });
    expect(result.current[0]?.phase).toBe("running");
    rerender({
      engine: { ...source, status: "offline" },
      sessionId: 10n,
      visible: true,
    });
    expect(result.current).toEqual([]);
    row = { ...row, state: "failed", phase: "failed", handoff_state: "done" };
    rerender({ engine: source, sessionId: 10n, visible: true });
    await settle();
    expect(result.current[0]?.state).toBe("failed");
  });

  it("cancels and isolates late pages across sessions, pairing changes and hiding", async () => {
    let resolve: (page: BotWaitPage) => void = () => undefined;
    const load = vi.fn<NonNullable<Engine["botWaits"]>>(
      () =>
        new Promise((done) => {
          resolve = done;
        }),
    );
    const source = engineWith({ botWaits: load });
    const { result, rerender, unmount } = mount(source);
    const oldSignal = load.mock.calls[0]?.[2];
    const finishOld = resolve;
    rerender({ engine: source, sessionId: 11n, visible: true });
    expect(oldSignal?.aborted).toBe(true);
    expect(result.current).toEqual([]);
    finishOld(page([wait()]));
    resolve(page([wait(13)], null, 11));
    await settle();
    expect(result.current.map((row) => row.job_id)).toEqual([13]);
    rerender({
      engine: { ...source, key: "other" },
      sessionId: 11n,
      visible: true,
    });
    expect(result.current).toEqual([]);
    const signal = load.mock.calls.at(-1)?.[2];
    rerender({ engine: source, sessionId: 11n, visible: false });
    expect(signal?.aborted).toBe(true);
    resolve(page([wait(14)], null, 11));
    await settle();
    expect(result.current).toEqual([]);
    unmount();
  });

  it("does not fetch an offline or invisible chat or one with no supported transport", async () => {
    const load = vi.fn<NonNullable<Engine["botWaits"]>>(() =>
      Promise.resolve(page([])),
    );
    const source = engineWith({ botWaits: load });
    const { rerender } = mount(source, 10n, false);
    rerender({
      engine: { ...source, status: "offline" },
      sessionId: 10n,
      visible: true,
    });
    rerender({ engine: engineWith(), sessionId: 10n, visible: true });
    await settle();
    expect(load).not.toHaveBeenCalled();
  });

  it("revalidates historical reply access on reconnect before showing old jobs", async () => {
    const first = wait(20, { handoff_state: "done" });
    const older = wait(10, {
      state: "done",
      phase: "done",
      handoff_state: "done",
      report_turn: 50,
      reply_truncated: true,
    });
    let removed = false;
    const load = vi.fn<NonNullable<Engine["botWaits"]>>((_session, before) =>
      Promise.resolve(
        before === null ? page([first], "20:1") : page(removed ? [] : [older]),
      ),
    );
    const source = engineWith({ botWaits: load });
    const { result, rerender } = mount(source);
    await settle();
    expect(result.current).toEqual([first, older]);
    rerender({
      engine: { ...source, status: "offline" },
      sessionId: 10n,
      visible: true,
    });
    removed = true;
    rerender({ engine: source, sessionId: 10n, visible: true });
    expect(result.current).toEqual([]);
    await settle();
    expect(result.current).toEqual([first]);
  });

  it.each([401, 403, 404])(
    "removes waiting lines and reply actions after a %i refusal",
    async (status) => {
      vi.useFakeTimers();
      const original = wait(10, {
        state: "done",
        phase: "done",
        handoff_state: "done",
        report_turn: 50,
        reply_truncated: true,
      });
      const load = vi
        .fn<NonNullable<Engine["botWaits"]>>()
        .mockResolvedValueOnce(page([wait(12), original]))
        .mockRejectedValue(new RequestError(status, "forbidden"));
      const { result } = mount(engineWith({ botWaits: load }));
      await settle();
      expect(result.current).toContain(original);
      await act(async () => {
        await vi.advanceTimersByTimeAsync(BOT_WAITS_REFRESH_MS);
      });
      expect(result.current).toEqual([]);
      load.mockClear();
      await act(async () => {
        await vi.advanceTimersByTimeAsync(BOT_WAITS_REFRESH_MS);
      });
      expect(load).not.toHaveBeenCalled();
    },
  );

  it("refreshes once more for an outcome that arrives during a request", async () => {
    vi.useFakeTimers();
    let finish: (value: BotWaitPage) => void = () => undefined;
    const load = vi
      .fn<NonNullable<Engine["botWaits"]>>()
      .mockImplementationOnce(
        () =>
          new Promise((resolve) => {
            finish = resolve;
          }),
      )
      .mockResolvedValue(page([wait(13)]));
    const source = engineWith({ botWaits: load });
    const { result, rerender } = mount(source);
    rerender({
      engine: { ...source, events: [event(5, "result")] },
      sessionId: 10n,
      visible: true,
    });
    finish(page([wait(12)]));
    await settle();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(BOT_WAITS_EVENT_MS);
    });
    expect(load).toHaveBeenCalledTimes(2);
    expect(result.current.map((row) => row.job_id)).toEqual([13]);
  });

  it("retains a known status on a transient error, retries, and does not poll unsupported engines", async () => {
    vi.useFakeTimers();
    const load = vi
      .fn<NonNullable<Engine["botWaits"]>>()
      .mockResolvedValueOnce(page([wait()]))
      .mockRejectedValueOnce(new RequestError(503, "unavailable"))
      .mockResolvedValue(
        page([
          wait(12, { state: "done", phase: "done", handoff_state: "done" }),
        ]),
      );
    const source = engineWith({ botWaits: load });
    const { result, rerender } = mount(source);
    await settle();
    const previous = result.current;
    await act(async () => {
      await vi.advanceTimersByTimeAsync(BOT_WAITS_REFRESH_MS);
    });
    expect(result.current).toBe(previous);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(BOT_WAITS_REFRESH_MS);
    });
    expect(result.current[0]?.state).toBe("done");
    const unsupported = vi
      .fn<NonNullable<Engine["botWaits"]>>()
      .mockRejectedValue(new RequestError(404, "not_found"));
    const old = engineWith({ key: "old", botWaits: unsupported });
    rerender({ engine: old, sessionId: 10n, visible: true });
    await settle();
    rerender({
      engine: { ...old, events: [event(4, "result")] },
      sessionId: 10n,
      visible: true,
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(3 * BOT_WAITS_REFRESH_MS);
    });
    expect(unsupported).toHaveBeenCalledTimes(1);
  });

  it("reloads historical terminal rows after a rewind and never revives old-log data", async () => {
    vi.useFakeTimers();
    const older = wait(10, { handoff_state: "done" });
    let rewound = false;
    const load = vi.fn<NonNullable<Engine["botWaits"]>>((_session, before) =>
      Promise.resolve(
        before === null
          ? page([wait(20, { handoff_state: "done" })], "20:1")
          : page([{ ...older, source_rewound: rewound }]),
      ),
    );
    const source = engineWith({ botWaits: load });
    const { result, rerender } = mount(source);
    await settle();
    rewound = true;
    load.mockClear();
    rerender({
      engine: { ...source, events: [event(100, "chat_rewound")] },
      sessionId: 10n,
      visible: true,
      revision: 1n,
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(BOT_WAITS_EVENT_MS);
    });
    expect(load.mock.calls.map((call) => call[1])).toEqual([null, "20:1"]);
    expect(result.current.map((row) => row.job_id)).toEqual([20]);
    rerender({ engine: { ...source, log: 2 }, sessionId: 10n, visible: true });
    expect(result.current).toEqual([]);
  });
});
