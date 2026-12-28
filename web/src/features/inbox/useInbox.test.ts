import { create } from "@bufbuild/protobuf";
import { act, fireEvent, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { subscribeInboxNotifications } from "../../liveNotifications";
import type { Engine } from "../connection";
import { load, type Item } from "./api";
import { useInbox } from "./useInbox";

const key = "ab".repeat(32);
const room = "cd".repeat(16);
const target = "ef".repeat(16);
const engine: Pick<Engine, "key" | "events" | "status"> = {
  key,
  events: [],
  status: "online",
};
const reply: Item = {
  id: "reply:42",
  kind: "reply",
  title: "Bot",
  body: "All done",
  at: 1_767_225_600_000,
  count: 2,
  read: false,
  pending: false,
  session: "12",
  cursor: "42",
  room: null,
  target: null,
};
const failure: Item = {
  ...reply,
  id: "failure:43",
  cursor: "43",
  kind: "failure",
  pending: true,
};
const mention: Item = {
  ...reply,
  id: "mention:1",
  kind: "mention",
  session: null,
  cursor: null,
  room,
  target,
};

function response(items: readonly unknown[], etag = '"feed"') {
  return Response.json({ items }, { headers: { ETag: etag } });
}

function server() {
  const fetch = vi.fn<(path: string, init: RequestInit) => Promise<Response>>();
  vi.stubGlobal("fetch", fetch);
  return fetch;
}

async function tick(ms = 0) {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
});

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("Inbox", () => {
  it("rejects ambiguous occurrences and malformed destinations before accepting the validator", async () => {
    const fetch = server();
    for (const items of [
      [reply, reply],
      [{ ...reply, kind: "progress" }],
      [{ ...reply, room: undefined }],
      [{ ...reply, room }],
      [{ ...reply, session: "0" }],
      [{ ...reply, cursor: "9223372036854775808" }],
      [{ ...reply, at: 8_640_000_000_000_001 }],
      [{ ...reply, count: 0 }],
      [{ ...reply, pending: 1 }],
    ]) {
      fetch.mockResolvedValueOnce(response(items));
      await expect(load(key, null)).rejects.toMatchObject({ code: "invalid" });
    }
    const approval = {
      ...reply,
      id: "approval:2",
      session: "0",
      kind: "approval",
      cursor: "9223372036854775807",
      pending: true,
      target: "2",
    };
    fetch.mockResolvedValueOnce(response([approval]));
    expect((await load(key, null))?.items).toEqual([approval]);
  });

  it("announces a new secure form without a chat or quick action, never a replay", async () => {
    const dispatch: Item = {
      ...reply,
      kind: "vault",
      id: "vault:2",
      title: "A bot used a secure form automatically",
      body: "Sent to the browser.",
      session: null,
      cursor: null,
      count: 1,
    };
    const earlier = { ...dispatch, id: "vault:1" };
    const fetch = server()
      .mockResolvedValueOnce(response([earlier]))
      .mockResolvedValueOnce(response([dispatch, earlier]));
    const alert = vi.fn();
    const unsubscribe = subscribeInboxNotifications(alert);
    try {
      const { result } = renderHook(() => useInbox(engine, "chat:12"));
      await tick(15_000);
      expect(result.current.items).toEqual([dispatch, earlier]);
      expect(alert).toHaveBeenCalledExactlyOnceWith(key, dispatch.id, null);
      for (const change of [
        { session: "12" },
        { target },
        { room },
        { pending: true },
        { id: reply.id },
      ]) {
        fetch.mockResolvedValueOnce(response([{ ...dispatch, ...change }]));
        await expect(load(key, null)).rejects.toMatchObject({
          code: "invalid",
        });
      }
    } finally {
      unsubscribe();
    }
  });

  it("only reads what is visible and never resolves a failure by looking at it", async () => {
    const focus = vi.spyOn(document, "hasFocus").mockReturnValue(false);
    const visibility = vi
      .spyOn(document, "visibilityState", "get")
      .mockReturnValue("hidden");
    const request: Item = {
      ...mention,
      id: "request:1",
      kind: "request",
      pending: true,
    };
    const writes: unknown[] = [];
    let items = [failure, reply, mention, request];
    server().mockImplementation((_path, init) => {
      if (typeof init.body === "string") {
        const change = JSON.parse(init.body) as { read: string[] };
        writes.push(change);
        items = items.map((item) =>
          change.read.includes(item.id) ? { ...item, read: true } : item,
        );
        return Promise.resolve(Response.json({ ok: true }));
      }
      return Promise.resolve(response(items));
    });
    const { result, rerender } = renderHook(
      ({ view, cards }) => useInbox(engine, view, cards),
      { initialProps: { view: "chat:12", cards: [] as string[] } },
    );
    await tick(20_000);
    expect(result.current.items).toEqual([]);
    visibility.mockReturnValue("visible");
    fireEvent(document, new Event("visibilitychange"));
    await tick();
    expect(result.current.items.every((item) => !item.read)).toBe(true);
    expect(writes).toEqual([]);
    focus.mockReturnValue(true);
    fireEvent(window, new Event("focus"));
    await tick();
    expect(result.current.items[0]).toMatchObject({
      read: true,
      pending: true,
    });
    expect(writes).toEqual([{ read: [failure.id, reply.id] }]);
    rerender({ view: `room:${room}`, cards: [`${target}:${target}`] });
    await tick();
    expect(writes.at(-1)).toEqual({ read: [mention.id] });
    expect(result.current.items.at(-1)?.read).toBe(false);
    rerender({ view: `room:${room}`, cards: [`${room}:${target}`] });
    await tick();
    expect(writes.at(-1)).toEqual({ read: [request.id] });
    expect(result.current.items.at(-1)?.pending).toBe(true);
  });

  it("keeps successful read batches and rolls back only the failed change", async () => {
    const items = Array.from({ length: 101 }, (_, i) => ({
      ...reply,
      id: `reply:${String(i)}`,
    }));
    const writes: unknown[] = [];
    server().mockImplementation((_path, init) => {
      if (typeof init.body !== "string")
        return Promise.resolve(response(items));
      writes.push(JSON.parse(init.body));
      return Promise.resolve(Response.json({ ok: writes.length === 1 }));
    });
    const { result } = renderHook(() => useInbox(engine, "inbox"));
    await tick();
    expect(writes).toEqual([]);
    const ids = items.map((item) => item.id);
    act(() => {
      result.current.markRead([...ids, "reply:0", "missing"]);
    });
    await tick();
    expect(writes).toEqual([
      { read: ids.slice(0, 100) },
      { read: ids.slice(100) },
    ]);
    expect(result.current.error).toBe(true);
    expect(result.current.items.filter((item) => !item.read)).toEqual([
      items.at(-1),
    ]);
  });

  it("ignores a stale refresh across an explicit resolution and a change of pairing", async () => {
    const delayed = new Promise<Response>((resolve) => {
      window.setTimeout(() => {
        resolve(response([failure]));
      }, 1000);
    });
    const fetch = server()
      .mockResolvedValueOnce(response([failure]))
      .mockReturnValueOnce(delayed)
      .mockResolvedValueOnce(Response.json({ ok: true }))
      .mockResolvedValueOnce(response([]))
      .mockResolvedValueOnce(response([mention]));
    const { result, rerender } = renderHook(
      (current) => useInbox(current, "inbox"),
      { initialProps: engine },
    );
    await tick();
    act(() => {
      result.current.refresh();
      result.current.resolve(failure.id);
    });
    expect(result.current.items[0]).toMatchObject({
      pending: false,
      read: true,
    });
    await tick();
    expect(fetch.mock.calls[2]?.[1].body).toBe(
      JSON.stringify({ resolve: failure.id }),
    );
    expect(result.current.items).toEqual([]);
    rerender({ ...engine, key: "12".repeat(32) });
    await tick();
    expect(
      new Headers(fetch.mock.calls.at(-1)?.[1].headers).has("If-None-Match"),
    ).toBe(false);
    await tick(1000);
    expect(result.current.items).toEqual([mention]);
  });

  it("can deliver live alerts in a hidden window without reading its open chat", async () => {
    vi.spyOn(document, "hidden", "get").mockReturnValue(true);
    vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");
    const alert = vi.fn();
    const unsubscribe = subscribeInboxNotifications(alert);
    const fetch = server()
      .mockResolvedValueOnce(response([reply]))
      .mockResolvedValueOnce(response([failure, reply]));
    try {
      const { result } = renderHook(() => useInbox(engine, "chat:12"));
      await tick(15_000);
      expect(result.current.items).toEqual([failure, reply]);
      expect(alert).toHaveBeenCalledExactlyOnceWith(key, failure.id, "chat:12");
      expect(fetch.mock.calls.map(([, init]) => init.method)).toEqual([
        "GET",
        "GET",
      ]);
    } finally {
      unsubscribe();
    }
  });

  it("coalesces relevant live events, reuses unchanged snapshots and never alerts for reconnect history", async () => {
    const alert = vi.fn();
    const unsubscribe = subscribeInboxNotifications(alert);
    const fetch = server()
      .mockResolvedValueOnce(response([mention]))
      .mockResolvedValueOnce(response([failure, mention], '"new"'))
      .mockResolvedValueOnce(new Response(null, { status: 304 }))
      .mockResolvedValueOnce(response([{ ...failure, id: "failure:99" }]));
    try {
      const { result, rerender, unmount } = renderHook(
        (current) => useInbox(current, null),
        { initialProps: engine },
      );
      await tick();
      const delta = create(EventSchema, { cursor: 1n, kind: "ai_delta" });
      rerender({ ...engine, events: [delta] });
      await tick(1000);
      expect(fetch).toHaveBeenCalledTimes(1);
      expect(alert).not.toHaveBeenCalled();
      const failed = create(EventSchema, { cursor: 2n, kind: "ai_failed" });
      rerender({ ...engine, events: [delta, failed] });
      rerender({
        ...engine,
        events: [
          delta,
          failed,
          create(EventSchema, { cursor: 3n, kind: "ask_resolved" }),
        ],
      });
      await tick(1000);
      expect(alert).toHaveBeenCalledExactlyOnceWith(key, failure.id, "chat:12");
      const snapshot = result.current.items;
      await tick(15_000);
      expect(
        new Headers(fetch.mock.calls[2]?.[1].headers).get("If-None-Match"),
      ).toBe('"new"');
      expect(result.current.items).toBe(snapshot);
      rerender({ ...engine, status: "offline" });
      await tick(30_000);
      rerender(engine);
      await tick();
      expect(result.current.items[0]?.id).toBe("failure:99");
      expect(alert).toHaveBeenCalledTimes(1);
      unmount();
      await tick(30_000);
      expect(fetch).toHaveBeenCalledTimes(4);
    } finally {
      unsubscribe();
    }
  });
});
