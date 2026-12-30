import { create } from "@bufbuild/protobuf";
import { act, fireEvent, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { subscribeInboxNotifications } from "../../liveNotifications";
import type { Engine } from "../connection";
import { changed } from "../connection/changes";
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
  sender: { kind: "bot", id: "7", name: "Scout" },
  chat: "Plans",
  unread: 2,
  action: null,
};
const failure: Item = {
  ...reply,
  id: "failure:43",
  cursor: "43",
  kind: "failure",
  pending: true,
};
const approval: Item = {
  ...reply,
  id: "approval:2",
  kind: "approval",
  count: 1,
  unread: 1,
  pending: true,
  target: "2",
};
const mention: Item = {
  ...reply,
  id: "mention:1",
  kind: "mention",
  session: null,
  cursor: null,
  room,
  target,
  sender: { kind: "person", id: "ab".repeat(16), name: "Jo" },
};

const NO_CARDS: readonly string[] = [];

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

async function invalidateInbox() {
  await tick();
  changed(key, [RpcMethod.INBOX_GET]);
  await tick();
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
      [{ ...reply, unread: 0 }],
      [{ ...reply, unread: 3 }],
      [{ ...reply, read: true }],
      [{ ...reply, sender: { ...reply.sender, id: "ab".repeat(16) } }],
      [{ ...reply, sender: { kind: "person", id: null, name: "Jo" } }],
      [{ ...mention, sender: reply.sender }],
      [{ ...mention, sender: { ...mention.sender, id: "7" } }],
      // Nothing but a pending approval of a visible chat can be decided.
      [{ ...reply, action: "/run date" }],
      [{ ...approval, action: "/run date", session: "0" }],
      [{ ...approval, action: "/run date", pending: false }],
      [{ ...approval, action: "/run date", target: "x2" }],
    ]) {
      fetch.mockResolvedValueOnce(response(items));
      await expect(load(key, null)).rejects.toMatchObject({ code: "invalid" });
    }
    const hidden = {
      ...approval,
      session: "0",
      cursor: "9223372036854775807",
      sender: null,
      chat: null,
    };
    const shown = { ...approval, action: "/run date" };
    const question = { ...hidden, id: "question:3", kind: "question" };
    fetch.mockResolvedValueOnce(response([hidden, question]));
    expect((await load(key, null))?.items).toEqual([hidden, question]);
    fetch.mockResolvedValueOnce(response([shown]));
    expect((await load(key, null))?.items).toEqual([shown]);
  });

  it("reads an engine that names neither sender, chat, unread count nor action", async () => {
    // JSON leaves these out.
    const older = {
      ...reply,
      sender: undefined,
      chat: undefined,
      unread: undefined,
      action: undefined,
    };
    server().mockResolvedValueOnce(
      response([older, { ...older, id: "reply:43", read: true }]),
    );
    const bare = { ...reply, sender: null, chat: null };
    expect((await load(key, null))?.items).toEqual([
      { ...bare, unread: 1 },
      { ...bare, id: "reply:43", read: true, unread: 0 },
    ]);
  });

  it("accepts a sent private value only without a destination of its own", async () => {
    const dispatch: Item = {
      ...reply,
      kind: "vault",
      id: "vault:2",
      title: "A bot used a secure form automatically",
      body: "Sent to the browser.",
      session: null,
      cursor: null,
      count: 1,
      sender: null,
      chat: null,
      unread: 1,
    };
    const fetch = server().mockResolvedValueOnce(response([dispatch]));
    expect((await load(key, null))?.items).toEqual([dispatch]);
    for (const change of [
      { session: "12" },
      { target },
      { room },
      { pending: true },
      { id: reply.id },
    ]) {
      fetch.mockResolvedValueOnce(response([{ ...dispatch, ...change }]));
      await expect(load(key, null)).rejects.toMatchObject({ code: "invalid" });
    }
  });

  it("announces a new friend request without a chat, never a replay", async () => {
    const request: Item = {
      ...mention,
      kind: "friend",
      id: "friend:2",
      room: null,
      pending: true,
    };
    const earlier = { ...request, id: "friend:1" };
    server()
      .mockResolvedValueOnce(response([earlier]))
      .mockResolvedValueOnce(response([request, earlier]));
    const alert = vi.fn();
    const unsubscribe = subscribeInboxNotifications(alert);
    try {
      const { result } = renderHook(() => useInbox(engine, "chat:12"));
      await invalidateInbox();
      expect(result.current.items).toEqual([request, earlier]);
      expect(alert).toHaveBeenCalledExactlyOnceWith(key, request.id, null);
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
          change.read.includes(item.id)
            ? { ...item, read: true, unread: 0 }
            : item,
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

  it("reads the chat beside the list and keeps pushed items quiet", async () => {
    const alert = vi.fn();
    const unsubscribe = subscribeInboxNotifications(alert);
    const writes: unknown[] = [];
    let items = [reply, mention];
    const fetch = server().mockImplementation((_path, init) => {
      if (typeof init.body !== "string")
        return Promise.resolve(response(items, `"${String(items.length)}"`));
      writes.push(JSON.parse(init.body));
      return Promise.resolve(Response.json({ ok: true }));
    });
    try {
      const { rerender } = renderHook(
        ({ listed }) => useInbox(engine, "chat:12", NO_CARDS, listed),
        { initialProps: { listed: true } },
      );
      await tick();
      expect(writes).toEqual([{ read: [reply.id] }]);
      items = [approval, { ...reply, read: true, unread: 0 }, mention];
      const before = fetch.mock.calls.length;
      await invalidateInbox();
      expect(fetch.mock.calls.length).toBeGreaterThan(before);
      expect(alert).not.toHaveBeenCalled();
      rerender({ listed: false });
      items = [{ ...mention, id: "mention:2" }, ...items];
      await invalidateInbox();
      expect(alert).toHaveBeenCalledExactlyOnceWith(
        key,
        "mention:2",
        `room:${room}`,
      );
    } finally {
      unsubscribe();
    }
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
    const { result } = renderHook(() => useInbox(engine, null, NO_CARDS, true));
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
      (current) => useInbox(current, null, NO_CARDS, true),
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
      await invalidateInbox();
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
      await invalidateInbox();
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
