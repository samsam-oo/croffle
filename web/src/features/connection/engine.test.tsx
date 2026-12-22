import { create, fromBinary, toBinary } from "@bufbuild/protobuf";
import { act, render } from "@testing-library/react";
import { StrictMode, useEffect } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  type Envelope,
  EnvelopeSchema,
  ErrorSchema,
  EventSchema,
  ReadySchema,
} from "../../generated/croffle/v1/envelope_pb";
import type { Engine, HistoryPage, TreeChange } from "./types";

import { clearKey, loadKey, saveKey } from "../storage";
import { listDevices, loadTree, revokeDevice } from "./http";
import {
  EngineClient,
  MAX_EVENTS,
  MESSAGES,
  POLL_MS,
  RETRY_BASE_MS,
  type Snapshot,
} from "./client";
import { useEngine } from "./useEngine";

vi.mock("../storage", () => ({
  loadKey: vi.fn(),
  saveKey: vi.fn(),
  clearKey: vi.fn(),
}));

const TOKEN = "cd".repeat(32);
const KEY = "ef".repeat(32);
const OTHER_KEY = "12".repeat(32);
const ORIGIN = window.location.origin;
/** 2026-01-01T00:00:00Z and an hour later, in Unix milliseconds. */
const PAIRED_AT = 1_767_225_600_000;
const CONNECTED_AT = PAIRED_AT + 3_600_000;

/** One `/api/devices` entry: an active browser that paired and connected. */
function deviceRow(id: number, fields: Record<string, unknown> = {}) {
  return {
    id,
    kind: "device",
    paired_at: PAIRED_AT,
    last_ip: "192.0.2.10",
    client: "Firefox on Linux",
    last_connected_at: CONNECTED_AT,
    ...fields,
  };
}

/** The engine's `POST /api/devices/{id}/revoke` reply. */
function revoked(id: number): string {
  return JSON.stringify({ id });
}

type Payload = Envelope["payload"];

/** In-memory WebSocket that records what the client sends. */
class FakeSocket {
  static readonly sockets: FakeSocket[] = [];

  readonly url: string;
  readonly protocols: string | string[] | undefined;
  binaryType = "blob";
  protocol = "";
  closed = false;
  readonly sent: Payload[] = [];
  onopen: (() => void) | null = null;
  onmessage: ((message: { data: unknown }) => void) | null = null;
  onclose: (() => void) | null = null;

  constructor(url: string, protocols?: string | string[]) {
    this.url = url;
    this.protocols = protocols;
    FakeSocket.sockets.push(this);
  }

  send(data: Uint8Array) {
    this.sent.push(fromBinary(EnvelopeSchema, data).payload);
  }

  close() {
    this.closed = true;
  }

  /** The engine accepts the subprotocol. */
  open(protocol = "croffle.v1") {
    this.protocol = protocol;
    this.onopen?.();
  }

  receive(payload: Payload) {
    const bytes = toBinary(EnvelopeSchema, create(EnvelopeSchema, { payload }));
    this.onmessage?.({ data: bytes.slice().buffer });
  }

  raw(data: unknown) {
    this.onmessage?.({ data });
  }

  /** The engine or network ends the connection. */
  end() {
    this.closed = true;
    this.onclose?.();
  }
}

function latest(): FakeSocket {
  const socket = FakeSocket.sockets.at(-1);
  if (socket === undefined) {
    throw new Error("no socket");
  }
  return socket;
}

function event(
  cursor: bigint,
  kind: string,
  fields: {
    sessionId?: bigint;
    botId?: bigint;
    actorId?: bigint;
    text?: string;
  } = {},
): Payload {
  return {
    case: "event",
    value: create(EventSchema, {
      cursor,
      kind,
      botId: 1n,
      sessionId: 1n,
      actorId: 1n,
      ...fields,
    }),
  };
}

function ready(
  deviceId: bigint,
  cursor: bigint,
  chatAccountOverride = false,
): Payload {
  return {
    case: "ready",
    value: create(ReadySchema, { deviceId, cursor, chatAccountOverride }),
  };
}

function failure(code: string): Payload {
  return {
    case: "error",
    value: create(ErrorSchema, { code }),
  };
}

interface Call {
  method: string;
  url: string;
  authorization: string | null;
  body: string | null;
}

type Route = () => { status: number; body: string };

let calls: Call[];
let routes: Map<string, Route>;
const clients: EngineClient[] = [];

function route(method: string, path: string, status: number, body: string) {
  routes.set(`${method} ${path}`, () => ({ status, body }));
}

/** A `/api/chat/tree` chat row: a top-level direct chat of bot 1. */
function chatRow(id: number, fields: Record<string, unknown> = {}) {
  return {
    id,
    bot_id: 1,
    members: [],
    title: "General",
    folder_id: null,
    pinned: false,
    archived: false,
    activity: 0,
    ...fields,
  };
}

function treeReply(chats: unknown[], folders: unknown[] = []): string {
  return JSON.stringify({ folders, chats });
}

const defaults = () => {
  route("POST", "/api/pair", 200, `{"id":2,"key":"${KEY}","kind":"device"}`);
  route("GET", "/api/bots", 200, `[{"id":1,"name":"Croffle","session_id":1}]`);
  route("GET", "/api/chat/tree", 200, treeReply([chatRow(1)]));
  route("GET", "/api/nodes", 200, `[{"id":3,"scopes":0,"online":true}]`);
  route(
    "GET",
    "/api/devices",
    200,
    JSON.stringify([
      deviceRow(2),
      deviceRow(3, { kind: "node", last_ip: "2001:db8::3", client: null }),
    ]),
  );
};

/** Lets pending promises (storage, fetch) settle. */
async function settle() {
  for (let round = 0; round < 5; round += 1) {
    await vi.advanceTimersByTimeAsync(0);
  }
}

function client(): { engine: EngineClient; state: () => Snapshot } {
  const engine = new EngineClient();
  clients.push(engine);
  return { engine, state: () => engine.getSnapshot() };
}

/** A started client paired with KEY, online after replaying `replay`. */
async function online(replay: Payload[] = []) {
  vi.mocked(loadKey).mockResolvedValue(KEY);
  const result = client();
  result.engine.start();
  await settle();
  const socket = latest();
  socket.open();
  for (const payload of replay) {
    socket.receive(payload);
  }
  socket.receive(ready(2n, 0n));
  await settle();
  return { ...result, socket };
}

beforeEach(() => {
  vi.clearAllMocks();
  vi.useFakeTimers();
  FakeSocket.sockets.length = 0;
  calls = [];
  routes = new Map();
  defaults();
  vi.mocked(loadKey).mockResolvedValue(null);
  vi.mocked(saveKey).mockResolvedValue();
  vi.mocked(clearKey).mockResolvedValue();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.stubGlobal(
    "fetch",
    vi.fn((url: string, init: RequestInit) => {
      const method = init.method ?? "GET";
      const headers = new Headers(init.headers);
      calls.push({
        method,
        url,
        authorization: headers.get("Authorization"),
        body: typeof init.body === "string" ? init.body : null,
      });
      const handler = routes.get(`${method} ${url}`);
      const { status, body } = handler?.() ?? {
        status: 404,
        body: `{"error":"invalid"}`,
      };
      return Promise.resolve(
        new Response(body, {
          status,
          headers: { "Content-Type": "application/json" },
        }),
      );
    }),
  );
});

afterEach(() => {
  for (const engine of clients.splice(0)) {
    engine.stop();
  }
  vi.useRealTimers();
});

describe("pairing and authentication", () => {
  it("pairs, stores the key, and authenticates the socket in the first frame", async () => {
    const { engine, state } = client();
    engine.start();
    expect(state().status).toBe("connecting");
    await settle();
    expect(state().status).toBe("unpaired");

    engine.pair(`${ORIGIN}/#pair=${TOKEN}`);
    expect(state().status).toBe("pairing");
    await settle();

    expect(calls[0]).toEqual({
      method: "POST",
      url: "/api/pair",
      authorization: null,
      body: JSON.stringify({ token: TOKEN, kind: "device" }),
    });
    expect(saveKey).toHaveBeenCalledWith(KEY);
    expect(state()).toMatchObject({ status: "connecting", key: KEY });

    const socket = latest();
    expect(socket.url).toBe(`ws://${window.location.host}/ws`);
    expect(socket.protocols).toBe("croffle.v1");
    expect(socket.binaryType).toBe("arraybuffer");
    socket.open();
    expect(socket.sent).toHaveLength(1);
    expect(socket.sent[0]).toMatchObject({
      case: "authenticate",
      value: { key: KEY, cursor: 0n },
    });

    socket.receive(event(1n, "bot"));
    expect(state().events).toEqual([]);
    socket.receive(ready(2n, 1n));
    await settle();
    expect(state()).toMatchObject({
      status: "online",
      error: null,
      deviceId: 2n,
      bots: [{ id: 1, name: "Croffle", sessionId: 1n }],
      nodes: [{ id: 3, scopes: 0, online: true }],
      devices: [
        deviceRow(2),
        deviceRow(3, { kind: "node", last_ip: "2001:db8::3", client: null }),
      ],
    });
    expect(state().events.map((item) => item.cursor)).toEqual([1n]);
  });

  it("never puts the key or token in a URL", async () => {
    const { engine } = client();
    engine.start();
    await settle();
    engine.pair(TOKEN);
    await settle();
    latest().open();
    latest().receive(ready(2n, 0n));
    await settle();
    engine.createBot("Helper", vi.fn());
    engine.grant(3, 1);
    engine.revoke(3);
    await settle();

    const urls = [...calls.map((call) => call.url), latest().url];
    expect(urls.length).toBeGreaterThan(5);
    for (const url of urls) {
      expect(url).not.toContain(KEY);
      expect(url).not.toContain(TOKEN);
      expect(url).not.toContain("?");
    }
    for (const call of calls.filter((item) => item.url !== "/api/pair")) {
      expect(call.authorization).toBe(`Bearer ${KEY}`);
    }
  });

  it("redeems a token only once while pairing is in flight", async () => {
    const { engine } = client();
    engine.start();
    await settle();
    engine.pair(TOKEN);
    engine.pair(TOKEN);
    engine.pair(`${ORIGIN}/#pair=${TOKEN}`);
    await settle();
    expect(calls.filter((call) => call.url === "/api/pair")).toHaveLength(1);
  });

  it("refuses other-origin links without a request", async () => {
    const { engine, state } = client();
    engine.start();
    await settle();
    engine.pair(`https://engine.example.com/#pair=${TOKEN}`);
    await settle();
    expect(calls).toEqual([]);
    expect(state().status).toBe("unpaired");
    expect(state().error).not.toBeNull();
  });

  it("reports a used, expired, or wrong-kind token and stays unpaired", async () => {
    route("POST", "/api/pair", 401, `{"error":"unauthorized"}`);
    const { engine, state } = client();
    engine.start();
    await settle();
    engine.pair(TOKEN);
    await settle();
    expect(state()).toMatchObject({
      status: "unpaired",
      error: MESSAGES.badToken,
    });
    expect(saveKey).not.toHaveBeenCalled();
    expect(FakeSocket.sockets).toHaveLength(0);
  });

  it("does not keep a key the engine reports for another kind", async () => {
    route("POST", "/api/pair", 200, `{"id":4,"key":"${KEY}","kind":"node"}`);
    const { engine, state } = client();
    engine.start();
    await settle();
    engine.pair(TOKEN);
    await settle();
    expect(state()).toMatchObject({ status: "unpaired", key: "" });
    expect(state().error).toBe(MESSAGES.invalid);
    expect(saveKey).not.toHaveBeenCalled();
  });

  it("fails closed and undoes the pairing when the key cannot be stored", async () => {
    vi.mocked(saveKey).mockRejectedValue(new Error("keychain"));
    route("POST", "/api/devices/2/revoke", 200, revoked(2));
    const { engine, state } = client();
    engine.start();
    await settle();
    engine.pair(TOKEN);
    await settle();
    expect(state()).toMatchObject({
      status: "unpaired",
      key: "",
      error: MESSAGES.saveFailed,
    });
    expect(calls.at(-1)).toEqual({
      method: "POST",
      url: "/api/devices/2/revoke",
      authorization: `Bearer ${KEY}`,
      body: "{}",
    });
    expect(FakeSocket.sockets).toHaveLength(0);
  });

  it("says how to find the pairing it could not undo, without its number", async () => {
    vi.mocked(saveKey).mockRejectedValue(new Error("keychain"));
    route("POST", "/api/devices/2/revoke", 503, `{"error":"unavailable"}`);
    const { engine, state } = client();
    engine.start();
    await settle();
    engine.pair(TOKEN);
    await settle();
    expect(state()).toMatchObject({
      status: "unpaired",
      key: "",
      error: MESSAGES.stranded,
    });
    expect(state().error).toContain("Settings → Devices");
    expect(state().error).not.toMatch(/\d/);
    expect(state().error).not.toContain(KEY);
  });

  it("keeps the existing pairing when a new key cannot be stored", async () => {
    route(
      "POST",
      "/api/pair",
      200,
      `{"id":5,"key":"${OTHER_KEY}","kind":"device"}`,
    );
    route("POST", "/api/devices/5/revoke", 200, revoked(5));
    const { engine, state, socket } = await online([event(1n, "user")]);
    vi.mocked(saveKey).mockRejectedValue(new Error("keychain"));
    engine.pair(TOKEN);
    await settle();
    expect(calls.at(-1)).toMatchObject({
      url: "/api/devices/5/revoke",
      authorization: `Bearer ${OTHER_KEY}`,
    });
    expect(clearKey).not.toHaveBeenCalled();
    expect(socket.closed).toBe(false);
    expect(state()).toMatchObject({
      status: "online",
      key: KEY,
      error: MESSAGES.saveFailed,
    });
    expect(state().events).toHaveLength(1);
  });

  it("undoes a pairing that completes after disconnect", async () => {
    route("POST", "/api/devices/2/revoke", 200, revoked(2));
    const { engine, state } = client();
    engine.start();
    await settle();
    engine.pair(TOKEN);
    engine.disconnect();
    await settle();
    expect(saveKey).not.toHaveBeenCalled();
    expect(calls.map((call) => call.url)).toEqual([
      "/api/pair",
      "/api/devices/2/revoke",
    ]);
    expect(state()).toMatchObject({ status: "unpaired", key: "", error: null });
    expect(FakeSocket.sockets).toHaveLength(0);
  });

  it("refuses to pair without a supported key store and keeps the token unused", async () => {
    vi.mocked(loadKey).mockRejectedValue(
      new Error("The system keychain is unavailable.", {
        cause: "unsupported",
      }),
    );
    const { engine, state } = client();
    engine.start();
    await settle();
    expect(state()).toMatchObject({
      status: "unpaired",
      error: MESSAGES.storeUnsupported,
    });
    engine.pair(`${ORIGIN}/#pair=${TOKEN}`);
    await settle();
    expect(calls).toEqual([]);
    expect(saveKey).not.toHaveBeenCalled();
    expect(state()).toMatchObject({
      status: "unpaired",
      error: MESSAGES.storeUnsupported,
    });
  });

  it("refuses to pair while the key store cannot be read", async () => {
    vi.mocked(loadKey).mockRejectedValue(new Error("corrupt"));
    const { engine, state } = client();
    engine.start();
    await settle();
    expect(state()).toMatchObject({
      status: "unpaired",
      error: MESSAGES.storeFailed,
    });
    engine.pair(TOKEN);
    await settle();
    expect(loadKey).toHaveBeenCalledTimes(2);
    expect(calls).toEqual([]);
    expect(state().error).toBe(MESSAGES.storeFailed);
  });

  it("keeps a pairing found when the key store recovers", async () => {
    vi.mocked(loadKey)
      .mockRejectedValueOnce(new Error("locked"))
      .mockResolvedValueOnce(OTHER_KEY);
    const { engine, state } = client();
    engine.start();
    await settle();
    engine.pair(TOKEN);
    await settle();
    expect(calls.some((call) => call.url === "/api/pair")).toBe(false);
    expect(state()).toMatchObject({
      status: "connecting",
      key: OTHER_KEY,
      error: null,
    });
  });

  it("connects with a stored key and forgets it on disconnect", async () => {
    const { engine, state, socket } = await online([event(1n, "user")]);
    expect(calls.some((call) => call.url === "/api/pair")).toBe(false);
    expect(state().status).toBe("online");

    engine.disconnect();
    expect(clearKey).toHaveBeenCalledOnce();
    expect(socket.closed).toBe(true);
    expect(state()).toMatchObject({
      status: "unpaired",
      key: "",
      events: [],
      bots: [],
      deviceId: 0n,
    });
    await vi.advanceTimersByTimeAsync(RETRY_BASE_MS * 4);
    expect(FakeSocket.sockets).toHaveLength(1);
  });

  it("clears the key and events when the engine refuses the device", async () => {
    const { state, socket } = await online([event(1n, "user")]);
    socket.receive(failure("unauthorized"));
    socket.end();
    expect(clearKey).toHaveBeenCalledOnce();
    expect(state()).toMatchObject({
      status: "unpaired",
      key: "",
      events: [],
      error: MESSAGES.unauthorized,
    });
    await vi.advanceTimersByTimeAsync(RETRY_BASE_MS * 4);
    expect(FakeSocket.sockets).toHaveLength(1);
  });

  it("clears the key when an API request is unauthorized", async () => {
    route("GET", "/api/devices", 401, `{"error":"unauthorized"}`);
    const { state } = await online();
    expect(clearKey).toHaveBeenCalledOnce();
    expect(state()).toMatchObject({
      status: "unpaired",
      error: MESSAGES.unauthorized,
    });
  });

  it("forgets the key after revoking this device", async () => {
    route("POST", "/api/devices/2/revoke", 200, revoked(2));
    const { engine, state } = await online();
    engine.revoke(2);
    await settle();
    expect(calls.at(-1)).toMatchObject({
      method: "POST",
      url: "/api/devices/2/revoke",
      body: "{}",
    });
    expect(clearKey).toHaveBeenCalledOnce();
    expect(state().status).toBe("unpaired");
  });
});

describe("event stream", () => {
  it("resumes after the last cursor with backoff and skips replayed events", async () => {
    const { state, socket } = await online([
      event(1n, "user"),
      event(2n, "assistant"),
    ]);
    socket.end();
    expect(state()).toMatchObject({
      status: "offline",
      error: MESSAGES.unreachable,
    });

    await vi.advanceTimersByTimeAsync(RETRY_BASE_MS - 1);
    expect(FakeSocket.sockets).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(1);
    const second = latest();
    second.end();
    await vi.advanceTimersByTimeAsync(RETRY_BASE_MS * 2 - 1);
    expect(FakeSocket.sockets).toHaveLength(2);
    await vi.advanceTimersByTimeAsync(1);

    const third = latest();
    third.open();
    expect(third.sent[0]).toMatchObject({
      case: "authenticate",
      value: { key: KEY, cursor: 2n },
    });
    third.receive(event(2n, "assistant"));
    third.receive(event(3n, "user", { actorId: 5n }));
    third.receive(ready(2n, 3n));
    await settle();
    expect(state().status).toBe("online");
    expect(state().error).toBeNull();
    expect(state().events.map((item) => item.cursor)).toEqual([1n, 2n, 3n]);
  });

  it("keeps log order and ignores repeated or older cursors", async () => {
    const { state, socket } = await online();
    socket.receive(event(4n, "user"));
    socket.receive(event(4n, "user"));
    socket.receive(event(3n, "user"));
    socket.receive(event(9n, "assistant"));
    expect(state().events.map((item) => item.cursor)).toEqual([4n, 9n]);
  });

  it("publishes reply pieces live and drops them once the full reply is stored", async () => {
    const { engine, state, socket } = await online([
      // A stopped turn keeps its pieces: they are all that was said.
      event(1n, "ai_started"),
      event(2n, "ai_delta", { text: "cut " }),
      event(3n, "ai_cancelled"),
    ]);
    expect(engine.send(1n, "hello")).toBe(true);
    expect(socket.sent.at(-1)).toMatchObject({
      case: "sendChat",
      value: { sessionId: 1n, text: "hello" },
    });

    socket.receive(event(4n, "user", { actorId: 2n, text: "hello" }));
    socket.receive(event(5n, "ai_started", { actorId: 2n }));
    socket.receive(event(6n, "ai_delta", { text: "Good " }));
    socket.receive(event(7n, "ai_delta", { sessionId: 9n, text: "other" }));
    socket.receive(event(8n, "ai_delta", { text: "morning" }));
    expect(state().events.map((item) => item.cursor)).toEqual([
      1n,
      2n,
      3n,
      4n,
      5n,
      6n,
      7n,
      8n,
    ]);

    socket.receive(event(9n, "assistant_part", { text: "Good " }));
    socket.receive(event(10n, "assistant", { text: "morning" }));
    expect(
      state().events.map((item) => [item.kind, item.sessionId, item.text]),
    ).toEqual([
      ["ai_started", 1n, ""],
      ["ai_delta", 1n, "cut "],
      ["ai_cancelled", 1n, ""],
      ["user", 1n, "hello"],
      ["ai_started", 1n, ""],
      ["ai_delta", 9n, "other"],
      ["assistant_part", 1n, "Good "],
      ["assistant", 1n, "morning"],
    ]);
  });

  it("keeps where a completed reply breaks around tool calls", async () => {
    const { state, socket } = await online([]);
    // An engine that marks breaks itself: its marks stay, its pieces go.
    socket.receive(event(1n, "ai_started"));
    socket.receive(event(2n, "ai_delta", { text: "Hi" }));
    socket.receive(event(3n, "ai_boundary", { text: "8" }));
    expect(state().events.at(-1)?.kind).toBe("ai_boundary");
    socket.receive(event(4n, "ai_tool", { text: "/schedule now" }));
    socket.receive(event(5n, "ai_delta", { text: " there" }));
    socket.receive(event(6n, "assistant", { text: "Hi there" }));
    // A legacy turn: the mark comes from its pieces.
    socket.receive(event(7n, "ai_started"));
    socket.receive(event(8n, "ai_delta", { text: "Sure." }));
    socket.receive(event(9n, "ai_delta", { sessionId: 2n, text: "other" }));
    socket.receive(event(10n, "ai_tool", { text: "/schedule list" }));
    socket.receive(event(11n, "result", { text: "none" }));
    socket.receive(event(12n, "ai_delta", { text: " Done" }));
    socket.receive(event(13n, "assistant", { text: "Sure. Done" }));
    expect(
      state().events.map((item) => [item.cursor, item.kind, item.text]),
    ).toEqual([
      [1n, "ai_started", ""],
      [3n, "ai_boundary", "8"],
      [4n, "ai_tool", "/schedule now"],
      [6n, "assistant", "Hi there"],
      [7n, "ai_started", ""],
      [8n, "ai_boundary", "5"],
      [9n, "ai_delta", "other"],
      [10n, "ai_tool", "/schedule list"],
      [11n, "result", "none"],
      [13n, "assistant", "Sure. Done"],
    ]);
  });

  it("sends a model override with its message only and refuses invalid ones", async () => {
    const { engine, socket } = await online();
    expect(engine.send(1n, "hi", { provider: "claude", model: "sonnet" })).toBe(
      true,
    );
    expect(socket.sent.at(-1)).toMatchObject({
      case: "sendChat",
      value: {
        sessionId: 1n,
        text: "hi",
        modelOverride: { provider: "claude", model: "sonnet" },
      },
    });
    // Auto is an explicit empty model, not an absent override.
    expect(engine.send(1n, "hi", { provider: "codex", model: "" })).toBe(true);
    expect(socket.sent.at(-1)).toMatchObject({
      value: { modelOverride: { provider: "codex", model: "" } },
    });
    expect(engine.send(1n, "hi")).toBe(true);
    const plain = socket.sent.at(-1);
    expect(plain?.case === "sendChat" && plain.value.modelOverride).toBe(
      undefined,
    );

    const sent = socket.sent.length;
    expect(engine.send(1n, "hi", { provider: "claude", model: "a b" })).toBe(
      false,
    );
    expect(
      engine.send(1n, "hi", { provider: "claude", model: "m".repeat(97) }),
    ).toBe(false);
    expect(socket.sent).toHaveLength(sent);
  });

  it("pins an account only while the engine's Ready announces support", async () => {
    const { engine, socket } = await online();
    const pinned = {
      provider: "codex",
      model: "gpt-5.5",
      effort: "high",
      accountId: 12,
    } as const;
    const reconnect = async (support: boolean) => {
      latest().end();
      await vi.advanceTimersByTimeAsync(RETRY_BASE_MS);
      latest().open();
      latest().receive(ready(2n, 0n, support));
      await settle();
      return latest();
    };

    // An engine from before account pins would answer from another account.
    let sent = socket.sent.length;
    expect(engine.send(1n, "hi", pinned)).toBe(false);
    expect(socket.sent).toHaveLength(sent);
    expect(engine.send(1n, "hi", { provider: "codex", model: "" })).toBe(true);

    const current = await reconnect(true);
    expect(engine.send(1n, "hi", pinned)).toBe(true);
    expect(current.sent.at(-1)).toMatchObject({
      case: "sendChat",
      value: {
        modelOverride: {
          provider: "codex",
          model: "gpt-5.5",
          effort: "high",
          accountId: 12n,
        },
      },
    });
    // A pin is still checked like any override.
    sent = current.sent.length;
    expect(engine.send(1n, "hi", { ...pinned, accountId: 0 })).toBe(false);
    expect(engine.send(1n, "hi", { ...pinned, accountId: 2 ** 53 })).toBe(
      false,
    );
    expect(current.sent).toHaveLength(sent);

    // Reconnecting to an older engine drops the support again.
    const old = await reconnect(false);
    sent = old.sent.length;
    expect(engine.send(1n, "hi", pinned)).toBe(false);
    expect(engine.send(1n, "hi", { provider: "claude", model: "opus" })).toBe(
      true,
    );
    expect(old.sent).toHaveLength(sent + 1);
  });

  it("keeps an open turn whole past the event cap and drops ended turns whole", async () => {
    const users = (from: bigint, count: number) =>
      Array.from({ length: count }, (_, index) =>
        event(from + BigInt(index), "user", { sessionId: 3n }),
      );
    const { state, socket } = await online([
      // An ended turn in session 1, then an open one in session 2.
      event(1n, "ai_started"),
      event(2n, "assistant_part", { text: "first " }),
      event(3n, "assistant", { text: "half" }),
      event(4n, "ai_started", { sessionId: 2n }),
      event(5n, "ai_delta", { sessionId: 2n, text: "Hel" }),
      ...users(6n, MAX_EVENTS - 5),
    ]);
    expect(state().events).toHaveLength(MAX_EVENTS);
    const cursors = () => state().events.map((item) => item.cursor);

    // One over the cap: the ended turn goes with all of its reply.
    const next = BigInt(MAX_EVENTS) + 1n;
    socket.receive(event(next, "user", { sessionId: 3n }));
    expect(cursors().slice(0, 3)).toEqual([4n, 5n, 6n]);
    expect(state().events).toHaveLength(MAX_EVENTS - 2);

    // A full cap later the open turn is still there, start and pieces.
    for (const payload of users(next + 1n, MAX_EVENTS)) {
      socket.receive(payload);
    }
    socket.receive(
      event(next + BigInt(MAX_EVENTS) + 1n, "ai_delta", {
        sessionId: 2n,
        text: "lo",
      }),
    );
    const open = state().events.filter((item) => item.sessionId === 2n);
    expect(open.map((item) => [item.kind, item.text])).toEqual([
      ["ai_started", ""],
      ["ai_delta", "Hel"],
      ["ai_delta", "lo"],
    ]);
    expect(state().events).toHaveLength(MAX_EVENTS);

    // Once ended, the turn ages out like any other, still whole.
    const end = next + BigInt(MAX_EVENTS) + 2n;
    socket.receive(event(end, "ai_cancelled", { sessionId: 2n }));
    socket.receive(event(end + 1n, "user", { sessionId: 3n }));
    expect(state().events.some((item) => item.sessionId === 2n)).toBe(false);
    expect(state().events.length).toBeLessThanOrEqual(MAX_EVENTS);
  });

  it("keeps each bot's reply in a group apart when one ends while others stream", async () => {
    const users = (from: bigint, count: number) =>
      Array.from({ length: count }, (_, index) =>
        event(from + BigInt(index), "user", { sessionId: 3n }),
      );
    // Bots 1 and 2 answer one message in session 1 at once.
    const { state, socket } = await online([
      event(1n, "user", { text: "@all hi" }),
      event(2n, "ai_started"),
      event(3n, "ai_started", { botId: 2n }),
      event(4n, "ai_delta", { botId: 2n, text: "Hel" }),
      event(5n, "ai_delta", { text: "Hi" }),
    ]);
    // Bot 1 ends: only its own pieces go.
    socket.receive(event(6n, "assistant", { text: "Hi" }));
    socket.receive(event(7n, "ai_delta", { botId: 2n, text: "lo" }));
    const rows = () =>
      state().events.map((item) => [item.cursor, item.kind, item.botId]);
    expect(rows()).toEqual([
      [1n, "user", 1n],
      [2n, "ai_started", 1n],
      [3n, "ai_started", 2n],
      [4n, "ai_delta", 2n],
      [6n, "assistant", 1n],
      [7n, "ai_delta", 2n],
    ]);

    // Past the cap, bot 1's ended turn ages out whole while bot 2's open
    // turn keeps its start and every piece, even when bot 1 starts again.
    for (const payload of users(8n, MAX_EVENTS)) {
      socket.receive(payload);
    }
    const next = BigInt(MAX_EVENTS) + 8n;
    socket.receive(event(next, "ai_started"));
    socket.receive(event(next + 1n, "ai_delta", { botId: 2n, text: "!" }));
    const group = () =>
      state()
        .events.filter((item) => item.sessionId === 1n)
        .map((item) => [item.kind, item.botId, item.text]);
    expect(group()).toEqual([
      ["ai_started", 2n, ""],
      ["ai_delta", 2n, "Hel"],
      ["ai_delta", 2n, "lo"],
      ["ai_started", 1n, ""],
      ["ai_delta", 2n, "!"],
    ]);
    expect(state().events).toHaveLength(MAX_EVENTS);

    // Bot 2 ends with its full text; bot 1's new turn is left as it is.
    socket.receive(event(next + 2n, "ai_delta", { text: "Again" }));
    socket.receive(
      event(next + 3n, "assistant", { botId: 2n, text: "Hello!" }),
    );
    expect(group()).toEqual([
      ["ai_started", 2n, ""],
      ["ai_started", 1n, ""],
      ["ai_delta", 1n, "Again"],
      ["assistant", 2n, "Hello!"],
    ]);
  });

  it("refreshes bots when a bot is created on any device", async () => {
    route(
      "GET",
      "/api/bots",
      200,
      `[{"id":1,"name":"A","session_id":1},{"id":2,"name":"B","session_id":9007199254740993}]`,
    );
    const { state, socket } = await online();
    const before = calls.filter((call) => call.url === "/api/bots").length;
    socket.receive(event(1n, "bot", { actorId: 8n }));
    await settle();
    expect(calls.filter((call) => call.url === "/api/bots")).toHaveLength(
      before + 1,
    );
    expect(state().bots[1]).toEqual({
      id: 2,
      name: "B",
      sessionId: 9007199254740993n,
    });
  });

  it("replays from the start when the engine has a shorter log", async () => {
    const { state, socket } = await online([
      event(1n, "user"),
      event(2n, "user"),
    ]);
    socket.end();
    await vi.advanceTimersByTimeAsync(RETRY_BASE_MS);
    const stale = latest();
    stale.open();
    stale.receive(failure("conflict"));
    stale.end();
    expect(state().events).toEqual([]);
    const fresh = latest();
    expect(fresh).not.toBe(stale);
    fresh.open();
    expect(fresh.sent[0]).toMatchObject({ value: { cursor: 0n } });
  });

  it("drops text, malformed, and oversized frames and reconnects", async () => {
    for (const bad of [
      "text",
      new Uint8Array([0xff]).buffer,
      new ArrayBuffer(65537),
    ]) {
      FakeSocket.sockets.length = 0;
      const { engine, state, socket } = await online();
      socket.raw(bad);
      expect(socket.closed).toBe(true);
      expect(state().status).toBe("offline");
      await vi.advanceTimersByTimeAsync(RETRY_BASE_MS);
      expect(FakeSocket.sockets).toHaveLength(2);
      engine.stop();
    }
  });

  it("refuses a socket without the croffle subprotocol", async () => {
    vi.mocked(loadKey).mockResolvedValue(KEY);
    const { engine, state } = client();
    engine.start();
    await settle();
    latest().open("");
    expect(latest().sent).toEqual([]);
    expect(latest().closed).toBe(true);
    expect(state().status).toBe("offline");
  });

  it("does not send while offline and reports decisions it cannot send", async () => {
    const { engine, state, socket } = await online();
    socket.end();
    expect(engine.send(1n, "hello")).toBe(false);
    engine.decide(5n, true);
    expect(state().error).toBe(MESSAGES.notConnected);
    expect(socket.sent).toHaveLength(1);
  });

  it("sends decisions and shows refusals without changing events", async () => {
    const { engine, state, socket } = await online([
      event(1n, "approval_requested"),
    ]);
    engine.decide(1n, false);
    expect(socket.sent.at(-1)).toMatchObject({
      case: "decide",
      value: { approvalId: 1n, approve: false },
    });
    socket.receive(failure("conflict"));
    expect(state().error).toBe(MESSAGES.conflict);
    expect(state().events).toHaveLength(1);
    expect(state().status).toBe("online");
  });
});

describe("api actions", () => {
  it("applies a grant from the engine's answer, not optimistically", async () => {
    route(
      "POST",
      "/api/nodes/3/scopes",
      200,
      `{"id":3,"scopes":5,"online":true}`,
    );
    const { engine, state } = await online();
    engine.grant(3, 5);
    expect(state().nodes).toEqual([{ id: 3, scopes: 0, online: true }]);
    await settle();
    expect(calls.at(-1)).toMatchObject({ body: `{"scopes":5}` });
    expect(state().nodes).toEqual([{ id: 3, scopes: 5, online: true }]);
  });

  it("grants Browser and keeps what the node offers apart from the grant", async () => {
    route(
      "POST",
      "/api/nodes/3/scopes",
      200,
      `{"id":3,"scopes":15,"effective":8,"online":true}`,
    );
    const { engine, state } = await online();
    engine.grant(3, 16);
    engine.grant(3, 15);
    await settle();
    expect(calls.at(-1)).toMatchObject({ body: `{"scopes":15}` });
    expect(state().nodes).toEqual([
      { id: 3, scopes: 15, effective: 8, online: true },
    ]);
  });

  it("shows a node's host name and saves or clears the user's name", async () => {
    route(
      "GET",
      "/api/nodes",
      200,
      `[{"id":3,"scopes":0,"online":true,"name":null,"hostname":"studio.local"}]`,
    );
    const { engine, state } = await online();
    const unnamed = {
      id: 3,
      scopes: 0,
      online: true,
      hostname: "studio.local",
    };
    expect(state().nodes).toEqual([unnamed]);

    const named = { ...unnamed, name: "Living room" };
    route("POST", "/api/nodes/3/name", 200, JSON.stringify(named));
    route(
      "GET",
      "/api/devices",
      200,
      JSON.stringify([deviceRow(3, { kind: "node", name: "Living room" })]),
    );
    const sent = () => calls.filter((call) => call.method === "POST");
    await expect(engine.renameNode(3, "  Living room ")).resolves.toBe(true);
    await settle();
    expect(sent().at(-1)).toMatchObject({ body: `{"name":"Living room"}` });
    expect(state().nodes).toEqual([named]);
    expect(state().devices[0]?.name).toBe("Living room");

    route(
      "POST",
      "/api/nodes/3/name",
      200,
      JSON.stringify({ ...unnamed, name: null }),
    );
    await expect(engine.renameNode(3, null)).resolves.toBe(true);
    expect(sent().at(-1)).toMatchObject({ body: `{"name":null}` });
    expect(state().nodes).toEqual([unnamed]);

    const before = sent().length;
    for (const bad of ["  ", "a\nb", "x".repeat(65), "😀".repeat(65)]) {
      await expect(engine.renameNode(3, bad)).resolves.toBe(false);
    }
    expect(sent()).toHaveLength(before);
    expect(state().error).toBe(MESSAGES.nodeName);

    // The limit counts characters, not UTF-16 units.
    const longest = "😀".repeat(64);
    await expect(engine.renameNode(3, longest)).resolves.toBe(true);
    expect(sent().at(-1)).toMatchObject({ body: `{"name":"${longest}"}` });
  });

  it("renames a node in both lists at once, before the devices reload", async () => {
    route(
      "POST",
      "/api/nodes/3/name",
      200,
      `{"id":3,"scopes":0,"online":true,"name":"Attic"}`,
    );
    const { engine, state } = await online();
    const names = () => [
      state().nodes[0]?.name,
      state().devices.find((device) => device.id === 3)?.name,
    ];
    const respond = vi.mocked(fetch).getMockImplementation();
    if (respond === undefined) {
      throw new Error("fetch is not mocked");
    }
    vi.mocked(fetch).mockImplementation((input, init) =>
      input === "/api/devices"
        ? new Promise<Response>(() => undefined)
        : respond(input, init),
    );
    await expect(engine.renameNode(3, "Attic")).resolves.toBe(true);
    expect(names()).toEqual(["Attic", "Attic"]);

    route(
      "POST",
      "/api/nodes/3/name",
      200,
      `{"id":3,"scopes":0,"online":true,"name":null}`,
    );
    await expect(engine.renameNode(3, null)).resolves.toBe(true);
    expect(names()).toEqual([undefined, undefined]);
  });

  it("puts a failed rename in the error only when it is not shown elsewhere", async () => {
    route("POST", "/api/nodes/3/name", 503, `{"error":"unavailable"}`);
    const { engine, state } = await online();
    const showFailure = vi.fn<(message: string) => boolean>(() => true);
    await expect(engine.renameNode(3, "Attic", showFailure)).resolves.toBe(
      false,
    );
    expect(showFailure).toHaveBeenCalledExactlyOnceWith(MESSAGES.unavailable);
    expect(state().error).toBeNull();

    showFailure.mockReturnValueOnce(false);
    await expect(engine.renameNode(3, "Attic", showFailure)).resolves.toBe(
      false,
    );
    expect(state().error).toBe(MESSAGES.unavailable);
  });

  it("creates a bot, reloads the roster, and tells its exact session", async () => {
    route("POST", "/api/bots", 201, `{"session_id":9007199254740993}`);
    const { engine } = await online();
    const before = calls.length;
    const onCreated = vi.fn<(sessionId: bigint) => void>();
    engine.createBot("  Helper ", onCreated);
    expect(onCreated).not.toHaveBeenCalled();
    await settle();
    expect(onCreated).toHaveBeenCalledExactlyOnceWith(9007199254740993n);
    expect(
      calls.slice(before).map((call) => [call.method, call.url, call.body]),
    ).toEqual([
      ["POST", "/api/bots", `{"name":"Helper"}`],
      ["GET", "/api/bots", null],
      ["GET", "/api/chat/tree", null],
    ]);
  });

  it.each([
    ["refused", 503, `{"error":"unavailable"}`, MESSAGES.unavailable],
    ["answered without a session", 201, `{"session_id":0}`, MESSAGES.invalid],
  ])(
    "tells no session when creating a bot is %s",
    async (_case, status, body, message) => {
      route("POST", "/api/bots", status, body);
      const { engine, state } = await online();
      const onCreated = vi.fn<(sessionId: bigint) => void>();
      engine.createBot("Helper", onCreated);
      await settle();
      expect(onCreated).not.toHaveBeenCalled();
      expect(state().error).toBe(message);
    },
  );

  it("tells no session of a bot created while this device was unpaired", async () => {
    route("POST", "/api/bots", 201, `{"session_id":2}`);
    const { engine } = await online();
    const onCreated = vi.fn<(sessionId: bigint) => void>();
    engine.createBot("Helper", onCreated);
    engine.disconnect();
    await settle();
    expect(calls.some((call) => call.method === "POST")).toBe(true);
    expect(onCreated).not.toHaveBeenCalled();
  });

  it("reports failed actions and keeps the previous state", async () => {
    route("POST", "/api/nodes/3/scopes", 403, `{"error":"forbidden"}`);
    const { engine, state } = await online();
    engine.grant(3, 1);
    await settle();
    expect(state().error).toBe(MESSAGES.forbidden);
    expect(state().nodes).toEqual([{ id: 3, scopes: 0, online: true }]);
  });

  it("stops a turn with exact IDs and treats an ended turn as stopped", async () => {
    route("POST", "/api/ai/cancel", 200, `{"ok":true}`);
    const { engine, state } = await online();
    await expect(engine.cancel(9007199254740993n, 5n)).resolves.toBe(true);
    expect(calls.at(-1)).toEqual({
      method: "POST",
      url: "/api/ai/cancel",
      authorization: `Bearer ${KEY}`,
      body: `{"session_id":9007199254740993,"turn":5}`,
    });

    route("POST", "/api/ai/cancel", 409, `{"error":"conflict"}`);
    await expect(engine.cancel(1n, 5n)).resolves.toBe(true);
    expect(state().error).toBeNull();

    route("POST", "/api/ai/cancel", 503, `{"error":"unavailable"}`);
    await expect(engine.cancel(1n, 6n)).resolves.toBe(false);
    expect(state().error).toBe(MESSAGES.unavailable);

    const before = calls.length;
    await expect(engine.cancel(1n, 0n)).resolves.toBe(false);
    expect(calls).toHaveLength(before);
  });

  it("tells of unanswered reads while online until they succeed, and keeps what it has", async () => {
    const { state, socket } = await online();
    const respond = vi.mocked(fetch).getMockImplementation();
    if (respond === undefined) {
      throw new Error("fetch is not mocked");
    }
    vi.mocked(fetch).mockRejectedValue(new TypeError("network"));
    await vi.advanceTimersByTimeAsync(POLL_MS);
    expect(state()).toMatchObject({
      status: "online",
      error: MESSAGES.unanswered,
    });
    vi.mocked(fetch).mockImplementation(respond);
    await vi.advanceTimersByTimeAsync(POLL_MS);
    await settle();
    expect(state().error).toBeNull();

    const { nodes, devices, tree } = state();
    vi.mocked(fetch).mockRejectedValue(new TypeError("network"));
    socket.receive(event(1n, "chat_tree", { sessionId: 0n }));
    await settle();
    expect(state().error).toBe(MESSAGES.unanswered);
    socket.end();
    // The same connection problem, not a second one beside it.
    expect(state()).toMatchObject({
      status: "offline",
      error: MESSAGES.unreachable,
    });
    expect(state().nodes).toBe(nodes);
    expect(state().devices).toBe(devices);
    expect(state().tree).toBe(tree);
  });

  it("polls nodes and devices while online", async () => {
    await online();
    const before = calls.length;
    await vi.advanceTimersByTimeAsync(15_000);
    expect(
      calls
        .slice(before)
        .map((call) => call.url)
        .sort(),
    ).toEqual(["/api/devices", "/api/nodes"]);
  });
});

describe("device list", () => {
  const LONG_IPV6 = "2001:db8:85a3:4c1e:9f2b:7a10:3e44:c0de";

  it("reads pairing and connection details and the gaps older rows leave", async () => {
    const rows = [
      deviceRow(2, { client: "Chrome on macOS" }),
      deviceRow(3, { kind: "node", last_ip: LONG_IPV6, client: null }),
      // Paired before the engine recorded addresses, and quiet since.
      deviceRow(4, { last_ip: null, client: null, last_connected_at: null }),
      // Paired, but its socket never connected: the pairing address only.
      deviceRow(5, {
        last_ip: "198.51.100.20",
        client: "Safari on iPhone",
        last_connected_at: null,
      }),
    ];
    route("GET", "/api/devices", 200, JSON.stringify(rows));
    const { state } = await online();
    expect(state().devices).toEqual(rows);
  });

  it("drops a revoked device on the engine's ack, over a list asked for before it", async () => {
    route("POST", "/api/devices/3/revoke", 200, revoked(3));
    const { engine, state } = await online();
    const respond = vi.mocked(fetch).getMockImplementation();
    if (respond === undefined) {
      throw new Error("fetch is not mocked");
    }
    let release: () => void = () => undefined;
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    vi.mocked(fetch).mockImplementation(async (input, init) => {
      if (input === "/api/devices") {
        await held;
      }
      return respond(input, init);
    });
    engine.refresh();
    engine.revoke(3);
    await settle();
    expect(state().devices).toEqual([deviceRow(2)]);
    release();
    await settle();
    expect(state()).toMatchObject({ devices: [deviceRow(2)], error: null });
  });

  it("drops a revoked node over a node list asked for before the ack", async () => {
    route("POST", "/api/devices/3/revoke", 200, revoked(3));
    const { engine, state } = await online();
    expect(state().nodes.map((node) => node.id)).toEqual([3]);
    const respond = vi.mocked(fetch).getMockImplementation();
    if (respond === undefined) {
      throw new Error("fetch is not mocked");
    }
    let release: () => void = () => undefined;
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    let stale = true;
    vi.mocked(fetch).mockImplementation(async (input, init) => {
      if (input === "/api/nodes" && stale) {
        stale = false;
        const reply = await respond(input, init);
        await held;
        return reply;
      }
      return respond(input, init);
    });
    engine.refresh();
    route("GET", "/api/nodes", 200, "[]");
    engine.revoke(3);
    await settle();
    expect(state().nodes).toEqual([]);
    release();
    await settle();
    expect(state()).toMatchObject({ nodes: [], error: null });
  });

  it("keeps a node list in flight when the revoked device is no node", async () => {
    route("POST", "/api/devices/4/revoke", 200, revoked(4));
    route(
      "GET",
      "/api/devices",
      200,
      JSON.stringify([deviceRow(2), deviceRow(4)]),
    );
    const { engine, state } = await online();
    const respond = vi.mocked(fetch).getMockImplementation();
    if (respond === undefined) {
      throw new Error("fetch is not mocked");
    }
    let release: () => void = () => undefined;
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    vi.mocked(fetch).mockImplementation(async (input, init) => {
      if (input === "/api/nodes") {
        await held;
      }
      return respond(input, init);
    });
    route("GET", "/api/nodes", 200, `[{"id":3,"scopes":5,"online":true}]`);
    engine.refresh();
    engine.revoke(4);
    await settle();
    release();
    await settle();
    expect(state().nodes).toEqual([{ id: 3, scopes: 5, online: true }]);
  });

  it("keeps the device when the revoke reply names another", async () => {
    route("POST", "/api/devices/3/revoke", 200, revoked(4));
    const { engine, state } = await online();
    engine.revoke(3);
    await settle();
    expect(state().devices.map((device) => device.id)).toEqual([2, 3]);
    expect(state().error).toBe(MESSAGES.invalid);
  });

  it("accepts a revoke reply only when it names the device", async () => {
    route("POST", "/api/devices/7/revoke", 200, revoked(7));
    await expect(revokeDevice(KEY, 7)).resolves.toBeUndefined();
    for (const body of [revoked(8), "{}", `{"id":"7"}`, "[7]"]) {
      route("POST", "/api/devices/7/revoke", 200, body);
      await expect(revokeDevice(KEY, 7)).rejects.toMatchObject({
        code: "invalid",
      });
    }
  });

  it("refuses entries that break the contract", async () => {
    const bad = [
      deviceRow(2, { paired_at: null }),
      deviceRow(2, { paired_at: -1 }),
      deviceRow(2, { paired_at: 8_640_000_000_000_001 }),
      deviceRow(2, { last_connected_at: "2026-01-01" }),
      deviceRow(2, { last_ip: "" }),
      deviceRow(2, { last_ip: "192.0.2.10:443" }),
      deviceRow(2, { last_ip: "[2001:db8::1]" }),
      deviceRow(2, { last_ip: "2001:DB8::1" }),
      deviceRow(2, { last_ip: `${LONG_IPV6}:abcd:1234` }),
      deviceRow(2, { last_ip: "engine.example.com" }),
      deviceRow(2, { client: "" }),
      deviceRow(2, { client: "Chrome\non macOS" }),
      deviceRow(2, { client: "x".repeat(65) }),
      deviceRow(2, { client: 1 }),
    ];
    for (const entry of bad) {
      route("GET", "/api/devices", 200, JSON.stringify([entry]));
      await expect(listDevices(KEY)).rejects.toMatchObject({ code: "invalid" });
    }
    const missing = Object.fromEntries(
      Object.entries(deviceRow(2)).filter(
        ([name]) => name !== "last_connected_at",
      ),
    );
    route("GET", "/api/devices", 200, JSON.stringify([missing]));
    await expect(listDevices(KEY)).rejects.toMatchObject({ code: "invalid" });
  });

  it("reads a full list of the longest entries, but no more entries", async () => {
    const longest = deviceRow(Number.MAX_SAFE_INTEGER, {
      paired_at: 8_640_000_000_000_000,
      last_ip: "ffff:ffff:ffff:ffff:ffff:ffff:255.255.255.255",
      client: "가".repeat(64),
      last_connected_at: 8_640_000_000_000_000,
    });
    const full = Array.from({ length: 10_000 }, () => longest);
    route("GET", "/api/devices", 200, JSON.stringify(full));
    await expect(listDevices(KEY)).resolves.toHaveLength(10_000);

    route("GET", "/api/devices", 200, JSON.stringify([...full, longest]));
    await expect(listDevices(KEY)).rejects.toMatchObject({ code: "invalid" });
  });
});

describe("chat tree", () => {
  const TREE = "/api/chat/tree";
  const treeLoads = () =>
    calls.filter((call) => call.method === "GET" && call.url === TREE).length;

  it("loads the tree at Ready with exact IDs and keeps it across reconnects", async () => {
    route(
      "GET",
      TREE,
      200,
      treeReply(
        [
          chatRow(1, { activity: 9007199254740991 }),
          chatRow(4, {
            bot_id: 2,
            members: [2, 1],
            title: "Launch",
            folder_id: 6,
            pinned: true,
          }),
        ],
        [
          { id: 5, title: "Work", archived: false },
          { id: 6, title: "Teams", archived: true },
        ],
      ),
    );
    const { state, socket } = await online();
    expect(state().tree).toEqual({
      chats: [
        {
          id: 1,
          botId: 1,
          members: [],
          title: "General",
          folderId: null,
          pinned: false,
          archived: false,
          activity: 9007199254740991,
        },
        {
          id: 4,
          botId: 2,
          members: [2, 1],
          title: "Launch",
          folderId: 6,
          pinned: true,
          archived: false,
          activity: 0,
        },
      ],
      folders: [
        { id: 5, title: "Work", archived: false },
        { id: 6, title: "Teams", archived: true },
      ],
    });

    const tree = state().tree;
    socket.end();
    expect(state().tree).toBe(tree);
    await vi.advanceTimersByTimeAsync(RETRY_BASE_MS);
    latest().open();
    latest().receive(ready(2n, 0n));
    await settle();
    expect(treeLoads()).toBe(2);
  });

  it("holds the first tree back until the bots are read, also after a failed read", async () => {
    const bots = routes.get("GET /api/bots");
    if (bots === undefined) {
      throw new Error("no bots route");
    }
    route("GET", "/api/bots", 503, `{"error":"unavailable"}`);
    const { state } = await online();
    expect(treeLoads()).toBe(1);
    expect(state()).toMatchObject({
      status: "online",
      error: MESSAGES.unavailable,
      bots: [],
      tree: null,
    });

    routes.set("GET /api/bots", bots);
    await vi.advanceTimersByTimeAsync(POLL_MS);
    await settle();
    expect(state().bots).toHaveLength(1);
    expect(state().tree?.chats).toHaveLength(1);
    // Only the read that failed is repeated.
    expect(treeLoads()).toBe(1);
  });

  it("reloads on tree changes and a first message in a new chat, never per reply piece", async () => {
    route(
      "GET",
      TREE,
      200,
      treeReply([chatRow(1), chatRow(2, { title: "New chat" })]),
    );
    const { state, socket } = await online([event(1n, "user")]);
    // A tree read after the replay still shows its activity.
    expect(state().tree?.chats[0]?.activity).toBe(1);
    const loads = treeLoads();

    socket.receive(event(2n, "chat_tree", { sessionId: 0n }));
    socket.receive(event(3n, "user", { sessionId: 1n }));
    socket.receive(event(4n, "ai_started", { sessionId: 2n }));
    const during = state().tree;
    socket.receive(event(5n, "ai_delta", { sessionId: 2n }));
    socket.receive(event(6n, "ai_boundary", { sessionId: 2n, text: "1" }));
    expect(state().tree).toBe(during);
    expect(state().tree?.chats.map((chat) => chat.activity)).toEqual([3, 4]);
    await settle();
    expect(treeLoads()).toBe(loads + 1);

    socket.receive(event(7n, "user", { sessionId: 2n }));
    await settle();
    expect(treeLoads()).toBe(loads + 2);
    // The reloaded tree keeps the activity of events it may predate.
    expect(state().tree?.chats.map((chat) => chat.activity)).toEqual([3, 7]);
  });

  it("counts what happens in a chat as activity, but not its creation", async () => {
    const { state, socket } = await online();
    socket.receive(event(1n, "bot", { sessionId: 0n }));
    socket.receive(event(2n, "session", { sessionId: 1n }));
    await settle();
    expect(state().tree?.chats[0]?.activity).toBe(0);

    // A first message from another bot counts like a typed one.
    socket.receive(event(3n, "bot_message", { sessionId: 1n }));
    expect(state().tree?.chats[0]?.activity).toBe(3);
    const loads = treeLoads();
    socket.receive(event(4n, "settings_changed", { sessionId: 0n }));
    await settle();
    expect(treeLoads()).toBe(loads);
  });

  it("keeps channel messages out of events and activity, but resumes after them", async () => {
    const { state, socket } = await online([
      event(1n, "user"),
      event(2n, "channel", { text: "slack 1.1\nhi" }),
    ]);
    const before = state();
    const loads = treeLoads();
    expect(before.events.map(({ cursor }) => cursor)).toEqual([1n]);
    expect(before.tree?.chats[0]?.activity).toBe(1);

    socket.receive(event(3n, "channel", { text: "slack 1.2\nhi" }));
    // One of a chat the tree lacks does not look for it either.
    socket.receive(event(4n, "channel", { sessionId: 7n }));
    await settle();
    expect(state()).toBe(before);
    expect(treeLoads()).toBe(loads);

    socket.end();
    await vi.advanceTimersByTimeAsync(RETRY_BASE_MS);
    latest().open();
    expect(latest().sent[0]).toMatchObject({ value: { cursor: 4n } });
  });

  it("reads the tree again for a first message that a read under way may predate", async () => {
    const { state, socket } = await online();
    const answers: ((response: Response) => void)[] = [];
    vi.mocked(fetch).mockImplementationOnce(
      () =>
        new Promise<Response>((resolve) => {
          answers.push(resolve);
        }),
    );
    // Another device creates chat 7 and sends at once.
    socket.receive(event(1n, "chat_tree", { sessionId: 0n }));
    expect(answers).toHaveLength(1);
    route(
      "GET",
      TREE,
      200,
      treeReply([chatRow(7, { title: "Plan the launch" }), chatRow(1)]),
    );
    socket.receive(event(2n, "user", { sessionId: 7n }));
    answers[0]?.(
      new Response(treeReply([chatRow(7, { title: "New chat" }), chatRow(1)]), {
        status: 200,
      }),
    );
    await settle();
    expect(state().tree?.chats[0]).toMatchObject({
      title: "Plan the launch",
      activity: 2,
    });
  });

  it("loads chats with several bots and the order of chats and folders", async () => {
    route(
      "GET",
      TREE,
      200,
      JSON.stringify({
        chats: [
          chatRow(1),
          chatRow(4, {
            bot_id: 2,
            members: [2, 1],
            title: "Team room",
          }),
          chatRow(9, {
            bot_id: 2,
            members: [2, 1],
            title: "Plans",
            folder_id: 6,
          }),
        ],
        folders: [{ id: 6, title: "Q3", archived: false }],
        order: [
          { kind: "folder", id: 6 },
          { kind: "chat", id: 9 },
          { kind: "chat", id: 1 },
        ],
      }),
    );
    const { state, socket } = await online();
    const tree = state().tree;
    expect(tree?.order).toEqual([
      { kind: "folder", id: 6 },
      { kind: "chat", id: 9 },
      { kind: "chat", id: 1 },
    ]);
    expect(
      tree?.chats.map(({ id, botId, members }) => [id, botId, members]),
    ).toEqual([
      [1, 1, []],
      [4, 2, [2, 1]],
      [9, 2, [2, 1]],
    ]);

    // Activity seen since the read keeps the order.
    socket.receive(event(3n, "user", { sessionId: 9n }));
    expect(state().tree?.chats[2]?.activity).toBe(3);
    expect(state().tree?.order).toEqual([
      { kind: "folder", id: 6 },
      { kind: "chat", id: 9 },
      { kind: "chat", id: 1 },
    ]);
  });

  it("sends chats, folders, names, and reorders as the engine reads them", async () => {
    route("POST", TREE, 200, `{"id":4}`);
    const { engine } = await online();
    const before = calls.length;
    for (const change of [
      { op: "chat", bot_id: 1, members: [2, 1], title: "Duo", folder_id: 6 },
      { op: "folder", title: " Work " },
      { op: "rename", kind: "chat", id: 4, title: " Team room " },
      {
        op: "reorder",
        kind: "chat",
        id: 4,
        target_kind: "folder",
        target_id: 1,
        after: false,
      },
    ] as const) {
      await expect(engine.changeTree(change)).resolves.toBe(4);
    }
    expect(
      calls
        .slice(before)
        .filter((call) => call.method === "POST")
        .map((call) => call.body),
    ).toEqual([
      `{"op":"chat","bot_id":1,"members":[2,1],"title":"Duo","folder_id":6}`,
      `{"op":"folder","title":"Work"}`,
      `{"op":"rename","kind":"chat","id":4,"title":"Team room"}`,
      `{"op":"reorder","kind":"chat","id":4,"target_kind":"folder","target_id":1,"after":false}`,
    ]);
  });

  it("resolves an organize to its undo ID, or 0 when nothing changed", async () => {
    const { engine, state } = await online();
    const before = calls.length;
    route("POST", TREE, 200, `{"id":0}`);
    await expect(engine.changeTree({ op: "organize" })).resolves.toBe(0);
    route("POST", TREE, 200, `{"id":3}`);
    await expect(engine.changeTree({ op: "organize" })).resolves.toBe(3);
    await expect(
      engine.changeTree({ op: "undo_organize", id: 3 }),
    ).resolves.toBe(3);
    expect(
      calls
        .slice(before)
        .filter((call) => call.method === "POST")
        .map((call) => call.body),
    ).toEqual([
      `{"op":"organize"}`,
      `{"op":"organize"}`,
      `{"op":"undo_organize","id":3}`,
    ]);

    // Only an organize may answer 0.
    route("POST", TREE, 200, `{"id":0}`);
    await expect(
      engine.changeTree({ op: "pin", id: 1, pinned: true }),
    ).rejects.toMatchObject({ code: "invalid" });
    route("POST", TREE, 409, `{"error":"conflict"}`);
    await expect(
      engine.changeTree({ op: "undo_organize", id: 3 }),
    ).rejects.toMatchObject({ code: "conflict" });
    expect(state()).toMatchObject({ status: "online", error: null });
  });

  it("gives an organize its AI run's time and then gives up", async () => {
    const limit = vi.spyOn(AbortSignal, "timeout");
    try {
      const { engine } = await online();
      expect(limit).not.toHaveBeenCalled();
      const stop = new AbortController();
      limit.mockReturnValue(stop.signal);
      vi.mocked(fetch).mockImplementationOnce(
        (_input, init) =>
          new Promise<Response>((_resolve, reject) => {
            init?.signal?.addEventListener("abort", () => {
              reject(new DOMException("timed out", "TimeoutError"));
            });
          }),
      );
      const organized = engine.changeTree({ op: "organize" });
      // Past the engine's own limit of 90 seconds.
      expect(limit.mock.calls[0]?.[0]).toBeGreaterThan(90_000);
      stop.abort();
      await expect(organized).rejects.toMatchObject({ code: "unavailable" });
    } finally {
      limit.mockRestore();
    }
  });

  it("applies a change and resolves its ID once the reloaded tree holds it", async () => {
    routes.set(`POST ${TREE}`, () => {
      route("GET", TREE, 200, treeReply([chatRow(1), chatRow(7)]));
      return { status: 200, body: `{"id":7}` };
    });
    const { engine, state } = await online();
    const before = calls.length;
    let held = false;
    const changed = engine
      .changeTree({
        op: "chat",
        bot_id: 1,
        members: [],
        title: "  Plans ",
        folder_id: null,
      })
      .then((id) => {
        held = state().tree?.chats.some((chat) => chat.id === id) ?? false;
        return id;
      });
    await settle();
    await expect(changed).resolves.toBe(7);
    expect(held).toBe(true);
    expect(
      calls.slice(before).map((call) => [call.method, call.url, call.body]),
    ).toEqual([
      [
        "POST",
        TREE,
        `{"op":"chat","bot_id":1,"members":[],"title":"Plans","folder_id":null}`,
      ],
      ["GET", TREE, null],
    ]);
  });

  it("holds a created chat as asked while its tree reload fails, until the engine's tree says otherwise", async () => {
    const { engine, state, socket } = await online();
    routes.set(`POST ${TREE}`, () => {
      route("GET", TREE, 503, `{"error":"unavailable"}`);
      return { status: 200, body: `{"id":7}` };
    });
    await expect(
      engine.changeTree({
        op: "chat",
        bot_id: 1,
        members: [],
        title: "Plans",
        folder_id: null,
      }),
    ).resolves.toBe(7);
    expect(state().tree?.chats).toMatchObject([
      { id: 1 },
      { id: 7, botId: 1, members: [], title: "Plans", archived: false },
    ]);

    // Another device removed it meanwhile; later activity adds nothing.
    route("GET", TREE, 200, treeReply([chatRow(1)]));
    await vi.advanceTimersByTimeAsync(POLL_MS);
    await settle();
    expect(state().tree?.chats.map((chat) => chat.id)).toEqual([1]);
    socket.receive(event(1n, "user", { sessionId: 1n }));
    expect(state().tree?.chats.map((chat) => chat.id)).toEqual([1]);
  });

  it("drops a tree read before a change that answers after it", async () => {
    route("POST", TREE, 200, `{"id":1}`);
    const { engine, state, socket } = await online();
    // The tree read the event asks for answers only when told to.
    const answers: ((response: Response) => void)[] = [];
    vi.mocked(fetch).mockImplementationOnce(
      () =>
        new Promise<Response>((resolve) => {
          answers.push(resolve);
        }),
    );
    socket.receive(event(1n, "chat_tree", { sessionId: 0n }));
    expect(answers).toHaveLength(1);

    route("GET", TREE, 200, treeReply([chatRow(1, { pinned: true })]));
    await expect(
      engine.changeTree({ op: "pin", id: 1, pinned: true }),
    ).resolves.toBe(1);
    expect(state().tree?.chats[0]?.pinned).toBe(true);
    answers[0]?.(new Response(treeReply([chatRow(1)]), { status: 200 }));
    await settle();
    expect(state().tree?.chats[0]?.pinned).toBe(true);
  });

  it("refuses malformed changes unsent and passes refusals to the caller", async () => {
    const { engine, state } = await online();
    const before = calls.length;
    for (const change of [
      { op: "rename", kind: "chat", id: 1, title: "   " },
      { op: "rename", kind: "chat", id: 1, title: "x".repeat(81) },
      { op: "rename", kind: "folder", id: 1, title: "a\u0007b" },
      { op: "rename", kind: "chat", id: 0, title: "Fine" },
      { op: "move", kind: "chat", id: 1, folder_id: 1.5 },
      { op: "chat", bot_id: 1, members: [1], title: "Duo", folder_id: null },
      { op: "chat", bot_id: 3, members: [1, 2], title: "Duo", folder_id: null },
      { op: "chat", bot_id: 1, members: [1, 1], title: "Duo", folder_id: null },
      { op: "chat", bot_id: 1, members: [1, 2], title: "Duo", folder_id: 0 },
      { op: "folder", title: " " },
      { op: "undo_organize", id: 0 },
      // Folders never nest.
      {
        op: "move",
        kind: "folder",
        id: 4,
        folder_id: 5,
      } as unknown as TreeChange,
      {
        op: "reorder",
        kind: "chat",
        id: 1,
        target_kind: "chat",
        target_id: 1,
        after: true,
      },
      {
        op: "reorder",
        kind: "bot",
        id: 1,
        target_kind: "chat",
        target_id: 4,
        after: true,
      } as unknown as TreeChange,
    ] as const) {
      await expect(engine.changeTree(change)).rejects.toMatchObject({
        code: "invalid",
      });
    }
    expect(calls).toHaveLength(before);

    route("POST", TREE, 409, `{"error":"conflict"}`);
    await expect(
      engine.changeTree({
        op: "archive",
        kind: "folder",
        id: 5,
        archived: true,
      }),
    ).rejects.toMatchObject({ status: 409, code: "conflict" });
    expect(state()).toMatchObject({ status: "online", error: null });

    route("POST", TREE, 200, `{"id":5}`);
    const unpaired = engine.changeTree({
      op: "move",
      kind: "chat",
      id: 5,
      folder_id: null,
    });
    engine.disconnect();
    await expect(unpaired).rejects.toMatchObject({ code: "stale" });
    expect(state().tree).toBeNull();
  });

  it("accepts the folders migration 0032 may have split, and no more", async () => {
    const folders = (count: number) =>
      Array.from({ length: count }, (_, i) => ({
        id: i + 1,
        title: "Q3",
        archived: false,
      }));
    route("GET", TREE, 200, treeReply([], folders(10_001)));
    expect((await loadTree(KEY)).folders).toHaveLength(10_001);
    route("GET", TREE, 200, treeReply([], folders(1024 + 4096 * 8 + 1)));
    await expect(loadTree(KEY)).rejects.toMatchObject({ code: "invalid" });
  });

  it("refuses tree replies that break the contract", async () => {
    for (const body of [
      treeReply([chatRow(1, { members: null })]),
      treeReply([chatRow(1, { activity: -1 })]),
      treeReply([chatRow(1, { folder_id: 0 })]),
      treeReply([
        chatRow(1, { members: Array.from({ length: 65 }, (_, i) => i + 1) }),
      ]),
      treeReply([{ ...chatRow(1), pinned: undefined }]),
      treeReply([], [{ id: 5, title: "Work" }]),
      `{"chats":[]}`,
      `{"chats":[],"folders":[],"order":{}}`,
      `{"chats":[],"folders":[],"order":[{"kind":"bot","id":1}]}`,
      `{"chats":[],"folders":[],"order":[{"kind":"chat","id":0}]}`,
      `{"chats":[],"folders":[],"order":[{"kind":"chat","id":1},{"kind":"chat","id":1}]}`,
    ]) {
      route("GET", TREE, 200, body);
      await expect(loadTree(KEY)).rejects.toMatchObject({ code: "invalid" });
    }
  });
});

describe("chat history", () => {
  const HISTORY = "/api/chat/history";

  function row(cursor: number, fields: Record<string, unknown> = {}) {
    return {
      cursor,
      actor_id: 1,
      kind: "user",
      bot_id: 1,
      session_id: 1,
      approval_id: 0,
      text: "",
      ...fields,
    };
  }

  function reply(events: unknown[], more = false): string {
    return JSON.stringify({ events, more });
  }

  it("loads a page with exact IDs and leaves the live stream and resume cursor alone", async () => {
    const big = "9007199254740993";
    route(
      "POST",
      HISTORY,
      200,
      `{"events":[{"cursor":2,"actor_id":${big},"kind":"user","bot_id":1,"session_id":${big},"approval_id":0,"text":"hi"},{"cursor":4,"actor_id":1,"kind":"ai_started","bot_id":1,"session_id":${big},"approval_id":0,"text":""}],"more":true}`,
    );
    const { engine, state, socket } = await online([
      event(5n, "user"),
      event(6n, "assistant"),
    ]);
    const live = state().events;

    const page = await engine.history(BigInt(big), { before: 5n });
    expect(calls.at(-1)).toEqual({
      method: "POST",
      url: HISTORY,
      authorization: `Bearer ${KEY}`,
      body: `{"session_id":${big},"before":5}`,
    });
    expect(page.more).toBe(true);
    expect(
      page.events.map((item) => [item.cursor, item.kind, item.actorId]),
    ).toEqual([
      [2n, "user", BigInt(big)],
      [4n, "ai_started", 1n],
    ]);
    expect(page.events[0]?.$typeName).toBe("croffle.v1.Event");
    // Engines before event times send no created_at_ms: the time is unknown.
    expect(page.events.map((item) => item.createdAtMs)).toEqual([0n, 0n]);

    route(
      "POST",
      HISTORY,
      200,
      reply([
        row(7, { created_at_ms: 1_797_759_000_000 }),
        row(8, { created_at_ms: 8_640_000_000_000_000 }),
      ]),
    );
    await expect(engine.history(1n, { after: 6n })).resolves.toMatchObject({
      events: [
        { cursor: 7n, createdAtMs: 1_797_759_000_000n },
        { cursor: 8n, createdAtMs: 8_640_000_000_000_000n },
      ],
      more: false,
    });
    expect(calls.at(-1)?.body).toBe(`{"session_id":1,"after":6}`);

    expect(state().events).toBe(live);
    expect(state().error).toBeNull();
    socket.end();
    await vi.advanceTimersByTimeAsync(RETRY_BASE_MS);
    latest().open();
    expect(latest().sent[0]).toMatchObject({ value: { cursor: 6n } });
  });

  it("leaves channel messages out of pages and pages past those holding nothing else", async () => {
    const { engine } = await online();
    const pages = (...bodies: string[]) => {
      routes.set(`POST ${HISTORY}`, () => ({
        status: 200,
        body: bodies.shift() ?? "",
      }));
    };
    const channel = (cursor: number) => row(cursor, { kind: "channel" });
    const bodies = () =>
      calls.filter(({ url }) => url === HISTORY).map(({ body }) => body);

    pages(
      reply([channel(7), channel(8)], true),
      reply([channel(4), row(5), channel(6)], true),
    );
    await expect(engine.history(1n, { before: 9n })).resolves.toMatchObject({
      events: [{ cursor: 5n }],
      more: true,
    });
    pages(reply([channel(6), channel(7)], true), reply([channel(8), row(9)]));
    await expect(engine.history(1n, { after: 5n })).resolves.toMatchObject({
      events: [{ cursor: 9n }],
      more: false,
    });
    expect(bodies()).toEqual([
      `{"session_id":1,"before":9}`,
      `{"session_id":1,"before":7}`,
      `{"session_id":1,"after":5}`,
      `{"session_id":1,"after":7}`,
    ]);

    // A chat with nothing else has no history to show.
    pages(reply([channel(3)], true), reply([channel(1)]));
    await expect(engine.history(1n, { before: 4n })).resolves.toEqual({
      events: [],
      more: false,
    });
  });

  it("refuses invalid requests without sending them", async () => {
    const { engine } = await online();
    const before = calls.length;
    const pages: [bigint, object][] = [
      [0n, { before: 5n }],
      [1n, { before: 0n }],
      [1n, { after: -1n }],
      [2n ** 63n, { after: 0n }],
      [1n, { before: 2n ** 63n }],
      [1n, { before: 5n, after: 1n }],
      [1n, {}],
    ];
    for (const [sessionId, page] of pages) {
      await expect(
        engine.history(sessionId, page as HistoryPage),
      ).rejects.toMatchObject({ code: "invalid" });
    }
    expect(calls).toHaveLength(before);
  });

  it("refuses pages that break the contract", async () => {
    const { engine, state } = await online();
    const bad = [
      reply(Array.from({ length: 41 }, (_, index) => row(index + 1))),
      reply([row(1, { session_id: 2 })]),
      reply([row(3), row(2)]),
      reply([row(2), row(2)]),
      reply([row(5)]),
      reply([], true),
      reply([row(1, { kind: "User" })]),
      reply([row(1, { actor_id: 0 })]),
      reply([row(1, { bot_id: -1 })]),
      reply([row(1, { created_at_ms: -1 })]),
      reply([row(1, { created_at_ms: null })]),
      reply([row(1, { created_at_ms: "1797759000000" })]),
      reply([row(1, { created_at_ms: 8_640_000_000_000_001 })]),
      reply([row(1, { text: "é".repeat(8193) })]),
      reply([row(1)]).replace(`"cursor":1`, `"cursor":9223372036854775808`),
      JSON.stringify({ events: [row(1)] }),
    ];
    for (const body of bad) {
      route("POST", HISTORY, 200, body);
      await expect(engine.history(1n, { before: 5n })).rejects.toMatchObject({
        code: "invalid",
      });
    }
    route("POST", HISTORY, 200, reply([row(6)]));
    await expect(engine.history(1n, { after: 6n })).rejects.toMatchObject({
      code: "invalid",
    });
    expect(state().error).toBeNull();
    expect(state().key).toBe(KEY);
  });

  it("reads a full page of worst-case escaped text, but no more than 4 MiB", async () => {
    const full = Array.from({ length: 40 }, (_, index) =>
      row(index + 1, { text: "\0".repeat(16384) }),
    );
    route("POST", HISTORY, 200, reply(full));
    const { engine, state } = await online();
    const page = await engine.history(1n, { after: 0n });
    expect(page.events).toHaveLength(40);
    expect(page.events[39]?.text).toHaveLength(16384);

    route(
      "POST",
      HISTORY,
      200,
      JSON.stringify({ events: full, more: false, pad: "x".repeat(300_000) }),
    );
    await expect(engine.history(1n, { after: 0n })).rejects.toMatchObject({
      code: "invalid",
    });

    // Other replies keep the smaller cap.
    route("GET", "/api/bots", 200, `[${" ".repeat(1024 * 1024)}]`);
    engine.refresh();
    await settle();
    expect(state().error).toBe(MESSAGES.invalid);
  });

  it("unpairs on a refused key but leaves other failures to the caller", async () => {
    route("POST", HISTORY, 503, `{"error":"unavailable"}`);
    const { engine, state } = await online();
    await expect(engine.history(1n, { before: 5n })).rejects.toMatchObject({
      status: 503,
      code: "unavailable",
    });
    expect(state()).toMatchObject({ status: "online", error: null });

    route("POST", HISTORY, 401, `{"error":"unauthorized"}`);
    await expect(engine.history(1n, { before: 5n })).rejects.toMatchObject({
      status: 401,
    });
    expect(clearKey).toHaveBeenCalledOnce();
    expect(state()).toMatchObject({
      status: "unpaired",
      error: MESSAGES.unauthorized,
    });
    const before = calls.length;
    await expect(engine.history(1n, { before: 5n })).rejects.toMatchObject({
      code: "stale",
    });
    expect(calls).toHaveLength(before);
  });

  it("drops pages that finish after unpairing or a log reload", async () => {
    route("POST", HISTORY, 200, reply([row(1)]));
    const { engine } = await online([event(2n, "user")]);
    const unpaired = engine.history(1n, { before: 2n });
    engine.disconnect();
    await expect(unpaired).rejects.toMatchObject({ code: "stale" });

    const second = await online([event(2n, "user")]);
    second.socket.end();
    await vi.advanceTimersByTimeAsync(RETRY_BASE_MS);
    latest().open();
    const log = second.state().log;
    const reloaded = second.engine.history(1n, { before: 2n });
    latest().receive(failure("conflict"));
    await expect(reloaded).rejects.toMatchObject({ code: "stale" });
    latest().end();
    expect(second.state().log).not.toBe(log);
  });

  it("marks where the contiguous live tail starts", async () => {
    vi.mocked(loadKey).mockResolvedValue(KEY);
    const { engine, state } = client();
    engine.start();
    await settle();
    const socket = latest();
    socket.open();
    // Starts of older open turns, then the engine's newest 100 events.
    socket.receive(event(2n, "ai_started", { sessionId: 2n }));
    socket.receive(event(3n, "ai_started", { sessionId: 3n }));
    for (let cursor = 1000n; cursor < 1100n; cursor += 1n) {
      socket.receive(event(cursor, "user"));
    }
    expect(state().tail).toBeNull();
    socket.receive(ready(2n, 1099n));
    await settle();
    expect(state().tail).toBe(1000n);

    // Resuming keeps it.
    socket.end();
    await vi.advanceTimersByTimeAsync(RETRY_BASE_MS);
    latest().open();
    latest().receive(event(1100n, "user"));
    latest().receive(ready(2n, 1100n));
    await settle();
    expect(state().tail).toBe(1000n);
  });

  it("marks a short replay as the whole log and raises the tail past evicted events", async () => {
    const { state, socket } = await online([
      event(1n, "user"),
      event(2n, "user"),
    ]);
    expect(state().tail).toBe(0n);
    for (let cursor = 3n; cursor <= BigInt(MAX_EVENTS) + 1n; cursor += 1n) {
      socket.receive(event(cursor, "user"));
    }
    expect(state().events[0]?.cursor).toBe(2n);
    expect(state().tail).toBe(2n);
  });
});

describe("useEngine", () => {
  function Harness({
    link,
    onEngine,
  }: {
    link: string;
    onEngine: (engine: Engine) => void;
  }) {
    const engine = useEngine();
    const { status, pair } = engine;
    onEngine(engine);
    useEffect(() => {
      if (status === "unpaired") {
        pair(link);
      }
    }, [status, pair, link]);
    return null;
  }

  it("redeems a pairing link once under StrictMode and closes on unmount", async () => {
    let engine: Engine | undefined;
    const view = render(
      <StrictMode>
        <Harness
          link={`${ORIGIN}/#pair=${TOKEN}`}
          onEngine={(next) => {
            engine = next;
          }}
        />
      </StrictMode>,
    );
    await act(settle);
    expect(calls.filter((call) => call.url === "/api/pair")).toHaveLength(1);
    const socket = latest();
    act(() => {
      socket.open();
      socket.receive(ready(2n, 0n));
    });
    await act(settle);
    expect(engine?.status).toBe("online");
    expect(engine?.key).toBe(KEY);

    view.unmount();
    expect(socket.closed).toBe(true);
  });

  it("does not auto-pair over a stored key while loading", async () => {
    vi.mocked(loadKey).mockResolvedValue(OTHER_KEY);
    let engine: Engine | undefined;
    render(
      <Harness
        link={TOKEN}
        onEngine={(next) => {
          engine = next;
        }}
      />,
    );
    expect(engine?.status).toBe("connecting");
    await act(settle);
    expect(calls.filter((call) => call.url === "/api/pair")).toHaveLength(0);
    expect(engine?.key).toBe(OTHER_KEY);
  });
});
