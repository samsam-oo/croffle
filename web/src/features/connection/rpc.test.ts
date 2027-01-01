// @vitest-environment node
import { readFileSync } from "node:fs";

import { create, type MessageInitShape, toBinary } from "@bufbuild/protobuf";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { Event } from "../../generated/croffle/v1/envelope_pb";
import {
  type RpcFrame,
  RpcFrameSchema,
  RpcInvokeSchema,
  RpcListFilesSchema,
  RpcMethod,
  RpcUploadSchema,
} from "../../generated/croffle/v1/rpc_pb";
import { encodeValue } from "./domainRpc";
import { closeRpc, RpcClient, RpcError, rpcFor, type RpcRequest } from "./rpc";
import {
  decodeRpc,
  encodeRpc,
  RPC_CHUNK_BYTES,
  RPC_MAX_BYTES,
  RPC_MAX_INPUT_BYTES,
  RPC_MAX_REPLY_BYTES,
} from "./rpcWire";

type Init = MessageInitShape<typeof RpcFrameSchema>;

/** Controlled transport: no network, real protobuf bytes in both directions. */
class Socket {
  static all: Socket[] = [];
  protocol = "croffle.rpc.v1";
  binaryType = "blob";
  bufferedAmount = 0;
  sent: Uint8Array[] = [];
  closed = false;
  onopen: (() => void) | null = null;
  onclose: (() => void) | null = null;
  onerror: (() => void) | null = null;
  onmessage: ((message: { data: unknown }) => void) | null = null;

  readonly url: string;
  readonly requestedProtocol: string;

  constructor(url: string, requestedProtocol: string) {
    this.url = url;
    this.requestedProtocol = requestedProtocol;
    Socket.all.push(this);
  }

  open() {
    this.onopen?.();
  }

  send(bytes: Uint8Array) {
    if (this.closed) throw new Error("closed socket");
    this.sent.push(bytes.slice());
  }

  receive(init: Init) {
    this.raw(toBinary(RpcFrameSchema, create(RpcFrameSchema, init)));
  }

  raw(bytes: Uint8Array) {
    this.onmessage?.({ data: new Uint8Array(bytes).buffer });
  }

  close() {
    this.closed = true;
  }

  disconnect() {
    this.closed = true;
    this.onclose?.();
  }

  frames(): RpcFrame[] {
    return this.sent.map((bytes) => {
      const frame = decodeRpc(bytes);
      if (frame === null) throw new Error("client sent invalid protobuf");
      return frame;
    });
  }
}

const clients: RpcClient[] = [];
const files: RpcRequest = {
  case: "listFiles",
  value: create(RpcListFilesSchema, { cursor: 300n }),
};

function client() {
  const value = new RpcClient("00ff");
  clients.push(value);
  return value;
}

function call(value: RpcClient, request = files, options = {}) {
  const result = value.call(request, options);
  // Tests may intentionally leave a call pending until teardown.
  void result.catch(() => undefined);
  return result;
}

function socket(index = Socket.all.length - 1) {
  const value = Socket.all[index];
  if (value === undefined) throw new Error("missing socket");
  return value;
}

function ready(value = socket()) {
  value.open();
  value.receive({ payload: { case: "ready", value: { deviceId: 5n } } });
  return value;
}

function upload(
  bytes = new Blob([new Uint8Array(RPC_CHUNK_BYTES + 3)]),
): RpcRequest {
  return {
    case: "upload",
    bytes,
    value: create(RpcUploadSchema, {
      token: Uint8Array.from({ length: 16 }, (_, index) => index),
      name: "notes.txt",
      kind: "text/plain",
      size: bytes.size - 3,
      textSize: 3,
    }),
  };
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(0);
  Socket.all = [];
  vi.stubGlobal("WebSocket", Socket);
  vi.stubGlobal("window", {
    location: { href: "http://engine.example.com/app" },
  });
});

afterEach(() => {
  for (const value of clients.splice(0)) value.close();
  closeRpc("00ff");
  closeRpc("aabb");
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("RPC multiplexing and connection lifetime", () => {
  it("connects lazily, authenticates without a query key, then multiplexes out of order", async () => {
    const value = client();
    expect(Socket.all).toEqual([]);
    const first = call(value);
    const second = call(value);
    const ws = socket();
    expect(ws.url).toBe("ws://engine.example.com/rpc");
    expect(ws.requestedProtocol).toBe("croffle.rpc.v1");
    expect(ws.binaryType).toBe("arraybuffer");
    expect(ws.sent).toEqual([]);
    ws.open();
    expect(ws.frames()).toEqual([
      create(RpcFrameSchema, {
        payload: { case: "authenticate", value: { key: "00ff" } },
      }),
    ]);
    ws.receive({ payload: { case: "ready", value: { deviceId: 5n } } });
    expect(
      ws
        .frames()
        .slice(1)
        .map((frame) => [frame.id, frame.timeoutMs, frame.payload.case]),
    ).toEqual([
      [1, 30_000, "listFiles"],
      [2, 30_000, "listFiles"],
    ]);
    ws.receive({
      id: 2,
      payload: { case: "files", value: { files: [{ name: "second" }] } },
    });
    ws.receive({
      id: 1,
      payload: { case: "files", value: { files: [{ name: "first" }] } },
    });
    expect((await first).case).toBe("files");
    expect(await second).toMatchObject({
      case: "files",
      value: { files: [{ name: "second" }] },
    });
  });

  it("uses WSS for a secure origin and shares only the same paired key", () => {
    vi.stubGlobal("window", {
      location: { href: "https://engine.example.com/chats/2" },
    });
    const shared = rpcFor("00ff");
    expect(rpcFor("00ff")).toBe(shared);
    expect(rpcFor("aabb")).not.toBe(shared);
    void call(shared);
    expect(socket().url).toBe("wss://engine.example.com/rpc");
    closeRpc("00ff");
    expect(socket().closed).toBe(true);
    expect(rpcFor("00ff")).not.toBe(shared);
  });

  it("preserves the original total deadline across disconnect and authentication", async () => {
    const value = client();
    const result = call(value, files, { timeoutMs: 2_000 });
    const ws = ready();
    await vi.advanceTimersByTimeAsync(300);
    const stale = ws.onmessage;
    ws.disconnect();
    await vi.advanceTimersByTimeAsync(1_000);
    const next = ready();
    expect(next.frames()[1]).toMatchObject({ id: 1, timeoutMs: 700 });
    stale?.({
      data: encodeRpc(
        1,
        0,
        create(RpcFrameSchema, { payload: { case: "files", value: {} } })
          .payload,
      ).buffer,
    });
    await vi.advanceTimersByTimeAsync(700);
    await expect(result).rejects.toMatchObject({ code: "timeout" });
    expect(next.frames().at(-1)?.payload.case).toBe("cancel");
    expect(Socket.all).toHaveLength(2);
  });

  it("times out while connecting without sending a call or reconnecting forever", async () => {
    const result = call(client(), files, { timeoutMs: 100 });
    const ws = socket();
    await vi.advanceTimersByTimeAsync(100);
    await expect(result).rejects.toMatchObject({ code: "timeout" });
    expect(ws.sent).toEqual([]);
    ws.disconnect();
    await vi.advanceTimersByTimeAsync(20_000);
    expect(Socket.all).toHaveLength(1);
  });

  it("retries an authentication watchdog failure and rejects a changed subprotocol", async () => {
    const result = call(client(), files, { timeoutMs: 20_000 });
    const ws = socket();
    await vi.advanceTimersByTimeAsync(11_000);
    expect(ws.closed).toBe(true);
    expect(Socket.all).toHaveLength(2);
    const next = socket();
    next.protocol = "other";
    next.open();
    await expect(result).rejects.toMatchObject({ code: "invalid" });
  });

  it("terminates all calls and subscriptions on authorization failure without retries", async () => {
    const value = client();
    const first = call(value);
    const second = call(value);
    const errors = vi.fn();
    value.subscribe(0n, vi.fn(), errors);
    const ws = socket();
    ws.open();
    ws.receive({ payload: { case: "error", value: { code: "unauthorized" } } });
    await expect(first).rejects.toBeInstanceOf(RpcError);
    await expect(second).rejects.toMatchObject({ code: "unauthorized" });
    expect(errors).toHaveBeenCalledExactlyOnceWith("unauthorized");
    await expect(call(value)).rejects.toMatchObject({ code: "unauthorized" });
    await vi.advanceTimersByTimeAsync(100_000);
    expect(Socket.all).toHaveLength(1);
  });

  it("treats call errors as local and supports explicit close of pending work", async () => {
    const value = client();
    const first = call(value);
    const second = call(value);
    const ws = ready();
    ws.receive({
      id: 1,
      payload: { case: "error", value: { code: "forbidden" } },
    });
    await expect(first).rejects.toMatchObject({ code: "forbidden" });
    value.close();
    await expect(second).rejects.toMatchObject({ code: "closed" });
    await expect(call(value)).rejects.toMatchObject({ code: "closed" });
    expect(ws.closed).toBe(true);
  });

  it("cancels sent calls, ignores their late replies, and never reuses an ID", async () => {
    const value = client();
    const controller = new AbortController();
    const first = call(value, files, { signal: controller.signal });
    const ws = ready();
    controller.abort();
    await expect(first).rejects.toMatchObject({ code: "cancelled" });
    expect(ws.frames().at(-1)).toMatchObject({
      id: 1,
      timeoutMs: 0,
      payload: { case: "cancel" },
    });
    ws.receive({ id: 1, payload: { case: "files", value: {} } });
    const second = call(value);
    expect(ws.frames().at(-1)?.id).toBe(2);
    ws.receive({ id: 2, payload: { case: "files", value: {} } });
    await expect(second).resolves.toMatchObject({ case: "files" });
  });

  it("does not open a socket for aborted calls or invalid deadlines", async () => {
    const value = client();
    const controller = new AbortController();
    controller.abort();
    await expect(
      call(value, files, { signal: controller.signal }),
    ).rejects.toMatchObject({ code: "cancelled" });
    for (const timeoutMs of [0, -1, 180_001, 1.5, NaN]) {
      await expect(call(value, files, { timeoutMs })).rejects.toMatchObject({
        code: "invalid",
      });
    }
    expect(Socket.all).toEqual([]);
  });

  it("bounds pending work and drains simultaneous initial reads without overloading the connection", async () => {
    const value = client();
    const unsubscribe = value.subscribe(0n, vi.fn(), vi.fn());
    const secondSubscriptionError = vi.fn();
    value.subscribe(0n, vi.fn(), secondSubscriptionError);
    expect(secondSubscriptionError).toHaveBeenCalledWith("limited");
    const results = Array.from({ length: 255 }, () => call(value));
    await expect(call(value)).rejects.toMatchObject({ code: "limited" });
    const ws = ready();
    expect(ws.frames().filter((frame) => frame.id > 0)).toHaveLength(16);
    ws.receive({
      id: 1,
      payload: { case: "subscribed", value: { through: 0n } },
    });
    for (let id = 2; id <= 256; id++) {
      expect(ws.frames().some((frame) => frame.id === id)).toBe(true);
      expect(
        ws.frames().filter((frame) => frame.payload.case === "listFiles")
          .length -
          (id - 2),
      ).toBeLessThanOrEqual(15);
      ws.receive({ id, payload: { case: "files", value: {} } });
    }
    await Promise.all(results);
    unsubscribe();
    const result = call(value);
    ws.receive({ id: 257, payload: { case: "files", value: {} } });
    await expect(result).resolves.toMatchObject({ case: "files" });
  });

  it("queues bounded frames behind browser backpressure and recomputes send-time deadlines", async () => {
    const value = client();
    const first = call(value, files, { timeoutMs: 1_000 });
    const ws = socket();
    ws.open();
    ws.bufferedAmount = 2 * RPC_MAX_BYTES;
    ws.receive({ payload: { case: "ready", value: { deviceId: 1n } } });
    expect(ws.frames()).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(100);
    ws.bufferedAmount = 0;
    await vi.advanceTimersByTimeAsync(10);
    expect(ws.frames()[1]).toMatchObject({ id: 1, timeoutMs: 890 });
    ws.receive({ id: 1, payload: { case: "files", value: {} } });
    await first;
  });

  it("drops canceled, never-sent work behind backpressure without sending spurious cancellation", async () => {
    const value = client();
    const controller = new AbortController();
    const result = call(value, files, { signal: controller.signal });
    const ws = socket();
    ws.open();
    ws.bufferedAmount = 2 * RPC_MAX_BYTES;
    ws.receive({ payload: { case: "ready", value: { deviceId: 1n } } });
    controller.abort();
    ws.bufferedAmount = 0;
    await vi.advanceTimersByTimeAsync(10);
    await expect(result).rejects.toMatchObject({ code: "cancelled" });
    expect(ws.frames().map((frame) => frame.payload.case)).toEqual([
      "authenticate",
    ]);
  });

  it.each([
    "text",
    "oversize",
    "noncanonical",
    "timeout",
    "wrong-result",
    "before-ready",
  ])("fails terminally on invalid server traffic: %s", async (kind) => {
    const result = call(client());
    const ws = socket();
    if (kind !== "before-ready") ready(ws);
    if (kind === "text") ws.onmessage?.({ data: "not protobuf" });
    if (kind === "oversize") ws.raw(new Uint8Array(RPC_MAX_BYTES + 1));
    if (kind === "noncanonical") ws.raw(Uint8Array.from([0x62, 0, 8, 1]));
    if (kind === "timeout")
      ws.receive({
        id: 1,
        timeoutMs: 1,
        payload: { case: "files", value: {} },
      });
    if (kind === "wrong-result")
      ws.receive({ id: 1, payload: { case: "ok", value: {} } });
    if (kind === "before-ready")
      ws.receive({ id: 1, payload: { case: "files", value: {} } });
    await expect(result).rejects.toMatchObject({ code: "invalid" });
    expect(ws.closed).toBe(true);
  });
});

describe("retry safety and transport failures", () => {
  it.each(["limited", "unavailable", "timeout"])(
    "reconnects after a connection-level %s without poisoning calls or the live subscription",
    async (code) => {
      const value = client();
      const events = vi.fn<(event: Event) => void>();
      const errors = vi.fn();
      const unsubscribe = value.subscribe(0n, events, errors);
      const result = call(value);
      const ws = ready();
      ws.receive({
        id: 1,
        payload: {
          case: "event",
          value: { cursor: 1n, kind: "user", actorId: 9n },
        },
      });
      ws.receive({
        id: 1,
        payload: { case: "subscribed", value: { through: 2n } },
      });
      ws.receive({ payload: { case: "error", value: { code } } });
      expect(ws.closed).toBe(true);
      expect(errors).not.toHaveBeenCalled();
      await vi.advanceTimersByTimeAsync(1_000);
      const next = ready();
      expect(next.frames()[1]?.payload).toMatchObject({
        case: "subscribe",
        value: { after: 2n },
      });
      expect(next.frames()[2]).toMatchObject({
        id: 2,
        timeoutMs: 29_000,
        payload: { case: "listFiles" },
      });
      next.receive({
        id: 1,
        payload: {
          case: "event",
          value: { cursor: 3n, kind: "user", actorId: 9n },
        },
      });
      next.receive({
        id: 1,
        payload: { case: "subscribed", value: { through: 3n } },
      });
      next.receive({ id: 2, payload: { case: "files", value: {} } });
      await expect(result).resolves.toMatchObject({ case: "files" });
      next.receive({
        id: 1,
        payload: {
          case: "event",
          value: { cursor: 4n, kind: "user", actorId: 9n },
        },
      });
      expect(events.mock.calls.map(([event]) => event.cursor)).toEqual([
        1n,
        3n,
        4n,
      ]);
      expect(errors).not.toHaveBeenCalled();
      unsubscribe();
    },
  );

  it("replays monotone read marks with their exact original values", async () => {
    const value = client();
    const request = create(RpcFrameSchema, {
      payload: {
        case: "markRead",
        value: { chat: 7n, cursor: 300n },
      },
    }).payload;
    if (request.case !== "markRead") throw new Error("expected markRead");
    const result = call(value, request);
    const ws = ready();
    ws.disconnect();
    await vi.advanceTimersByTimeAsync(1_000);
    const next = ready();
    expect(next.frames()[1]?.payload).toEqual(ws.frames()[1]?.payload);
    next.receive({ id: 1, payload: { case: "ok", value: {} } });
    await expect(result).resolves.toMatchObject({ case: "ok" });
  });

  it("reconnects after a failed browser send instead of losing queued work", async () => {
    const value = client();
    const result = call(value);
    const second = call(value);
    const ws = socket();
    ws.open();
    vi.spyOn(ws, "send").mockImplementationOnce(() => {
      throw new Error("network send failure");
    });
    ws.receive({ payload: { case: "ready", value: { deviceId: 1n } } });
    expect(ws.closed).toBe(true);
    await vi.advanceTimersByTimeAsync(1_000);
    const next = ready();
    expect(
      next
        .frames()
        .slice(1)
        .map((frame) => frame.id),
    ).toEqual([1, 2]);
    next.receive({ id: 1, payload: { case: "files", value: {} } });
    next.receive({ id: 2, payload: { case: "files", value: {} } });
    await expect(result).resolves.toMatchObject({ case: "files" });
    await expect(second).resolves.toMatchObject({ case: "files" });
  });

  it("rejects an oversized local frame without starving other backpressured calls", async () => {
    const value = client();
    const request = upload();
    if (request.case !== "upload") throw new Error("expected upload");
    request.value.name = "x".repeat(RPC_MAX_BYTES);
    const oversized = call(value, request);
    const second = call(value);
    const ws = socket();
    ws.open();
    ws.bufferedAmount = 2 * RPC_MAX_BYTES;
    ws.receive({ payload: { case: "ready", value: { deviceId: 1n } } });
    ws.bufferedAmount = 0;
    await vi.advanceTimersByTimeAsync(10);
    await expect(oversized).rejects.toMatchObject({ code: "invalid" });
    expect(ws.frames().at(-1)).toMatchObject({
      id: 2,
      payload: { case: "listFiles" },
    });
    ws.receive({ id: 2, payload: { case: "files", value: {} } });
    await expect(second).resolves.toMatchObject({ case: "files" });
  });

  it("settles all calls on revocation even if a subscription error callback throws", async () => {
    const value = client();
    value.subscribe(0n, vi.fn(), () => {
      throw new Error("consumer callback failed");
    });
    const result = call(value);
    const ws = ready();
    expect(() => {
      ws.receive({
        payload: { case: "error", value: { code: "unauthorized" } },
      });
    }).toThrow("consumer callback failed");
    await expect(result).rejects.toMatchObject({ code: "unauthorized" });
    expect(ws.closed).toBe(true);
    await vi.advanceTimersByTimeAsync(20_000);
    expect(Socket.all).toHaveLength(1);
  });
});

describe("resumable event subscriptions", () => {
  it("resumes after applied events and hidden replay cursors, dropping duplicates and stale sockets", async () => {
    const value = client();
    const events = vi.fn<(event: Event) => void>();
    const errors = vi.fn();
    const unsubscribe = value.subscribe(5n, events, errors);
    const ws = ready();
    expect(ws.frames()[1]?.payload).toMatchObject({
      case: "subscribe",
      value: { after: 5n },
    });
    const event = (cursor: bigint): Init => ({
      id: 1,
      payload: { case: "event", value: { cursor, actorId: 9n, kind: "user" } },
    });
    ws.receive(event(6n));
    ws.receive(event(6n));
    ws.receive({
      id: 1,
      payload: { case: "subscribed", value: { through: 8n } },
    });
    const stale = ws.onmessage;
    ws.disconnect();
    await vi.advanceTimersByTimeAsync(1_000);
    const next = ready();
    expect(next.frames()[1]?.payload).toMatchObject({
      case: "subscribe",
      value: { after: 8n },
    });
    stale?.({
      data: toBinary(RpcFrameSchema, create(RpcFrameSchema, event(99n))).buffer,
    });
    next.receive(event(8n));
    next.receive(event(10n));
    next.receive({
      id: 1,
      payload: { case: "subscribed", value: { through: 10n } },
    });
    expect(events.mock.calls.map(([entry]) => entry.cursor)).toEqual([6n, 10n]);
    expect(errors).not.toHaveBeenCalled();
    unsubscribe();
    expect(next.frames().at(-1)?.payload.case).toBe("cancel");
    next.receive(event(11n));
    expect(events).toHaveBeenCalledTimes(2);
  });

  it("reconnects silent sockets when ping is not echoed and ignores stale closes", async () => {
    const value = client();
    value.subscribe(0n, vi.fn(), vi.fn());
    const ws = ready();
    ws.receive({
      id: 1,
      payload: { case: "subscribed", value: { through: 0n } },
    });
    const staleClose = ws.onclose;
    await vi.advanceTimersByTimeAsync(25_000);
    expect(ws.frames().at(-1)).toMatchObject({
      id: 0,
      timeoutMs: 0,
      payload: { case: "ping", value: { nonce: 1n } },
    });
    await vi.advanceTimersByTimeAsync(11_000);
    expect(ws.closed).toBe(true);
    const next = ready();
    staleClose?.();
    expect(next.closed).toBe(false);
    expect(next.frames()[1]?.payload.case).toBe("subscribe");
  });

  it("keeps a subscribed stream alive only with the matching ping response", async () => {
    const value = client();
    value.subscribe(0n, vi.fn(), vi.fn());
    const ws = ready();
    ws.receive({
      id: 1,
      payload: { case: "subscribed", value: { through: 0n } },
    });
    await vi.advanceTimersByTimeAsync(25_000);
    ws.receive({ payload: { case: "ping", value: { nonce: 1n } } });
    await vi.advanceTimersByTimeAsync(10_000);
    expect(ws.closed).toBe(false);
    await vi.advanceTimersByTimeAsync(15_000);
    expect(ws.frames().at(-1)?.payload).toMatchObject({
      case: "ping",
      value: { nonce: 2n },
    });
    ws.receive({ payload: { case: "ping", value: { nonce: 1n } } });
    expect(ws.closed).toBe(true);
  });

  it("keeps the live subscription beyond its initial replay deadline", async () => {
    const value = client();
    const errors = vi.fn();
    value.subscribe(0n, vi.fn(), errors);
    const ws = ready();
    ws.receive({
      id: 1,
      payload: { case: "subscribed", value: { through: 0n } },
    });
    await vi.advanceTimersByTimeAsync(25_000);
    ws.receive({ payload: { case: "ping", value: { nonce: 1n } } });
    await vi.advanceTimersByTimeAsync(6_000);
    ws.receive({
      id: 1,
      payload: {
        case: "event",
        value: { cursor: 1n, actorId: 9n, kind: "user" },
      },
    });
    expect(errors).not.toHaveBeenCalled();
  });

  it("reports replay errors once and does not resurrect an unsubscribed stream", async () => {
    const value = client();
    const errors = vi.fn();
    const unsubscribe = value.subscribe(99n, vi.fn(), errors);
    const ws = ready();
    ws.receive({
      id: 1,
      payload: { case: "error", value: { code: "conflict" } },
    });
    expect(errors).toHaveBeenCalledExactlyOnceWith("conflict");
    unsubscribe();
    ws.disconnect();
    await vi.advanceTimersByTimeAsync(1_000);
    expect(Socket.all).toHaveLength(1);
  });

  it("tries a replay that never ends again on another connection, from where it was", async () => {
    const value = client();
    const errors = vi.fn();
    const lost = vi.fn();
    value.subscribe(0n, vi.fn(), errors, { onLost: lost });
    const ws = ready();
    ws.receive({
      id: 1,
      payload: {
        case: "event",
        value: { cursor: 4n, actorId: 9n, kind: "user" },
      },
    });
    await vi.advanceTimersByTimeAsync(25_000);
    ws.receive({ payload: { case: "ping", value: { nonce: 1n } } });
    await vi.advanceTimersByTimeAsync(5_000);
    expect(ws.closed).toBe(true);
    expect(lost).toHaveBeenCalledOnce();
    await vi.advanceTimersByTimeAsync(1_000);
    const next = ready();
    expect(next.frames()[1]).toMatchObject({
      timeoutMs: 30_000,
      payload: { case: "subscribe", value: { after: 4n } },
    });
    expect(errors).not.toHaveBeenCalled();
  });

  it.each([
    [
      "refuses connections",
      (ws: Socket) => {
        ws.disconnect();
      },
    ],
    [
      "accepts them and says nothing",
      (ws: Socket) => {
        ws.open();
      },
    ],
    ["never answers", () => undefined],
  ])(
    "never gives up the log while an engine %s, and is back once it is",
    async (_how, answer) => {
      const value = client();
      const errors = vi.fn();
      const readies = vi.fn();
      value.subscribe(0n, vi.fn(), errors, { onReady: readies });
      const snapshot: Init = {
        id: 1,
        payload: {
          case: "subscribed",
          value: { through: 3n, ready: { deviceId: 5n, cursor: 3n } },
        },
      };
      ready().receive(snapshot);
      socket().disconnect();
      // Far longer than one catch-up may take.
      const handled = new Set(Socket.all);
      for (let second = 0; second < 600; second += 1) {
        await vi.advanceTimersByTimeAsync(1_000);
        const attempt = socket();
        if (!handled.has(attempt)) {
          handled.add(attempt);
          answer(attempt);
        }
      }
      expect(Socket.all.length).toBeGreaterThan(10);
      expect(errors).not.toHaveBeenCalled();

      // At most the longest pause and one attempt without an answer.
      const { length } = Socket.all;
      for (let second = 0; second < 41 && length === Socket.all.length;) {
        await vi.advanceTimersByTimeAsync(1_000);
        second += 1;
      }
      expect(Socket.all).toHaveLength(length + 1);
      ready().receive(snapshot);
      expect(readies).toHaveBeenCalledTimes(2);
    },
  );

  it("has an open connection prove itself on waking, and replaces a dead one", async () => {
    const value = client();
    value.subscribe(0n, vi.fn(), vi.fn());
    const ws = ready();
    ws.receive({
      id: 1,
      payload: { case: "subscribed", value: { through: 0n } },
    });
    value.wake();
    expect(ws.frames().at(-1)?.payload).toMatchObject({
      case: "ping",
      value: { nonce: 1n },
    });
    // A second wake does not ask again before the answer is due.
    const asked = ws.sent.length;
    value.wake();
    expect(ws.sent).toHaveLength(asked);
    ws.receive({ payload: { case: "ping", value: { nonce: 1n } } });
    await vi.advanceTimersByTimeAsync(20_000);
    expect(ws.closed).toBe(false);

    value.wake();
    await vi.advanceTimersByTimeAsync(6_000);
    expect(ws.closed).toBe(true);
    expect(ready().frames()[1]?.payload.case).toBe("subscribe");
  });

  it.each([
    ["the handshake", false],
    ["a pong", true],
  ])(
    "does not wait for timers that slept while %s was due",
    async (_what, connected) => {
      const value = client();
      value.subscribe(0n, vi.fn(), vi.fn());
      const ws = socket();
      if (connected) {
        ready(ws);
        await vi.advanceTimersByTimeAsync(25_000);
      }
      value.wake();
      expect(ws.closed).toBe(false);
      // The computer slept: an hour passed for the clock, but for no timer.
      vi.setSystemTime(Date.now() + 3_600_000);
      value.wake();
      expect(ws.closed).toBe(true);
      expect(Socket.all).toHaveLength(2);
    },
  );

  it("opens nothing while it is paused, and sends what waited afterwards", async () => {
    const value = client();
    const sent = call(value, files, { timeoutMs: 180_000 });
    const ws = ready();
    value.pause();
    expect(ws.closed).toBe(true);
    const waiting = call(value, files, { timeoutMs: 60_000 });
    const late = call(value, files, { timeoutMs: 1_000 });
    value.wake();
    value.reconnect();
    await vi.advanceTimersByTimeAsync(40_000);
    expect(Socket.all).toHaveLength(1);
    await expect(late).rejects.toMatchObject({ code: "timeout" });

    value.resume();
    const next = ready();
    expect(next.frames().map(({ payload }) => payload.case)).toEqual([
      "authenticate",
      "listFiles",
      "listFiles",
    ]);
    for (const id of [1, 2])
      next.receive({ id, payload: { case: "files", value: {} } });
    await expect(sent).resolves.toMatchObject({ case: "files" });
    await expect(waiting).resolves.toMatchObject({ case: "files" });
  });

  it("stops a consumer that cannot apply an event", () => {
    const value = client();
    void call(value);
    const ws = ready();
    const failed = vi.fn();
    value.subscribe(
      0n,
      () => {
        throw new Error("cannot apply");
      },
      failed,
    );
    ws.receive({
      id: 2,
      payload: {
        case: "event",
        value: { cursor: 1n, kind: "user", actorId: 9n },
      },
    });
    expect(failed).toHaveBeenCalledExactlyOnceWith("internal");
    expect(ws.frames().at(-1)).toMatchObject({
      id: 2,
      payload: { case: "cancel" },
    });
  });
});

describe("credit-controlled upload and bounded download", () => {
  it("sends exactly one original-plus-text chunk for each credit and resolves uploaded", async () => {
    const value = client();
    const source = Uint8Array.from(
      { length: RPC_CHUNK_BYTES + 3 },
      (_, index) => index % 251,
    );
    const result = call(value, upload(new Blob([source])));
    const ws = ready();
    expect(ws.frames().map((frame) => frame.payload.case)).toEqual([
      "authenticate",
      "upload",
    ]);
    ws.receive({ id: 1, payload: { case: "credit", value: { offset: 0 } } });
    await vi.advanceTimersByTimeAsync(0);
    const first = ws.frames().at(-1);
    expect(first).toMatchObject({
      id: 1,
      timeoutMs: 0,
      payload: { case: "chunk", value: { offset: 0 } },
    });
    if (first?.payload.case !== "chunk") throw new Error("missing first chunk");
    expect(first.payload.value.data).toEqual(
      source.subarray(0, RPC_CHUNK_BYTES),
    );
    expect(
      ws.frames().filter((frame) => frame.payload.case === "chunk"),
    ).toHaveLength(1);
    ws.receive({
      id: 1,
      payload: { case: "credit", value: { offset: RPC_CHUNK_BYTES } },
    });
    await vi.advanceTimersByTimeAsync(0);
    const last = ws.frames().at(-1);
    if (last?.payload.case !== "chunk") throw new Error("missing last chunk");
    expect(last.payload.value.offset).toBe(RPC_CHUNK_BYTES);
    expect(last.payload.value.data).toEqual(source.subarray(RPC_CHUNK_BYTES));
    ws.receive({
      id: 1,
      payload: { case: "uploaded", value: { id: "0".repeat(32) } },
    });
    await expect(result).resolves.toMatchObject({ case: "uploaded" });
  });

  it("restarts an interrupted upload with the same token and byte zero", async () => {
    const value = client();
    const request = upload();
    const result = call(value, request);
    const ws = ready();
    ws.receive({ id: 1, payload: { case: "credit", value: {} } });
    await vi.advanceTimersByTimeAsync(0);
    ws.disconnect();
    await vi.advanceTimersByTimeAsync(1_000);
    const next = ready();
    expect(next.frames()[1]?.payload).toEqual(ws.frames()[1]?.payload);
    expect(next.frames().map((frame) => frame.payload.case)).toEqual([
      "authenticate",
      "upload",
    ]);
    next.receive({ id: 1, payload: { case: "credit", value: {} } });
    await vi.advanceTimersByTimeAsync(0);
    expect(next.frames().at(-1)?.payload).toEqual(ws.frames().at(-1)?.payload);
    // A committed deduplicated request may return immediately after metadata.
    next.receive({
      id: 1,
      payload: { case: "uploaded", value: { id: "a".repeat(32) } },
    });
    await expect(result).resolves.toMatchObject({ case: "uploaded" });
  });

  it("does not send a stale Blob read after cancellation or reconnect", async () => {
    const value = client();
    let complete: ((bytes: ArrayBuffer) => void) | undefined;
    const bytes = new Blob([new Uint8Array(4)]);
    vi.spyOn(bytes, "slice").mockReturnValue({
      arrayBuffer: () =>
        new Promise<ArrayBuffer>((resolve) => {
          complete = resolve;
        }),
    } as Blob);
    const controller = new AbortController();
    const result = call(value, upload(bytes), { signal: controller.signal });
    const ws = ready();
    ws.receive({ id: 1, payload: { case: "credit", value: {} } });
    controller.abort();
    complete?.(new ArrayBuffer(4));
    await vi.advanceTimersByTimeAsync(0);
    await expect(result).rejects.toMatchObject({ code: "cancelled" });
    expect(ws.frames().map((frame) => frame.payload.case)).toEqual([
      "authenticate",
      "upload",
      "cancel",
    ]);
  });

  it("rejects wrong or duplicate credits and queues uploads above the six active permits", async () => {
    const value = client();
    for (let index = 0; index < 7; index++) void call(value, upload());
    const ws = ready();
    expect(
      ws.frames().filter((frame) => frame.payload.case === "upload"),
    ).toHaveLength(6);
    ws.receive({ id: 1, payload: { case: "credit", value: { offset: 1 } } });
    expect(ws.closed).toBe(true);
    const another = client();
    const result = call(another, upload());
    const next = ready();
    next.receive({ id: 1, payload: { case: "credit", value: {} } });
    next.receive({ id: 1, payload: { case: "credit", value: {} } });
    await expect(result).rejects.toMatchObject({ code: "invalid" });
  });

  it("rejects mismatched upload metadata before creating a socket", async () => {
    const value = client();
    const request = upload();
    if (request.case !== "upload") throw new Error("expected upload");
    request.value.textSize++;
    await expect(call(value, request)).rejects.toMatchObject({
      code: "invalid",
    });
    expect(Socket.all).toHaveLength(0);
  });

  it.each(["valid", "offset", "short", "beyond"])(
    "validates download ranges: %s",
    async (kind) => {
      const value = client();
      const request = create(RpcFrameSchema, {
        payload: {
          case: "download",
          value: { cursor: 1n, index: 0, offset: 4 },
        },
      }).payload;
      if (request.case !== "download") throw new Error("expected download");
      const result = call(value, request);
      const ws = ready();
      ws.receive({
        id: 1,
        payload: {
          case: "data",
          value: {
            offset: kind === "offset" ? 3 : 4,
            size: kind === "beyond" ? 3 : 7,
            data: new Uint8Array(kind === "short" ? 2 : 3),
          },
        },
      });
      if (kind === "valid")
        await expect(result).resolves.toMatchObject({ case: "data" });
      else await expect(result).rejects.toMatchObject({ code: "invalid" });
    },
  );
});

describe("pending upload reads across socket generations", () => {
  it("ignores completion from a stale socket even when the new socket reused its numeric ID", async () => {
    const value = client();
    const completions: ((data: ArrayBuffer) => void)[] = [];
    const bytes = new Blob([new Uint8Array(4)]);
    vi.spyOn(bytes, "slice").mockImplementation(
      () =>
        ({
          arrayBuffer: () =>
            new Promise<ArrayBuffer>((resolve) => {
              completions.push(resolve);
            }),
        }) as Blob,
    );
    const result = call(value, upload(bytes));
    const ws = ready();
    ws.receive({ id: 1, payload: { case: "credit", value: {} } });
    ws.disconnect();
    await vi.advanceTimersByTimeAsync(1_000);
    const next = ready();
    next.receive({ id: 1, payload: { case: "credit", value: {} } });
    completions[0]?.(new Uint8Array([9, 9, 9, 9]).buffer);
    await vi.advanceTimersByTimeAsync(0);
    expect(next.frames().map((frame) => frame.payload.case)).toEqual([
      "authenticate",
      "upload",
    ]);
    completions[1]?.(new Uint8Array([1, 2, 3, 4]).buffer);
    await vi.advanceTimersByTimeAsync(0);
    expect(next.frames().at(-1)?.payload).toMatchObject({
      case: "chunk",
      value: { offset: 0, data: new Uint8Array([1, 2, 3, 4]) },
    });
    next.receive({
      id: 1,
      payload: { case: "uploaded", value: { id: "b".repeat(32) } },
    });
    await expect(result).resolves.toMatchObject({ case: "uploaded" });
  });
});

function invoke(size = 0): RpcRequest {
  return {
    case: "invoke",
    value: create(RpcInvokeSchema, {
      method: RpcMethod.BOTS_LIST,
      size,
      data: new Uint8Array(size <= RPC_CHUNK_BYTES ? size : 0),
    }),
    bytes: new Blob([new Uint8Array(size)]),
  };
}

describe("domain calls and action replay boundaries", () => {
  it.each(["invoke", "sendChat", "decide"] as const)(
    "never replays a sent %s after losing its outcome",
    async (kind) => {
      const value = client();
      value.subscribe(0n, vi.fn(), vi.fn());
      const request =
        kind === "invoke"
          ? invoke()
          : create(RpcFrameSchema, {
              payload:
                kind === "sendChat"
                  ? {
                      case: "sendChat",
                      value: { text: "hello", sessionId: 7n },
                    }
                  : {
                      case: "decide",
                      value: { approvalId: 9n, approve: true },
                    },
            }).payload;
      if (
        request.case !== "invoke" &&
        request.case !== "sendChat" &&
        request.case !== "decide"
      )
        throw new Error("missing request");
      const result = call(value, request);
      const ws = ready();
      ws.receive({
        id: 1,
        payload: { case: "subscribed", value: { through: 0n } },
      });
      ws.disconnect();
      await expect(result).rejects.toMatchObject({ code: "disconnected" });
      await vi.advanceTimersByTimeAsync(1_000);
      const next = ready();
      expect(next.frames().map((frame) => frame.payload.case)).toEqual([
        "authenticate",
        "subscribe",
      ]);
    },
  );

  it("does not replay an action when send throws with an unknown delivery outcome", async () => {
    const value = client();
    const result = call(value, invoke());
    const ws = socket();
    ws.open();
    vi.spyOn(ws, "send").mockImplementationOnce(() => {
      throw new Error("lost delivery acknowledgement");
    });
    ws.receive({ payload: { case: "ready", value: { deviceId: 5n } } });
    await expect(result).rejects.toMatchObject({ code: "disconnected" });
    await vi.advanceTimersByTimeAsync(10_000);
    expect(Socket.all).toHaveLength(1);
  });

  it("sends an unsent action only once after reconnect and keeps its original deadline", async () => {
    const value = client();
    const result = call(value, invoke(), { timeoutMs: 2_000 });
    const ws = socket();
    ws.open();
    ws.bufferedAmount = 2 * RPC_MAX_BYTES;
    ws.receive({ payload: { case: "ready", value: { deviceId: 5n } } });
    ws.disconnect();
    await vi.advanceTimersByTimeAsync(1_000);
    const next = ready();
    expect(next.frames()[1]).toMatchObject({
      id: 1,
      timeoutMs: 1_000,
      payload: { case: "invoke" },
    });
    next.receive({
      id: 1,
      payload: { case: "reply", value: { status: 304, etag: "unchanged" } },
    });
    await expect(result).resolves.toMatchObject({
      case: "reply",
      value: { status: 304, etag: "unchanged", size: 0, offset: 0 },
    });
  });

  it("does not replay a partly assembled invoke reply after disconnect", async () => {
    const value = client();
    const result = call(value, invoke());
    const queued = call(value);
    const ws = ready();
    ws.receive({
      id: 1,
      payload: {
        case: "reply",
        value: {
          status: 200,
          size: RPC_CHUNK_BYTES + 1,
          data: new Uint8Array(RPC_CHUNK_BYTES),
        },
      },
    });
    ws.disconnect();
    await expect(result).rejects.toMatchObject({ code: "disconnected" });
    await vi.advanceTimersByTimeAsync(1_000);
    const next = ready();
    expect(next.frames().map((frame) => frame.payload.case)).toEqual([
      "authenticate",
      "listFiles",
    ]);
    next.receive({ id: 1, payload: { case: "files", value: {} } });
    await queued;
  });

  it("expires and aborts queued calls without sending or canceling them", async () => {
    const value = client();
    for (let index = 0; index < 16; index++) void call(value);
    const ws = ready();
    const timeout = call(value, invoke(), { timeoutMs: 100 });
    const controller = new AbortController();
    const aborted = call(value, invoke(), { signal: controller.signal });
    controller.abort();
    await vi.advanceTimersByTimeAsync(100);
    await expect(timeout).rejects.toMatchObject({ code: "timeout" });
    await expect(aborted).rejects.toMatchObject({ code: "cancelled" });
    expect(
      ws
        .frames()
        .some((frame) =>
          ["cancel", "invoke"].includes(frame.payload.case ?? ""),
        ),
    ).toBe(false);
  });

  it("settles send-chat and approval actions only on matching ok replies", async () => {
    const value = client();
    const request = create(RpcFrameSchema, {
      payload: { case: "decide", value: { approvalId: 7n, approve: false } },
    }).payload;
    if (request.case !== "decide") throw new Error("missing decision");
    const result = call(value, request);
    const ws = ready();
    ws.receive({ id: 1, payload: { case: "ok", value: {} } });
    await expect(result).resolves.toMatchObject({ case: "ok" });
  });
});

describe("credited domain input and assembled replies", () => {
  it("streams large invokes only on credit, preserving inline small payloads", async () => {
    const value = client();
    const request = invoke(RPC_CHUNK_BYTES + 3);
    const result = call(value, request);
    const inline = call(value, invoke(3));
    const ws = ready();
    expect(ws.frames()[1]?.payload).toMatchObject({
      case: "invoke",
      value: { size: RPC_CHUNK_BYTES + 3, data: new Uint8Array(0) },
    });
    expect(ws.frames()[2]?.payload).toMatchObject({
      case: "invoke",
      value: { size: 3, data: new Uint8Array(3) },
    });
    ws.receive({ id: 1, payload: { case: "credit", value: { offset: 0 } } });
    await vi.advanceTimersByTimeAsync(0);
    expect(ws.frames().at(-1)?.payload).toMatchObject({
      case: "chunk",
      value: { offset: 0, data: new Uint8Array(RPC_CHUNK_BYTES) },
    });
    ws.receive({
      id: 1,
      payload: { case: "credit", value: { offset: RPC_CHUNK_BYTES } },
    });
    await vi.advanceTimersByTimeAsync(0);
    expect(ws.frames().at(-1)?.payload).toMatchObject({
      case: "chunk",
      value: { offset: RPC_CHUNK_BYTES, data: new Uint8Array(3) },
    });
    ws.receive({
      id: 1,
      payload: { case: "reply", value: { status: 201 } },
    });
    ws.receive({
      id: 2,
      payload: { case: "reply", value: { status: 422 } },
    });
    await expect(result).resolves.toMatchObject({
      case: "reply",
      value: { status: 201 },
    });
    await expect(inline).resolves.toMatchObject({
      case: "reply",
      value: { status: 422 },
    });
  });

  it("queues credited invokes with file uploads while allowing unrelated reads through", async () => {
    const value = client();
    const controller = new AbortController();
    const first = call(value, upload(), { signal: controller.signal });
    for (let index = 0; index < 5; index++) void call(value, upload());
    const domain = call(value, invoke(RPC_CHUNK_BYTES + 1));
    const read = call(value);
    const ws = ready();
    expect(ws.frames().at(-1)?.payload.case).toBe("listFiles");
    expect(ws.frames().some((frame) => frame.payload.case === "invoke")).toBe(
      false,
    );
    controller.abort();
    await expect(first).rejects.toMatchObject({ code: "cancelled" });
    expect(ws.frames().at(-1)?.payload.case).toBe("invoke");
    ws.receive({ id: 7, payload: { case: "files", value: {} } });
    await read;
    value.close();
    await expect(domain).rejects.toMatchObject({ code: "closed" });
  });

  it("rejects another credit until the previous Blob chunk actually leaves backpressure", async () => {
    const value = client();
    const result = call(value, invoke(RPC_CHUNK_BYTES + 3));
    const ws = ready();
    ws.bufferedAmount = 2 * RPC_MAX_BYTES;
    ws.receive({ id: 1, payload: { case: "credit", value: {} } });
    await vi.advanceTimersByTimeAsync(0);
    ws.receive({
      id: 1,
      payload: { case: "credit", value: { offset: RPC_CHUNK_BYTES } },
    });
    await expect(result).rejects.toMatchObject({ code: "invalid" });
  });

  it("assembles interleaved replies without losing metadata or copying single-frame data", async () => {
    const value = client();
    const first = call(value, invoke());
    const second = call(value, invoke());
    const ws = ready();
    const meta = {
      status: 200,
      size: RPC_CHUNK_BYTES + 3,
      mime: "image/png",
      etag: "version",
      browser: true,
    };
    const initial = new Uint8Array(RPC_CHUNK_BYTES).fill(17);
    ws.receive({
      id: 1,
      payload: { case: "reply", value: { ...meta, data: initial } },
    });
    ws.receive({
      id: 2,
      payload: {
        case: "reply",
        value: { status: 403, size: 2, data: new Uint8Array([8, 1]) },
      },
    });
    await expect(second).resolves.toMatchObject({
      case: "reply",
      value: { status: 403, size: 2, data: new Uint8Array([8, 1]) },
    });
    ws.receive({
      id: 1,
      payload: {
        case: "reply",
        value: {
          ...meta,
          offset: RPC_CHUNK_BYTES,
          data: new Uint8Array([18, 19, 20]),
        },
      },
    });
    const result = await first;
    expect(result).toMatchObject({
      case: "reply",
      value: { ...meta, offset: 0 },
    });
    if (result.case !== "reply") throw new Error("missing reply");
    expect(result.value.data).toEqual(
      Uint8Array.from([...initial, 18, 19, 20]),
    );
  });

  it.each(["offset", "size", "status", "etag", "browser", "mime", "cookie"])(
    "fails closed when assembled reply %s changes",
    async (field) => {
      const value = client();
      const result = call(value, invoke());
      const ws = ready();
      const initial = {
        status: 200,
        size: RPC_CHUNK_BYTES + 3,
        data: new Uint8Array(RPC_CHUNK_BYTES),
      };
      ws.receive({
        id: 1,
        payload: { case: "reply", value: initial },
      });
      ws.receive({
        id: 1,
        payload: {
          case: "reply",
          value: {
            status: 200,
            size: initial.size,
            offset: RPC_CHUNK_BYTES,
            data: new Uint8Array(3),
            [field]:
              field === "offset"
                ? RPC_CHUNK_BYTES - 1
                : field === "size"
                  ? initial.size + 1
                  : field === "status"
                    ? 201
                    : field === "browser"
                      ? true
                      : "changed",
          },
        },
      });
      await expect(result).rejects.toMatchObject({ code: "invalid" });
    },
  );

  it.each(["short", "beyond", "first-offset", "max-size", "call-limit"])(
    "rejects malformed or oversized reply before assembly: %s",
    async (kind) => {
      const result = call(client(), invoke(), {
        maxBytes: kind === "call-limit" ? 2 : RPC_MAX_REPLY_BYTES,
      });
      const ws = ready();
      ws.receive({
        id: 1,
        payload: {
          case: "reply",
          value: {
            status: 200,
            offset: kind === "first-offset" ? 1 : kind === "beyond" ? 4 : 0,
            size: kind === "max-size" ? RPC_MAX_REPLY_BYTES + 1 : 3,
            data: new Uint8Array(kind === "short" ? 2 : 3),
          },
        },
      });
      await expect(result).rejects.toMatchObject({
        code: kind === "call-limit" ? "limited" : "invalid",
      });
    },
  );

  it("bounds aggregate in-progress reply buffers and releases them after cancellation", async () => {
    const value = client();
    const firstController = new AbortController();
    const first = call(value, invoke(), { signal: firstController.signal });
    const second = call(value, invoke());
    const third = call(value, invoke());
    const ws = ready();
    const initial = {
      status: 200,
      size: RPC_MAX_REPLY_BYTES,
      data: new Uint8Array(RPC_CHUNK_BYTES),
    };
    ws.receive({ id: 1, payload: { case: "reply", value: initial } });
    ws.receive({ id: 2, payload: { case: "reply", value: initial } });
    await expect(second).rejects.toMatchObject({ code: "limited" });
    expect(ws.closed).toBe(false);
    firstController.abort();
    await expect(first).rejects.toMatchObject({ code: "cancelled" });
    ws.receive({ id: 3, payload: { case: "reply", value: initial } });
    value.close();
    await expect(third).rejects.toMatchObject({ code: "closed" });
  });

  it("validates invoke sources and argument size before opening a socket", async () => {
    const value = client();
    const malformed = invoke(1);
    if (malformed.case !== "invoke") throw new Error("missing invoke");
    malformed.value.size = 2;
    await expect(call(value, malformed)).rejects.toMatchObject({
      code: "invalid",
    });
    const oversized = invoke();
    if (oversized.case !== "invoke") throw new Error("missing invoke");
    oversized.value.size = RPC_MAX_INPUT_BYTES + 1;
    await expect(call(value, oversized)).rejects.toMatchObject({
      code: "invalid",
    });
    expect(Socket.all).toHaveLength(0);
  });
});

describe("UI log snapshots, changes and reconnect resync", () => {
  it("delivers recent snapshot readiness in order, and resyncs invalidations after reconnect", () => {
    const value = client();
    const order: string[] = [];
    const errors = vi.fn();
    value.subscribe(
      0n,
      (event) => order.push(`event:${String(event.cursor)}`),
      errors,
      {
        recent: true,
        onReady: (snapshot) => order.push(`ready:${String(snapshot.cursor)}`),
        onLost: () => order.push("lost"),
        onChanged: (methods) => order.push(`changed:${methods.join(",")}`),
      },
    );
    const ws = ready();
    expect(ws.frames()[1]?.payload).toMatchObject({
      case: "subscribe",
      value: { after: 0n, recent: true },
    });
    ws.receive({
      id: 1,
      payload: {
        case: "event",
        value: { cursor: 9n, kind: "user", actorId: 5n },
      },
    });
    ws.receive({
      id: 1,
      payload: {
        case: "subscribed",
        value: { through: 12n, ready: { deviceId: 5n, cursor: 12n } },
      },
    });
    const futureMethod = 9999 as RpcMethod;
    ws.receive({
      id: 1,
      payload: { case: "changed", value: { methods: [futureMethod] } },
    });
    ws.receive({
      id: 1,
      payload: {
        case: "changed",
        value: { methods: [RpcMethod.BOTS_LIST, futureMethod] },
      },
    });
    ws.disconnect();
    value.reconnect();
    const next = ready();
    expect(next.frames()[1]?.payload).toMatchObject({
      case: "subscribe",
      value: { after: 12n, recent: true },
    });
    next.receive({
      id: 1,
      payload: {
        case: "subscribed",
        value: { through: 12n, ready: { deviceId: 5n, cursor: 12n } },
      },
    });
    expect(order).toEqual([
      "event:9",
      "ready:12",
      `changed:${String(RpcMethod.BOTS_LIST)}`,
      "lost",
      "ready:12",
      "changed:",
    ]);
    expect(errors).not.toHaveBeenCalled();
  });

  it("reports preauthentication loss and wakes immediately without retaining the old backoff timer", async () => {
    const value = client();
    const lost = vi.fn();
    value.subscribe(0n, vi.fn(), vi.fn(), { onLost: lost });
    socket().disconnect();
    expect(lost).toHaveBeenCalledOnce();
    value.reconnect();
    const next = ready();
    next.receive({
      id: 1,
      payload: { case: "subscribed", value: { through: 0n } },
    });
    await vi.advanceTimersByTimeAsync(2_000);
    expect(Socket.all).toHaveLength(2);
  });

  it("reports constructor failures as offline and allows an explicit online wake", () => {
    vi.stubGlobal("WebSocket", function unavailableSocket() {
      throw new Error("browser refused the connection");
    });
    const value = client();
    const lost = vi.fn();
    value.subscribe(0n, vi.fn(), vi.fn(), { onLost: lost });
    expect(lost).toHaveBeenCalledOnce();
    vi.stubGlobal("WebSocket", Socket);
    value.reconnect();
    const ws = ready();
    expect(ws.frames()[1]?.payload.case).toBe("subscribe");
  });

  it("recovers transient live-subscription errors without silently losing the log", async () => {
    const value = client();
    const errors = vi.fn();
    const lost = vi.fn();
    value.subscribe(0n, vi.fn(), errors, { onLost: lost });
    const ws = ready();
    ws.receive({
      id: 1,
      payload: { case: "subscribed", value: { through: 8n } },
    });
    ws.receive({
      id: 1,
      payload: { case: "error", value: { code: "unavailable" } },
    });
    expect(lost).toHaveBeenCalledOnce();
    expect(errors).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1_000);
    expect(ready().frames()[1]?.payload).toMatchObject({
      case: "subscribe",
      value: { after: 8n },
    });
  });

  it("does not advance a failed snapshot consumer or notify changes after unsubscribe", () => {
    const value = client();
    const errors = vi.fn();
    const changed = vi.fn();
    const unsubscribe = value.subscribe(0n, vi.fn(), errors, {
      onReady: () => {
        throw new Error("snapshot cannot be applied");
      },
      onChanged: changed,
    });
    const ws = ready();
    ws.receive({
      id: 1,
      payload: {
        case: "subscribed",
        value: { through: 3n, ready: { deviceId: 5n, cursor: 3n } },
      },
    });
    expect(errors).toHaveBeenCalledWith("internal");
    unsubscribe();
    ws.receive({
      id: 1,
      payload: { case: "changed", value: { methods: [RpcMethod.BOTS_LIST] } },
    });
    expect(changed).not.toHaveBeenCalled();
  });

  it("rejects invalid readiness identity and invalidations before subscription catch-up", () => {
    const value = client();
    const errors = vi.fn();
    value.subscribe(0n, vi.fn(), errors, { onReady: vi.fn() });
    const ws = ready();
    ws.receive({
      id: 1,
      payload: {
        case: "subscribed",
        value: { through: 0n, ready: { deviceId: 6n } },
      },
    });
    expect(errors).toHaveBeenCalledWith("invalid");
    const other = client();
    const otherErrors = vi.fn();
    other.subscribe(0n, vi.fn(), otherErrors);
    const next = ready();
    next.receive({
      id: 1,
      payload: { case: "changed", value: { methods: [RpcMethod.BOTS_LIST] } },
    });
    expect(otherErrors).toHaveBeenCalledWith("invalid");
  });
});

const vectors = readFileSync(
  new URL("../../../../proto/testdata/rpc-vectors.txt", import.meta.url),
  "utf8",
)
  .split("\n")
  .filter((line) => line !== "" && !line.startsWith("#"))
  .map((line) => {
    const [kind, name, hex] = line.split(" ");
    if (kind === undefined || name === undefined || hex === undefined)
      throw new Error("invalid vector");
    return { kind, name, bytes: Uint8Array.from(Buffer.from(hex, "hex")) };
  });

const fixtureMessages: Record<string, Init> = {
  authenticate: { payload: { case: "authenticate", value: { key: "00ff" } } },
  ready: { payload: { case: "ready", value: { deviceId: 5n } } },
  "ping-default": { payload: { case: "ping", value: {} } },
  "ping-max-nonce": {
    payload: { case: "ping", value: { nonce: 18_446_744_073_709_551_615n } },
  },
  cancel: { id: 7, payload: { case: "cancel", value: {} } },
  "terminal-error": {
    payload: { case: "error", value: { code: "unauthorized" } },
  },
  "call-error": {
    id: 7,
    payload: { case: "error", value: { code: "timeout" } },
  },
  subscribe: {
    id: 1,
    timeoutMs: 180_000,
    payload: { case: "subscribe", value: { after: 300n } },
  },
  "subscribe-from-start": {
    id: 1,
    timeoutMs: 5_000,
    payload: { case: "subscribe", value: {} },
  },
  event: {
    id: 1,
    payload: {
      case: "event",
      value: {
        cursor: 301n,
        kind: "user",
        botId: 1n,
        sessionId: 2n,
        text: "hi ☕",
        actorId: 9n,
      },
    },
  },
  "event-max-cursor": {
    id: 1,
    payload: {
      case: "event",
      value: { cursor: 9_223_372_036_854_775_807n, kind: "user", actorId: 9n },
    },
  },
  subscribed: {
    id: 1,
    payload: { case: "subscribed", value: { through: 302n } },
  },
  "mark-read-chat": {
    id: 2,
    timeoutMs: 5_000,
    payload: { case: "markRead", value: { chat: 7n, cursor: 300n } },
  },
  "mark-read-room": {
    id: 3,
    timeoutMs: 5_000,
    payload: { case: "markRead", value: { room: "room-example", count: 3n } },
  },
  ok: { id: 2, payload: { case: "ok", value: {} } },
  upload: {
    id: 4,
    timeoutMs: 5_000,
    payload: {
      case: "upload",
      value: {
        token: Uint8Array.from({ length: 16 }, (_, index) => index),
        name: "notes.txt",
        kind: "text/plain",
        size: 4,
        textSize: 3,
        truncated: true,
      },
    },
  },
  chunk: {
    id: 4,
    payload: {
      case: "chunk",
      value: { offset: 49_152, data: Uint8Array.from([0, 255, 1, 128]) },
    },
  },
  "credit-zero": { id: 4, payload: { case: "credit", value: {} } },
  "credit-next": {
    id: 4,
    payload: { case: "credit", value: { offset: 49_152 } },
  },
  uploaded: {
    id: 4,
    payload: {
      case: "uploaded",
      value: { id: "0123456789abcdef0123456789abcdef" },
    },
  },
  "list-files": {
    id: 5,
    timeoutMs: 5_000,
    payload: { case: "listFiles", value: { cursor: 300n } },
  },
  files: {
    id: 5,
    payload: {
      case: "files",
      value: {
        files: [
          { name: "notes.txt", kind: "text/plain", size: 4, truncated: true },
          { name: "empty.bin", kind: "application/octet-stream" },
        ],
      },
    },
  },
  download: {
    id: 6,
    timeoutMs: 5_000,
    payload: {
      case: "download",
      value: { cursor: 300n, index: 1, offset: 49_152 },
    },
  },
  data: {
    id: 6,
    payload: {
      case: "data",
      value: {
        offset: 49_152,
        size: 49_156,
        data: Uint8Array.from([0, 255, 1, 128]),
      },
    },
  },
  "subscribe-rooms": {
    id: 1,
    timeoutMs: 5_000,
    payload: { case: "subscribe", value: { recent: true, rooms: true } },
  },
  "subscribe-recent": {
    id: 1,
    timeoutMs: 5_000,
    payload: { case: "subscribe", value: { recent: true } },
  },
  "subscribed-snapshot": {
    id: 1,
    payload: {
      case: "subscribed",
      value: {
        through: 302n,
        ready: { deviceId: 5n, cursor: 302n, chatImages: true },
      },
    },
  },
  invoke: {
    id: 7,
    timeoutMs: 5_000,
    payload: { case: "invoke", value: { method: RpcMethod.BOTS_LIST } },
  },
  "invoke-body": {
    id: 7,
    timeoutMs: 5_000,
    payload: {
      case: "invoke",
      value: {
        method: RpcMethod.BOT_CREATE,
        size: 2,
        data: new Uint8Array([8, 1]),
      },
    },
  },
  "invoke-credited": {
    id: 7,
    timeoutMs: 5_000,
    payload: {
      case: "invoke",
      value: { method: RpcMethod.BOT_IMPORT, size: 49_153 },
    },
  },
  "invoke-notification-test": {
    id: 7,
    timeoutMs: 5_000,
    payload: {
      case: "invoke",
      value: {
        method: RpcMethod.NOTIFICATION_TEST,
        size: 13,
        data: encodeValue('{"web":true}'),
      },
    },
  },
  reply: {
    id: 7,
    payload: {
      case: "reply",
      value: { status: 200, size: 2, data: new Uint8Array([8, 1]) },
    },
  },
  "send-chat": {
    id: 8,
    timeoutMs: 5_000,
    payload: { case: "sendChat", value: { sessionId: 2n, text: "hi" } },
  },
  decide: {
    id: 9,
    timeoutMs: 5_000,
    payload: { case: "decide", value: { approvalId: 3n, approve: true } },
  },
  changed: {
    id: 1,
    payload: {
      case: "changed",
      value: { methods: [RpcMethod.BOTS_LIST, RpcMethod.NODES_LIST] },
    },
  },
  "room-signal": {
    id: 1,
    payload: {
      case: "roomSignal",
      value: { json: '{"kind":"typing","room":"r","author":"a"}' },
    },
  },
  "max-id-offset": {
    id: 4_294_967_295,
    timeoutMs: 180_000,
    payload: {
      case: "download",
      value: {
        cursor: 9_223_372_036_854_775_807n,
        index: 4_294_967_295,
        offset: 4_294_967_295,
      },
    },
  },
};

describe("Rust/TypeScript canonical RPC interoperability", () => {
  it.each(vectors)("$kind $name", ({ kind, name, bytes }) => {
    if (kind !== "valid") {
      expect(decodeRpc(bytes)).toBeNull();
      return;
    }
    const init = fixtureMessages[name];
    if (init === undefined) throw new Error(`missing semantic fixture ${name}`);
    const frame = create(RpcFrameSchema, init);
    expect(decodeRpc(bytes)).toEqual(frame);
    expect(encodeRpc(frame.id, frame.timeoutMs, frame.payload)).toEqual(bytes);
  });
});
