import { create, fromBinary, toBinary } from "@bufbuild/protobuf";
import { act, render } from "@testing-library/react";
import { StrictMode, useEffect } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  DeltaSchema,
  type Envelope,
  EnvelopeSchema,
  ErrorSchema,
  EventSchema,
  ReadySchema,
} from "../../generated/croffle/v1/envelope_pb";
import type { Engine } from "./types";

import { clearKey, loadKey, saveKey } from "../storage";
import { EngineClient, MESSAGES, RETRY_BASE_MS, type Snapshot } from "./client";
import { useEngine } from "./useEngine";

vi.mock("../storage", () => ({
  loadKey: vi.fn(),
  saveKey: vi.fn(),
  clearKey: vi.fn(),
}));

const TOKEN = "cd".repeat(32);
const KEY = "ef".repeat(32);
const OTHER_KEY = "12".repeat(32);
const REVOKED = `{"id":2,"kind":"device","revoked":true}`;
const ORIGIN = window.location.origin;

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
  fields: { sessionId?: bigint; actorId?: bigint; text?: string } = {},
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

function ready(deviceId: bigint, cursor: bigint): Payload {
  return {
    case: "ready",
    value: create(ReadySchema, { deviceId, cursor }),
  };
}

function delta(sessionId: bigint, text: string): Payload {
  return {
    case: "delta",
    value: create(DeltaSchema, { sessionId, text }),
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

const defaults = () => {
  route("POST", "/api/pair", 200, `{"id":2,"key":"${KEY}","kind":"device"}`);
  route("GET", "/api/bots", 200, `[{"id":1,"name":"Croffle","session_id":1}]`);
  route("GET", "/api/nodes", 200, `[{"id":3,"scopes":0,"online":true}]`);
  route(
    "GET",
    "/api/devices",
    200,
    `[{"id":2,"kind":"device","revoked":false},{"id":3,"kind":"node","revoked":false}]`,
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
        { id: 2, kind: "device", revoked: false },
        { id: 3, kind: "node", revoked: false },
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
    engine.createBot("Helper");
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
    route("POST", "/api/devices/2/revoke", 200, REVOKED);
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

  it("names the device to revoke when undoing a pairing fails", async () => {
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
      error: MESSAGES.stranded(2),
    });
    expect(state().error).toContain("croffle-engine revoke 2");
    expect(state().error).not.toContain(KEY);
  });

  it("keeps the existing pairing when a new key cannot be stored", async () => {
    route(
      "POST",
      "/api/pair",
      200,
      `{"id":5,"key":"${OTHER_KEY}","kind":"device"}`,
    );
    route("POST", "/api/devices/5/revoke", 200, REVOKED);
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
    route("POST", "/api/devices/2/revoke", 200, REVOKED);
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
    route(
      "POST",
      "/api/devices/2/revoke",
      200,
      `{"id":2,"kind":"device","revoked":true}`,
    );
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

  it("shows events from every device but deltas only as a stream", async () => {
    const { engine, state, socket } = await online();
    expect(engine.send(1n, "hello")).toBe(true);
    expect(socket.sent.at(-1)).toMatchObject({
      case: "sendChat",
      value: { sessionId: 1n, text: "hello" },
    });
    expect(state().events).toEqual([]);

    socket.receive(event(1n, "user", { actorId: 2n, text: "hello" }));
    socket.receive(delta(1n, "Echo: "));
    socket.receive(delta(1n, "hello"));
    expect(state().stream).toEqual({ sessionId: 1n, text: "Echo: hello" });
    socket.receive(event(2n, "user", { actorId: 7n, sessionId: 9n }));
    expect(state().stream).toEqual({ sessionId: 1n, text: "Echo: hello" });
    socket.receive(
      event(3n, "assistant", { actorId: 2n, text: "Echo: hello" }),
    );
    expect(state().stream).toBeNull();
    expect(
      state().events.map((item) => [item.kind, item.actorId, item.sessionId]),
    ).toEqual([
      ["user", 2n, 1n],
      ["user", 7n, 9n],
      ["assistant", 2n, 1n],
    ]);

    socket.receive(delta(1n, "partial"));
    socket.receive(event(4n, "error", { text: "unavailable" }));
    expect(state().stream).toBeNull();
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

  it("creates a bot and reloads the roster", async () => {
    route("POST", "/api/bots", 201, `{"session_id":2}`);
    const { engine } = await online();
    const before = calls.length;
    engine.createBot("  Helper ");
    await settle();
    expect(
      calls.slice(before).map((call) => [call.method, call.url, call.body]),
    ).toEqual([
      ["POST", "/api/bots", `{"name":"Helper"}`],
      ["GET", "/api/bots", null],
    ]);
  });

  it("reports failed actions and keeps the previous state", async () => {
    route("POST", "/api/nodes/3/scopes", 403, `{"error":"forbidden"}`);
    const { engine, state } = await online();
    engine.grant(3, 1);
    await settle();
    expect(state().error).toBe(MESSAGES.forbidden);
    expect(state().nodes).toEqual([{ id: 3, scopes: 0, online: true }]);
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
