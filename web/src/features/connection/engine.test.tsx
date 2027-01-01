import { create, fromBinary, toBinary } from "@bufbuild/protobuf";
import {
  act,
  fireEvent,
  render,
  renderHook,
  screen,
  within,
} from "@testing-library/react";
import { StrictMode, useEffect, useState } from "react";
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  onTestFinished,
  vi,
} from "vitest";

import {
  ErrorSchema,
  EventSchema,
  PostSchema,
  ReadySchema,
} from "../../generated/croffle/v1/envelope_pb";
import type {
  Attachments,
  ChatTree,
  Engine,
  HistoryPage,
  TreeChange,
} from "./types";

import { setLocale } from "../../i18n";
import { nativeNotifications } from "../../nativeNotifications";
import { haptic } from "../../ios";
import { subscribeLiveNotifications } from "../../liveNotifications";
import { clearKey, loadKey, saveKey } from "../storage";
import { CreateBotPage } from "../bots/CreateBotPage";
import { useCreateBot } from "../bots/useCreateBot";
import { Roster } from "../roster/Roster";
import { navigate } from "../shell/navigation";
import { useOpenChat } from "../shell/Workspace";
import {
  RequestError,
  deleteBot,
  listDevices,
  loadTree,
  revokeDevice,
} from "./http";
import {
  EngineClient,
  MAX_EVENTS,
  MESSAGES,
  PUBLISH_MS,
  TAKEN_BACK_MS,
  type Snapshot,
} from "./client";
import {
  RpcOkSchema,
  RpcReadySchema,
  RoomSignalSchema,
  RpcSubscribedSchema,
  RpcChangedSchema,
  RpcMethod,
  RpcFilesSchema,
  RpcFrameSchema,
  RpcListFilesSchema,
  RpcUploadedSchema,
  type RpcFrame,
} from "../../generated/croffle/v1/rpc_pb";
import {
  closeRpc,
  RpcError,
  RpcClient,
  RPC_RETRY_BASE as RETRY_BASE_MS,
  RPC_RETRY_MAX,
  rpcFor,
} from "./rpc";
import { READ_DELAY_MS } from "./reads";
import { useEngine } from "./useEngine";

vi.mock(import("./rpc"), async (importOriginal) => {
  const original = await importOriginal();
  return { ...original, closeRpc: vi.fn(original.closeRpc) };
});

// Save the method before installing the spy: a forwarding Vitest spy has no
// explicit mock implementation. The descriptor retains its dynamic receiver.
const callDescriptor: TypedPropertyDescriptor<RpcClient["call"]> | undefined =
  Object.getOwnPropertyDescriptor(RpcClient.prototype, "call");
const realCall = callDescriptor?.value;
if (realCall === undefined) throw new Error("RPC call implementation missing");
let rpcCall = vi.spyOn(RpcClient.prototype, "call");

vi.mock("../storage", () => ({
  loadKey: vi.fn(),
  saveKey: vi.fn(),
  clearKey: vi.fn(),
}));

vi.mock(import("../../ios"), async (importOriginal) => ({
  ...(await importOriginal()),
  haptic: vi.fn(),
}));

vi.mock(import("../../nativeNotifications"), async (importOriginal) => ({
  ...(await importOriginal()),
  nativeNotifications: vi.fn(() => Promise.resolve({ token: null })),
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

type Payload = RpcFrame["payload"];

/** In-memory WebSocket that records what the client sends. */
class FakeSocket {
  static readonly sockets: FakeSocket[] = [];

  readonly url: string;
  readonly protocols: string | string[] | undefined;
  binaryType = "blob";
  protocol = "";
  closed = false;
  readonly sent: Payload[] = [];
  readonly frames: RpcFrame[] = [];
  readonly completed = new Set<number>();
  bufferedAmount = 0;
  /** Current server checkpoint for fixtures that add no further events. */
  cursor = 0n;
  onopen: (() => void) | null = null;
  onmessage: ((message: { data: unknown }) => void) | null = null;
  onclose: (() => void) | null = null;
  onerror: (() => void) | null = null;

  constructor(url: string, protocols?: string | string[]) {
    this.url = url;
    this.protocols = protocols;
    FakeSocket.sockets.push(this);
  }

  send(data: Uint8Array) {
    const frame = fromBinary(RpcFrameSchema, data);
    this.frames.push(frame);
    this.sent.push(frame.payload);
    if (frame.payload.case === "subscribe")
      this.cursor = frame.payload.value.after;
    if (frame.payload.case === "markRead") {
      this.receive({ case: "ok", value: create(RpcOkSchema) }, frame.id);
    }
  }

  close() {
    this.closed = true;
  }

  /** The engine accepts the subprotocol. */
  open(protocol = "croffle.rpc.v1", deviceId = 2n) {
    this.protocol = protocol;
    this.onopen?.();
    if (protocol === "croffle.rpc.v1") {
      this.receive(
        { case: "ready", value: create(RpcReadySchema, { deviceId }) },
        0,
      );
    }
  }

  /** Deliver a real typed frame, normally on the live subscription's ID. */
  receive(payload: Payload, id?: number) {
    const subscription = this.frames.find(
      (frame) => frame.payload.case === "subscribe",
    );
    if (
      id === undefined &&
      payload.case === "error" &&
      payload.value.code === "unauthorized"
    ) {
      id = 0;
    }
    if (id === undefined && payload.case === "error") {
      id = this.frames.find(
        (frame) =>
          !this.completed.has(frame.id) &&
          (frame.payload.case === "sendChat" ||
            frame.payload.case === "decide"),
      )?.id;
    }
    id ??= subscription?.id ?? 0;
    if (payload.case === "event" && payload.value.cursor > this.cursor) {
      this.cursor = payload.value.cursor;
    }
    if (payload.case === "error" || payload.case === "ok")
      this.completed.add(id);
    const bytes = toBinary(
      RpcFrameSchema,
      create(RpcFrameSchema, { id, payload }),
    );
    this.onmessage?.({ data: bytes.slice().buffer });
  }

  /** Resource changes arrive only on the established log subscription. */
  changed(...methods: RpcMethod[]) {
    this.receive({
      case: "changed",
      value: create(RpcChangedSchema, { methods }),
    });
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
    approvalId?: bigint;
    createdAtMs?: bigint;
    text?: string;
    imageCount?: number;
    fileCount?: number;
    replyTo?: bigint;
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
  chatImages = false,
  chatFiles = false,
  chatReplies = false,
  chatBranches = false,
): Payload {
  return {
    case: "subscribed",
    value: create(RpcSubscribedSchema, {
      through: cursor,
      ready: create(ReadySchema, {
        deviceId,
        cursor,
        chatAccountOverride,
        chatImages,
        chatFiles,
        chatReplies,
        chatBranches,
      }),
    }),
  };
}

/** What `uploadImage` answered, for a message with those images alone. */
function imagesOf(
  imageIds: readonly string[],
  images: Attachments["images"] = [],
): Attachments {
  return { imageIds, images, fileIds: [], files: [] };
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

type Route = () => {
  status: number;
  body: string;
  headers?: Readonly<Record<string, string>>;
};

let calls: Call[];
let routes: Map<string, Route>;
const clients: EngineClient[] = [];

function route(
  method: string,
  path: string,
  status: number,
  body: string,
  headers: Readonly<Record<string, string>> = {},
) {
  routes.set(`${method} ${path}`, () => ({ status, body, headers }));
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

/** Lets an ordinary burst of live events show. */
function published() {
  vi.advanceTimersByTime(PUBLISH_MS);
}

function client(): { engine: EngineClient; state: () => Snapshot } {
  const engine = new EngineClient();
  clients.push(engine);
  return { engine, state: () => engine.getSnapshot() };
}

/**
 * A started client paired with KEY, online after replaying `replay` long
 * enough ago that the next live event shows at once.
 */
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
  const through = replay.reduce(
    (cursor, payload) =>
      payload.case === "event" && payload.value.cursor > cursor
        ? payload.value.cursor
        : cursor,
    0n,
  );
  socket.receive(ready(2n, through));
  await settle();
  published();
  return { ...result, socket };
}

beforeEach(() => {
  vi.clearAllMocks();
  rpcCall = vi.spyOn(RpcClient.prototype, "call");
  rpcCall.mockReset().mockImplementation(function (
    this: RpcClient,
    request,
    options,
  ) {
    return realCall.call(this, request, options);
  });
  vi.useFakeTimers();
  FakeSocket.sockets.length = 0;
  calls = [];
  routes = new Map();
  defaults();
  vi.mocked(loadKey).mockResolvedValue(null);
  vi.mocked(saveKey).mockImplementation((key) => {
    vi.mocked(loadKey).mockResolvedValue(key);
    return Promise.resolve();
  });
  vi.mocked(clearKey).mockImplementation(() => {
    vi.mocked(loadKey).mockResolvedValue(null);
    return Promise.resolve();
  });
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
      const {
        status,
        body,
        headers: extra,
      } = handler?.() ?? {
        status: 404,
        body: `{"error":"invalid"}`,
        headers: {},
      };
      return Promise.resolve(
        new Response(body, {
          status,
          headers: { "Content-Type": "application/json", ...extra },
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
  function claimId(): string {
    const claim = /"claim_id":"([a-f0-9]{32})"/.exec(calls[0]?.body ?? "");
    if (!claim?.[1]) throw new Error("Expected a pairing claim ID");
    return claim[1];
  }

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
      body: JSON.stringify({
        token: TOKEN,
        kind: "device",
        claim_id: claimId(),
      }),
    });
    expect(saveKey).toHaveBeenCalledWith(KEY);
    expect(state()).toMatchObject({ status: "connecting", key: KEY });

    const socket = latest();
    expect(socket.url).toBe(`ws://${window.location.host}/rpc`);
    expect(socket.protocols).toBe("croffle.rpc.v1");
    expect(socket.binaryType).toBe("arraybuffer");
    socket.open();
    expect(socket.sent).toHaveLength(2);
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

  it("signals success for the first pairing only, not a reconnect or a new key", async () => {
    const { engine, state } = client();
    engine.start();
    await settle();
    engine.pair(TOKEN);
    expect(haptic).not.toHaveBeenCalled();
    await settle();
    expect(haptic).toHaveBeenCalledExactlyOnceWith("success");

    latest().open();
    latest().receive(ready(2n, latest().cursor));
    await settle();
    latest().end();
    await vi.advanceTimersByTimeAsync(RETRY_BASE_MS);
    latest().open();
    latest().receive(ready(2n, latest().cursor));
    await settle();
    expect(state().status).toBe("online");

    route(
      "POST",
      "/api/pair",
      200,
      `{"id":5,"key":"${OTHER_KEY}","kind":"device"}`,
    );
    engine.pair(TOKEN);
    await settle();
    expect(state().key).toBe(OTHER_KEY);
    expect(haptic).toHaveBeenCalledOnce();
  });

  it("never puts the key or token in a URL", async () => {
    const { engine } = client();
    engine.start();
    await settle();
    engine.pair(TOKEN);
    await settle();
    latest().open();
    latest().receive(ready(2n, latest().cursor));
    await settle();
    void engine.createBot("Helper", vi.fn());
    void engine.grant(3, 1);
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

  it("keeps a member invitation for corrections without storing a key or exposing the token", async () => {
    const { engine, state } = client();
    engine.start();
    await settle();
    route("POST", "/api/pair", 422, "");
    engine.pair(`${ORIGIN}/#pair=${TOKEN}`);
    await settle();
    expect(state().status).toBe("pairing");
    expect(state().invitation?.busy).toBe(false);
    expect(JSON.stringify(state().invitation)).not.toContain(TOKEN);
    const profile = { name: "River", username: "river" };
    for (const [status, problem] of [
      [400, "profile"],
      [409, "username"],
      [429, "limited"],
    ] as const) {
      route("POST", "/api/pair", status, "not JSON");
      state().invitation?.submit(profile);
      expect(state().invitation?.busy).toBe(true);
      await settle();
      expect(state().invitation).toMatchObject({ busy: false, problem });
    }
    expect(saveKey).not.toHaveBeenCalled();
    expect(FakeSocket.sockets).toHaveLength(0);

    defaults();
    const invitation = state().invitation;
    invitation?.submit({ ...profile, username: "new_river" });
    invitation?.submit(profile);
    invitation?.cancel();
    await settle();
    expect(calls).toHaveLength(5);
    expect(calls.at(-1)).toEqual({
      method: "POST",
      url: "/api/pair",
      authorization: null,
      body: JSON.stringify({
        token: TOKEN,
        kind: "device",
        claim_id: claimId(),
        username: "new_river",
        name: "River",
      }),
    });
    expect(state()).toMatchObject({ invitation: null, key: KEY });
    expect(saveKey).toHaveBeenCalledExactlyOnceWith(KEY);
  });

  it("keeps the saved pairing after cancelling a member invitation", async () => {
    const { engine, state } = await online();
    route("POST", "/api/pair", 422, "");
    engine.pair(TOKEN);
    await settle();
    const invitation = state().invitation;
    invitation?.cancel();
    invitation?.submit({ name: "River", username: "river" });
    await settle();
    expect(state()).toMatchObject({
      status: "online",
      key: KEY,
      invitation: null,
      error: null,
    });
    expect(calls.filter((call) => call.url === "/api/pair")).toHaveLength(1);
    expect(saveKey).not.toHaveBeenCalled();
    expect(clearKey).not.toHaveBeenCalled();
  });

  it.each(["idle", "refused"])("drops expired invites (%s)", async (how) => {
    const { engine, state } = client();
    engine.start();
    await settle();
    route("POST", "/api/pair", 422, "");
    engine.pair(TOKEN);
    await settle();
    const invitation = state().invitation;
    const profile = { name: "River", username: "river" };
    if (how === "idle") {
      vi.advanceTimersByTime(5 * 60_000);
    } else {
      route("POST", "/api/pair", 401, "");
      invitation?.submit(profile);
      await settle();
    }
    expect(state()).toMatchObject({
      status: "unpaired",
      linkNeed: "refused",
      error: MESSAGES.badToken,
      invitation: null,
    });
    defaults();
    invitation?.submit(profile);
    await settle();
    expect(saveKey).not.toHaveBeenCalled();
  });

  it("revokes only the new member device when its key could not be saved", async () => {
    const { engine, state } = await online();
    route("POST", "/api/pair", 422, "");
    engine.pair(TOKEN);
    await settle();
    vi.mocked(saveKey).mockRejectedValue(new Error("keychain"));
    route(
      "POST",
      "/api/pair",
      200,
      `{"id":2,"key":"${OTHER_KEY}","kind":"device"}`,
    );
    route("POST", "/api/devices/2/revoke", 200, revoked(2));
    state().invitation?.submit({ name: "River", username: "river" });
    await settle();
    expect(calls.at(-1)).toMatchObject({
      url: "/api/devices/2/revoke",
      authorization: `Bearer ${OTHER_KEY}`,
    });
    expect(state()).toMatchObject({
      invitation: null,
      status: "online",
      key: KEY,
      error: MESSAGES.saveFailed,
    });
    expect(clearKey).not.toHaveBeenCalled();
  });

  it("does not spend an invitation if another tab paired during profile entry", async () => {
    const { engine, state } = client();
    engine.start();
    await settle();
    route("POST", "/api/pair", 422, "");
    engine.pair(TOKEN);
    await settle();
    vi.mocked(loadKey).mockResolvedValue(OTHER_KEY);
    state().invitation?.submit({ name: "River", username: "river" });
    await settle();
    expect(calls).toHaveLength(1);
    expect(state()).toMatchObject({ status: "replaced", invitation: null });
    expect(saveKey).not.toHaveBeenCalled();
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
      linkNeed: "refused",
    });
    expect(saveKey).not.toHaveBeenCalled();
    expect(FakeSocket.sockets).toHaveLength(0);
  });

  it.each([
    [429, `{"error":"limited"}`, MESSAGES.pairLimited],
    [503, `{"error":"unavailable"}`, MESSAGES.pairUnavailable],
    [502, "<html>Bad gateway</html>", MESSAGES.pairUnavailable],
    [0, "", MESSAGES.requestFailed],
  ] as const)(
    "keeps the link after a failed check (%i) until an explicit retry",
    async (status, body, message) => {
      if (status === 0) {
        routes.set("POST /api/pair", () => {
          throw new TypeError("offline");
        });
      } else {
        route("POST", "/api/pair", status, body);
      }
      const { engine, state } = client();
      engine.start();
      await settle();
      engine.pair(`${ORIGIN}/#pair=${TOKEN}`);
      await settle();
      expect(state()).toMatchObject({
        status: "pairing",
        linkRetry: { busy: false, message },
        invitation: null,
        key: "",
      });
      expect(JSON.stringify(state().linkRetry)).not.toContain(TOKEN);
      route("POST", "/api/pair", 422, "");
      window.dispatchEvent(new Event("online"));
      engine.pair(TOKEN);
      await vi.advanceTimersByTimeAsync(60_000);
      expect(calls).toHaveLength(1);

      const retry = state().linkRetry;
      retry?.retry();
      retry?.retry();
      expect(state().linkRetry?.busy).toBe(true);
      await settle();
      expect(calls).toHaveLength(2);
      expect(calls[1]).toEqual(calls[0]);
      expect(state()).toMatchObject({
        linkRetry: null,
        invitation: { busy: false, problem: null },
      });
      retry?.cancel();
      retry?.retry();
      defaults();
      const profile = { username: "river", name: "River" };
      state().invitation?.submit(profile);
      await settle();
      expect(calls).toHaveLength(3);
      expect(calls.at(-1)?.body).toBe(
        JSON.stringify({
          token: TOKEN,
          kind: "device",
          claim_id: claimId(),
          ...profile,
        }),
      );
      expect(saveKey).toHaveBeenCalledExactlyOnceWith(KEY);
    },
  );

  it("preserves the profile step through connection and provisioning failures", async () => {
    const { engine, state } = client();
    engine.start();
    await settle();
    route("POST", "/api/pair", 422, "");
    engine.pair(TOKEN);
    await settle();
    const profile = { username: "river", name: "River" };
    routes.set("POST /api/pair", () => {
      throw new TypeError("offline");
    });
    state().invitation?.submit(profile);
    await settle();
    expect(state().invitation).toMatchObject({
      busy: false,
      problem: "unavailable",
    });

    for (const [status, body, problem] of [
      [502, "Bad gateway", "unavailable"],
      [503, `{"error":"member_setup_unavailable"}`, "setup"],
    ] as const) {
      route("POST", "/api/pair", status, body);
      state().invitation?.submit(profile);
      expect(state().invitation).toMatchObject({ busy: true, problem: null });
      await settle();
      expect(state()).toMatchObject({
        invitation: { busy: false, problem },
        linkRetry: null,
      });
    }
    defaults();
    await vi.advanceTimersByTimeAsync(60_000);
    expect(calls).toHaveLength(4);
    expect(saveKey).not.toHaveBeenCalled();
    state().invitation?.submit(profile);
    await settle();
    expect(calls).toHaveLength(5);
    for (const call of calls.slice(1)) {
      expect(call.body).toBe(
        JSON.stringify({
          token: TOKEN,
          kind: "device",
          claim_id: claimId(),
          ...profile,
        }),
      );
    }
    expect(saveKey).toHaveBeenCalledExactlyOnceWith(KEY);
  });

  it.each(["cancel", "expire", "refuse", "replace", "disconnect"])(
    "discards a retry and ignores its stale actions on %s",
    async (reason) => {
      const { engine, state } = client();
      engine.start();
      await settle();
      route("POST", "/api/pair", 503, "");
      engine.pair(TOKEN);
      await settle();
      const retry = state().linkRetry;
      expect(retry).not.toBeNull();
      if (reason === "cancel") retry?.cancel();
      if (reason === "disconnect") engine.disconnect();
      if (reason === "expire") vi.advanceTimersByTime(5 * 60_000);
      if (reason === "replace") {
        vi.mocked(loadKey).mockResolvedValue(OTHER_KEY);
        retry?.retry();
      }
      if (reason === "refuse") {
        route("POST", "/api/pair", 401, "");
        retry?.retry();
      }
      await settle();
      expect(state().linkRetry).toBeNull();
      if (reason === "replace") {
        expect(state().status).toBe("replaced");
      } else {
        const refused = reason === "expire" || reason === "refuse";
        expect(state()).toMatchObject({
          status: "unpaired",
          linkNeed: refused ? "refused" : "required",
          error: refused ? MESSAGES.badToken : null,
        });
      }
      defaults();
      retry?.retry();
      retry?.cancel();
      await settle();
      expect(calls).toHaveLength(reason === "refuse" ? 2 : 1);
      expect(saveKey).not.toHaveBeenCalled();
    },
  );

  it("does not restart the link deadline on retries or the profile step", async () => {
    const { engine, state } = client();
    engine.start();
    await settle();
    route("POST", "/api/pair", 503, "");
    engine.pair(TOKEN);
    await settle();
    vi.advanceTimersByTime(2 * 60_000);
    state().linkRetry?.retry();
    await settle();
    vi.advanceTimersByTime(2 * 60_000);
    route("POST", "/api/pair", 422, "");
    state().linkRetry?.retry();
    await settle();
    route("POST", "/api/pair", 500, "");
    state().invitation?.submit({ username: "river", name: "River" });
    await settle();
    expect(state().invitation?.problem).toBe("unavailable");
    vi.advanceTimersByTime(60_000);
    expect(state()).toMatchObject({
      status: "unpaired",
      linkNeed: "refused",
      invitation: null,
      linkRetry: null,
    });
  });

  it("rejects a late retry even before a throttled tab runs its expiry timer", async () => {
    const { engine, state } = client();
    engine.start();
    await settle();
    route("POST", "/api/pair", 502, "");
    engine.pair(TOKEN);
    await settle();
    defaults();
    vi.setSystemTime(Date.now() + 5 * 60_000);
    state().linkRetry?.retry();
    await settle();
    expect(calls).toHaveLength(1);
    expect(state()).toMatchObject({
      status: "unpaired",
      error: MESSAGES.badToken,
      linkRetry: null,
    });
    expect(saveKey).not.toHaveBeenCalled();
  });

  it("can finish an ordinary device pairing on retry without asking for a profile", async () => {
    const { engine, state } = client();
    engine.start();
    await settle();
    route("POST", "/api/pair", 503, "");
    engine.pair(TOKEN);
    await settle();
    defaults();
    state().linkRetry?.retry();
    await settle();
    expect(calls).toHaveLength(2);
    expect(state()).toMatchObject({
      key: KEY,
      linkRetry: null,
      invitation: null,
    });
    expect(saveKey).toHaveBeenCalledExactlyOnceWith(KEY);
  });

  it("needs a link only once the earlier key is removed", async () => {
    let removed: () => void = () => undefined;
    vi.mocked(clearKey).mockReturnValue(
      new Promise((resolve) => {
        removed = resolve;
      }),
    );
    const { engine, state } = await online();
    expect(state().linkNeed).toBeNull();
    engine.disconnect();
    await settle();
    expect(state()).toMatchObject({ status: "unpaired", linkNeed: null });

    // The removal could otherwise take the new key with it.
    engine.pair(TOKEN);
    await settle();
    expect(calls.some((call) => call.url === "/api/pair")).toBe(false);
    expect(saveKey).not.toHaveBeenCalled();

    vi.mocked(loadKey).mockResolvedValue(null);
    removed();
    await settle();
    expect(saveKey).toHaveBeenCalledExactlyOnceWith(KEY);
    expect(state()).toMatchObject({ status: "connecting", key: KEY });
  });

  it("says that a key could not be removed instead of asking for a link", async () => {
    vi.mocked(clearKey).mockRejectedValue(new Error("locked"));
    const { engine, state } = await online();
    engine.disconnect();
    await settle();
    expect(state()).toMatchObject({
      status: "unpaired",
      error: MESSAGES.clearFailed,
      linkNeed: "held",
    });
  });

  it("does not retry a refused link if reading the error body fails", async () => {
    const { engine, state } = client();
    engine.start();
    await settle();
    const refusal = new Response(null, { status: 401 });
    vi.spyOn(refusal, "text").mockRejectedValue(new TypeError("offline"));
    vi.mocked(fetch).mockResolvedValueOnce(refusal);
    engine.pair(TOKEN);
    await settle();
    expect(state()).toMatchObject({
      status: "unpaired",
      linkNeed: "refused",
      linkRetry: null,
      error: MESSAGES.badToken,
    });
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
    expect(haptic).not.toHaveBeenCalled();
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
    expect(state().error).toContain("revoke the one that never connected");
    expect(state().error).not.toMatch(/\d/);
    expect(state().error).not.toContain(KEY);
  });

  it("does not redeem over a pairing saved in a second tab", async () => {
    const { engine, state } = client();
    engine.start();
    await settle();
    vi.mocked(loadKey).mockResolvedValue(OTHER_KEY);
    engine.pair(TOKEN);
    await settle();
    expect(calls).toEqual([]);
    expect(saveKey).not.toHaveBeenCalled();
    expect(state()).toMatchObject({ status: "replaced", key: "" });
  });

  it("undoes only its own invitation if another tab won during redemption", async () => {
    const { engine, state } = client();
    engine.start();
    await settle();
    routes.set("POST /api/pair", () => {
      vi.mocked(loadKey).mockResolvedValue(OTHER_KEY);
      return { status: 200, body: `{"id":2,"key":"${KEY}","kind":"device"}` };
    });
    route("POST", "/api/devices/2/revoke", 200, revoked(2));
    engine.pair(TOKEN);
    await settle();
    expect(calls.at(-1)).toMatchObject({
      url: "/api/devices/2/revoke",
      authorization: `Bearer ${KEY}`,
    });
    expect(saveKey).not.toHaveBeenCalled();
    expect(clearKey).not.toHaveBeenCalled();
    expect(state()).toMatchObject({ status: "replaced", key: "" });
  });

  it("drops a stale tab's workspace, not the replacement key or its alerts", async () => {
    const { state, socket } = await online([event(1n, "user")]);
    vi.mocked(loadKey).mockResolvedValue(OTHER_KEY);
    localStorage.setItem("croffle.tab-notifications", "true");
    onTestFinished(() => {
      localStorage.removeItem("croffle.tab-notifications");
    });
    window.dispatchEvent(
      new StorageEvent("storage", { key: "croffle.device-key" }),
    );
    await settle();
    expect(socket.closed).toBe(true);
    expect(state()).toMatchObject({
      status: "replaced",
      key: "",
      events: [],
      bots: [],
      tree: null,
      deviceId: 0n,
    });
    expect(clearKey).not.toHaveBeenCalled();
    expect(localStorage.getItem("croffle.tab-notifications")).toBe("true");
  });

  it("does not clear another tab's new key or alerts on a late refusal", async () => {
    const { state, socket } = await online([event(1n, "user")]);
    vi.mocked(loadKey).mockResolvedValue(OTHER_KEY);
    localStorage.setItem("croffle.tab-notifications", "true");
    onTestFinished(() => {
      localStorage.removeItem("croffle.tab-notifications");
    });
    socket.receive(failure("unauthorized"));
    await settle();
    expect(clearKey).not.toHaveBeenCalled();
    expect(localStorage.getItem("croffle.tab-notifications")).toBe("true");
    expect(state()).toMatchObject({ key: "", events: [], status: "replaced" });
  });

  it("locks a suspended workspace but keeps its pairing for reinstatement", async () => {
    const { state, socket } = await online([event(1n, "user")]);
    route("GET", "/api/devices", 403, `{"error":"forbidden"}`);
    socket.receive(failure("forbidden"));
    await settle();
    expect(socket.closed).toBe(true);
    expect(clearKey).not.toHaveBeenCalled();
    expect(state()).toMatchObject({
      status: "suspended",
      key: "",
      events: [],
      bots: [],
      devices: [],
      tree: null,
      deviceId: 0n,
    });
    const fresh = client();
    fresh.engine.start();
    await settle();
    latest().open();
    latest().receive(failure("forbidden"));
    expect(fresh.state().status).toBe("suspended");
    expect(clearKey).not.toHaveBeenCalled();
  });

  it("does not transfer tab alerts to a replacement pairing", async () => {
    const { engine, state } = await online();
    localStorage.setItem("croffle.tab-notifications", "true");
    route(
      "POST",
      "/api/pair",
      200,
      `{"id":5,"key":"${OTHER_KEY}","kind":"device"}`,
    );
    engine.pair(TOKEN);
    await settle();
    expect(state().key).toBe(OTHER_KEY);
    expect(localStorage.getItem("croffle.tab-notifications")).toBeNull();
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

  it("does not send a link after disconnect during the store check", async () => {
    const { engine } = client();
    engine.start();
    await settle();
    engine.pair(TOKEN);
    engine.disconnect();
    await settle();
    expect(calls).toEqual([]);
    expect(saveKey).not.toHaveBeenCalled();
  });

  it("undoes a pairing that completes after disconnect", async () => {
    route("POST", "/api/devices/2/revoke", 200, revoked(2));
    const { engine, state } = client();
    engine.start();
    await settle();
    routes.set("POST /api/pair", () => {
      engine.disconnect();
      return { status: 200, body: `{"id":2,"key":"${KEY}","kind":"device"}` };
    });
    engine.pair(TOKEN);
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
      new Error("The app's key store is unavailable.", {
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

  it.each([
    ["Android", "Android", "croffleAndroid", MESSAGES.androidStoreFailed],
    ["Keychain", "iOS", "croffleIos", MESSAGES.keychainFailed],
    ["this computer", "macOS", "croffleServer", MESSAGES.computerFailed],
    ["this computer", "Windows", "croffleDesktop", MESSAGES.computerFailed],
  ])("names %s, not site data, in the %s app", async (_, _os, mark, error) => {
    document.documentElement.dataset[mark] = "true";
    onTestFinished(() => {
      Reflect.deleteProperty(document.documentElement.dataset, mark);
    });
    vi.mocked(loadKey).mockRejectedValueOnce(new Error("locked"));
    const { engine, state } = client();
    engine.start();
    await settle();
    expect(state()).toMatchObject({
      status: "unpaired",
      error,
    });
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

  it("revokes the signed-in device before forgetting its key on logout", async () => {
    route("POST", "/api/devices/2/revoke", 200, revoked(2));
    const { engine, state, socket } = await online([event(1n, "user")]);
    expect(calls.some((call) => call.url === "/api/pair")).toBe(false);
    expect(state().status).toBe("online");

    engine.logout();
    await settle();
    expect(calls.at(-1)?.url).toBe("/api/devices/2/revoke");
    expect(socket.closed).toBe(true);
    expect(clearKey).toHaveBeenCalledOnce();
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
    await settle();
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
      value: { key: KEY, cursor: 0n },
    });
    expect(third.frames[1]).toMatchObject({
      id: 1,
      timeoutMs: 30_000,
      payload: { case: "subscribe", value: { after: 2n, recent: true } },
    });
    third.receive(event(2n, "assistant"));
    third.receive(event(3n, "user", { actorId: 5n }));
    third.receive(ready(2n, 3n));
    await settle();
    expect(state().status).toBe("online");
    expect(state().error).toBeNull();
    expect(state().events.map((item) => item.cursor)).toEqual([1n, 2n, 3n]);
  });

  it("keeps snapshot approvals private until subscribed and advances over hidden cursors", async () => {
    vi.mocked(loadKey).mockResolvedValue(KEY);
    const { engine, state } = client();
    const notify = vi.fn();
    onTestFinished(subscribeLiveNotifications(notify));
    engine.start();
    await settle();
    const socket = latest();
    socket.open();
    expect(socket.frames[0]).toMatchObject({
      id: 0,
      timeoutMs: 0,
      payload: { case: "authenticate", value: { key: KEY, cursor: 0n } },
    });
    expect(socket.frames[1]).toMatchObject({
      id: 1,
      timeoutMs: 30000,
      payload: { case: "subscribe", value: { after: 0n, recent: true } },
    });
    socket.receive(event(2n, "approval_requested", { approvalId: 7n }));
    socket.receive(event(100n, "user", { text: "recent" }));
    expect(state()).toMatchObject({ status: "connecting", events: [] });
    socket.receive(ready(2n, 105n, true, true, true, true, true));
    await settle();
    expect(state()).toMatchObject({
      status: "online",
      chatImages: true,
      chatFiles: true,
      chatReplies: true,
      chatBranches: true,
    });
    expect(state().events.map((item) => item.cursor)).toEqual([2n, 100n]);
    expect(notify).not.toHaveBeenCalled();
    socket.end();
    await vi.advanceTimersByTimeAsync(RETRY_BASE_MS);
    latest().open();
    expect(latest().sent[1]).toMatchObject({
      case: "subscribe",
      value: { after: 105n, recent: true },
    });
  });

  it("resynchronizes resources once after reconnect without notifying for replay", async () => {
    const { state, socket } = await online();
    const before = calls.length;
    const notify = vi.fn();
    onTestFinished(subscribeLiveNotifications(notify));
    route("GET", "/api/nodes", 200, "[]");
    socket.end();
    await vi.advanceTimersByTimeAsync(RETRY_BASE_MS);
    latest().open();
    latest().receive(event(1n, "approval_requested", { approvalId: 7n }));
    latest().receive(ready(2n, 1n));
    await settle();
    expect(state().nodes).toEqual([]);
    expect(
      calls
        .slice(before)
        .map((call) => call.url)
        .sort(),
    ).toEqual(["/api/bots", "/api/chat/tree", "/api/devices", "/api/nodes"]);
    expect(notify).not.toHaveBeenCalled();
  });

  it("keeps log order and ignores repeated or older cursors", async () => {
    const { state, socket } = await online();
    socket.receive(event(4n, "user"));
    socket.receive(event(4n, "user"));
    socket.receive(event(3n, "user"));
    socket.receive(event(9n, "assistant"));
    published();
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
    published();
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
    published();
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
    published();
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
    published();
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
      latest().receive(ready(2n, latest().cursor, support));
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

  it("sends images in order, also without text, only to an engine that takes them", async () => {
    const { engine, state, socket } = await online();
    const ids = ["b".repeat(32), "a".repeat(32)];
    const before = socket.sent.length;
    expect(state().chatImages).toBe(false);
    expect(engine.send(1n, "hi", undefined, imagesOf(ids))).toBe(false);
    expect(socket.sent).toHaveLength(before);

    socket.end();
    await vi.advanceTimersByTimeAsync(RETRY_BASE_MS);
    const current = latest();
    current.open();
    current.receive(ready(2n, latest().cursor, false, true));
    await settle();
    expect(state().chatImages).toBe(true);
    expect(engine.send(1n, "", undefined, imagesOf(ids))).toBe(true);
    expect(current.sent.at(-1)).toMatchObject({
      case: "sendChat",
      value: { sessionId: 1n, text: "", imageIds: ids },
    });
    const sent = current.sent.length;
    expect(engine.send(1n, "")).toBe(false);
    expect(engine.send(1n, "hi", undefined, imagesOf(["cat.png"]))).toBe(false);
    expect(current.sent).toHaveLength(sent);

    // A lost connection does not take the choice of images away.
    current.end();
    expect(state().chatImages).toBe(true);
    expect(engine.send(1n, "", undefined, imagesOf(ids))).toBe(false);
  });

  it("sends files only to an engine that takes them, and knows their event from others", async () => {
    const { engine, state, socket } = await online();
    const file = {
      name: "a.txt",
      type: "text",
      data: new Blob(["a"]),
    } as const;
    const attached: Attachments = {
      imageIds: [],
      images: [],
      fileIds: ["a".repeat(32)],
      files: [file],
    };
    let next = socket;
    const back = async (chatFiles: boolean) => {
      next.end();
      await vi.advanceTimersByTimeAsync(RETRY_BASE_MS);
      next = latest();
      next.open();
      next.receive(ready(2n, latest().cursor, false, true, chatFiles));
      await settle();
    };
    // One from before files has images only.
    await back(false);
    expect(state().chatFiles).toBe(false);
    expect(engine.send(1n, "", undefined, attached)).toBe(false);

    await back(true);
    expect(engine.send(1n, "", undefined, attached)).toBe(true);
    expect(next.sent.at(-1)).toMatchObject({
      case: "sendChat",
      value: { text: "", imageIds: [], fileIds: ["a".repeat(32)] },
    });
    next.receive(event(1n, "user", { actorId: 2n, imageCount: 1 }));
    published();
    expect(state().pending).toMatchObject([{ files: [file] }]);
    next.receive(event(2n, "user", { actorId: 2n, fileCount: 1 }));
    published();
    expect(state().pending).toEqual([]);
  });

  it("sends what a message answers only to an engine that takes it, also again", async () => {
    const { engine, state, socket } = await online();
    expect(engine.send(1n, "why?", undefined, undefined, 5n)).toBe(false);
    socket.end();
    await vi.advanceTimersByTimeAsync(RETRY_BASE_MS);
    let next = latest();
    next.open();
    next.receive(ready(2n, 9n, false, false, false, true));
    await settle();
    expect(state().chatReplies).toBe(true);
    expect(engine.send(1n, "why?", undefined, undefined, 5n)).toBe(true);
    const asked = { case: "sendChat", value: { text: "why?", replyTo: 5n } };
    expect(next.sent.at(-1)).toMatchObject(asked);

    // The same words that answer nothing are another message.
    next.receive(event(10n, "user", { actorId: 2n, text: "why?" }));
    published();
    expect(state().pending).toMatchObject([{ replyTo: 5n }]);

    next.end();
    await vi.advanceTimersByTimeAsync(RETRY_BASE_MS);
    next = latest();
    next.open();
    next.receive(ready(2n, 10n, false, false, false, true));
    await settle();
    expect(state().pending).toMatchObject([{ state: "failed" }]);
    await engine.retrySend(state().pending[0]?.id ?? 0n);
    expect(next.sent.at(-1)).toMatchObject(asked);
    next.receive(
      event(11n, "user", { actorId: 2n, text: "why?", replyTo: 5n }),
    );
    published();
    expect(state().pending).toEqual([]);
  });

  it("refuses quotes that were not asked for or are malformed", async () => {
    const { engine } = await online();
    const quote = {
      cursor: 5,
      role: "assistant",
      bot_id: 1,
      actor_id: 1,
      text: "Hello",
      image_count: 0,
      file_count: 2,
    };
    const answer = (...quotes: unknown[]) => {
      route("POST", "/api/chat/quotes", 200, JSON.stringify({ quotes }));
      return engine.quotes(1n, [5n, 6n]);
    };
    await expect(answer(quote)).resolves.toEqual([
      {
        cursor: 5n,
        role: "assistant",
        botId: 1n,
        text: "Hello",
        imageCount: 0,
        fileCount: 2,
      },
    ]);
    expect(calls.at(-1)?.body).toBe('{"session_id":1,"cursors":[5,6]}');
    for (const wrong of [
      [quote, quote],
      [{ ...quote, cursor: 7 }],
      [{ ...quote, role: "system" }],
      [{ ...quote, text: "a".repeat(301) }],
    ]) {
      await expect(answer(...wrong)).rejects.toMatchObject({ code: "invalid" });
    }
  });

  it("tells which answers of bots stand right below their question", async () => {
    const { engine } = await online();
    const [above, apart] = ["ab".repeat(16), "cd".repeat(16)];
    const of = (id: string, adjacent: unknown) => ({
      id,
      reply_to: "ef".repeat(16),
      adjacent,
      excerpt: "Which trail?",
    });
    const answer = (...replies: unknown[]) => {
      route("POST", "/api/chat/quotes", 200, JSON.stringify({ replies }));
      return engine.adjacent(1n, [above, apart]);
    };
    await expect(answer(of(above, true), of(apart, false))).resolves.toEqual(
      new Set([above]),
    );
    expect(calls.at(-1)?.body).toBe(
      JSON.stringify({ session_id: 1, replies: [above, apart] }),
    );
    for (const wrong of [
      [of(above, true), of(above, true)],
      [of("12".repeat(16), true)],
      [of(above, "yes")],
    ])
      await expect(answer(...wrong)).rejects.toMatchObject({ code: "invalid" });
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
    published();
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
    published();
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
    published();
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
    published();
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
    published();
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
    published();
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

  it("requires a positive exact bot ID and a confirmed deletion", async () => {
    const path = "/api/bots/delete";
    for (const id of [0, -1, 1.5, Number.MAX_SAFE_INTEGER + 1]) {
      await expect(deleteBot(KEY, id)).rejects.toMatchObject({
        code: "invalid",
      });
    }
    expect(calls).toEqual([]);
    route("POST", path, 200, `{"ok":false}`);
    await expect(deleteBot(KEY, 8)).rejects.toMatchObject({ code: "invalid" });
    route("POST", path, 409, `{"error":"conflict"}`);
    await expect(deleteBot(KEY, 8)).rejects.toMatchObject({
      status: 409,
      code: "conflict",
    });
    route("POST", path, 200, `{"ok":true}`);
    await deleteBot(KEY, 8);
    expect(calls.at(-1)).toEqual({
      method: "POST",
      url: path,
      authorization: `Bearer ${KEY}`,
      body: `{"bot_id":8}`,
    });
  });

  it("shows a renamed bot after a profile change without changing its chat", async () => {
    const { state, socket } = await online();
    const chat = state().tree?.chats[0];
    route("GET", "/api/bots", 200, `[{"id":1,"name":"Scout","session_id":1}]`);
    socket.receive(event(1n, "bot_profile_changed", { sessionId: 0n }));
    await settle();
    expect(state().bots).toEqual([{ id: 1, name: "Scout", sessionId: 1n }]);
    expect(state().tree?.chats[0]).toEqual(chat);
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

  it("closes malformed streams without retrying a protocol violation", async () => {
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
      expect(state().error).toBe(MESSAGES.invalid);
      await vi.advanceTimersByTimeAsync(RETRY_BASE_MS);
      expect(FakeSocket.sockets).toHaveLength(1);
      engine.stop();
    }
  });

  it("keeps trying after a protocol violation, and at once when used again", async () => {
    const { state, socket } = await online();
    socket.raw("text");
    expect(state()).toMatchObject({ status: "offline", mismatches: 1 });
    // A call meanwhile meets the same engine; it must not spoil the retry.
    void listDevices(KEY).catch(() => undefined);

    await vi.advanceTimersByTimeAsync(RPC_RETRY_MAX);
    const second = latest();
    expect(second).not.toBe(socket);
    second.open();
    second.raw("text");
    expect(state()).toMatchObject({ status: "offline", mismatches: 2 });

    window.dispatchEvent(new Event("focus"));
    const third = latest();
    expect(third).not.toBe(second);
    third.open();
    third.receive(ready(2n, 0n));
    await settle();
    expect(state()).toMatchObject({
      status: "online",
      error: null,
      mismatches: 0,
    });
    // The retry that was due is not made any more.
    const { length } = FakeSocket.sockets;
    third.receive(event(1n, "user"));
    await vi.advanceTimersByTimeAsync(RETRY_BASE_MS);
    expect(FakeSocket.sockets).toHaveLength(length);
    expect(third.closed).toBe(false);
  });

  it("comes back by itself from an outage longer than a catch-up may take", async () => {
    const { state, socket } = await online([event(1n, "user")]);
    socket.end();
    for (let second = 0; second < 300; second += 1) {
      await vi.advanceTimersByTimeAsync(1_000);
      if (!latest().closed) latest().end();
    }
    expect(state()).toMatchObject({
      status: "offline",
      error: MESSAGES.unreachable,
    });
    const { length } = FakeSocket.sockets;
    while (FakeSocket.sockets.length === length)
      await vi.advanceTimersByTimeAsync(1_000);
    latest().open();
    latest().receive(ready(2n, 1n));
    await settle();
    expect(state()).toMatchObject({ status: "online", error: null });
  });

  it.each(["online", "focus", "pageshow", "visibilitychange"])(
    "checks a connection that says it is open on %s",
    async (type) => {
      const { state, socket } = await online();
      const target = type === "visibilitychange" ? document : window;
      target.dispatchEvent(new Event(type));
      expect(socket.sent.at(-1)?.case).toBe("ping");
      // Nothing answers: the computer slept and the connection is gone.
      await vi.advanceTimersByTimeAsync(5_000);
      expect(state().status).toBe("offline");
      target.dispatchEvent(new Event(type));
      latest().open();
      latest().receive(ready(2n, 0n));
      await settle();
      expect(state().status).toBe("online");
    },
  );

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
    expect(socket.sent).toHaveLength(2);
  });

  it("sends decisions and shows refusals without changing events", async () => {
    const { engine, state, socket } = await online([
      event(1n, "approval_requested"),
    ]);
    engine.decide(1n, false);
    const decision = socket.frames.at(-1);
    expect(decision?.id).toBeGreaterThan(1);
    expect(socket.sent.at(-1)).toMatchObject({
      case: "decide",
      value: { approvalId: 1n, approve: false },
    });
    socket.receive(failure("conflict"), decision?.id);
    await settle();
    expect(state().error).toBe(MESSAGES.conflict);
    expect(state().events).toHaveLength(1);
    expect(state().status).toBe("online");
  });
});

describe("pending messages", () => {
  const pending = (state: () => Snapshot) =>
    state().pending.map(({ text, state: now }) => [text, now]);
  const said = (state: () => Snapshot) =>
    state().events.flatMap(({ kind, text }) => (kind === "user" ? [text] : []));
  const mine = (cursor: bigint, text: string, sessionId = 1n) =>
    event(cursor, "user", { actorId: 2n, sessionId, text });

  /** The connection breaks and comes back, replaying `replay`. */
  async function reconnect(socket: FakeSocket, replay: Payload[], end: bigint) {
    socket.end();
    await vi.advanceTimersByTimeAsync(RETRY_BASE_MS);
    const next = latest();
    expect(next).not.toBe(socket);
    next.open();
    for (const payload of replay) next.receive(payload);
    next.receive(ready(2n, end));
    await settle();
    return next;
  }

  it("shows a message at once and swaps it for its event in one update", async () => {
    const { engine, state, socket } = await online();
    expect(engine.send(1n, " hello\n")).toBe(true);
    expect(pending(state)).toEqual([[" hello\n", "sending"]]);
    const [sent] = state().pending;

    // Every update holds the message exactly once, also those in between.
    const shown: number[] = [];
    engine.subscribe(() => {
      shown.push(state().pending.length + said(state).length);
    });
    published();
    socket.receive(event(1n, "ai_delta", { text: "x" }));
    socket.receive(mine(2n, " hello\n"));
    socket.receive(event(3n, "ai_started"));
    published();
    expect(new Set(shown)).toEqual(new Set([1]));
    expect(said(state)).toEqual([" hello\n"]);
    expect(state().confirmed.get("2")).toBe(String(sent?.id));
  });

  it("matches the same text twice, and never another device's or chat's", async () => {
    const { engine, state, socket } = await online();
    engine.send(1n, "hi");
    engine.send(1n, "hi");
    const [first, second] = state().pending;
    socket.receive(event(1n, "user", { actorId: 9n, text: "hi" }));
    socket.receive(mine(2n, "hi", 5n));
    published();
    expect(state().pending).toHaveLength(2);

    socket.receive(mine(3n, "hi"));
    published();
    expect(state().pending).toEqual([second]);
    socket.receive(mine(4n, "hi"));
    published();
    expect(state().pending).toEqual([]);
    expect(state().confirmed).toEqual(
      new Map([
        ["3", String(first?.id)],
        ["4", String(second?.id)],
      ]),
    );
  });

  it("matches a message stored after a later one, as a command waiting for a reply is", async () => {
    const { engine, state, socket } = await online();
    engine.send(1n, "/run uptime");
    engine.send(1n, "and then?");
    socket.receive(mine(1n, "and then?"));
    published();
    expect(pending(state)).toEqual([["/run uptime", "sending"]]);
    socket.receive(mine(2n, "/run uptime"));
    published();
    expect(pending(state)).toEqual([]);
  });

  it("keeps a message through a lost connection, and finds it in the replay", async () => {
    const { engine, state, socket } = await online();
    engine.send(1n, "got through");
    engine.send(1n, "got lost");
    socket.end();
    expect(pending(state)).toEqual([
      ["got through", "sending"],
      ["got lost", "sending"],
    ]);
    const next = await reconnect(socket, [mine(1n, "got through")], 1n);
    expect(said(state)).toEqual(["got through"]);
    expect(state().pending).toMatchObject([
      { text: "got lost", state: "failed", problem: MESSAGES.unconfirmed },
    ]);
    // Never on its own.
    expect(next.sent.filter(({ case: kind }) => kind === "sendChat")).toEqual(
      [],
    );
    // It was only late.
    next.receive(mine(2n, "got lost"));
    published();
    expect(pending(state)).toEqual([]);
    expect(said(state)).toEqual(["got through", "got lost"]);
  });

  it("does not call a command lost while the reply it waits for goes on", async () => {
    const { engine, state, socket } = await online([event(1n, "ai_started")]);
    engine.send(1n, "/run uptime");
    const next = await reconnect(socket, [], 1n);
    expect(pending(state)).toEqual([["/run uptime", "sending"]]);
    await reconnect(next, [event(2n, "assistant")], 2n);
    expect(pending(state)).toEqual([["/run uptime", "failed"]]);
  });

  it("sends a failed message again only when asked, as the newest", async () => {
    const { engine, state, socket } = await online();
    const override = { provider: "codex", model: "" } as const;
    engine.send(1n, "again", override);
    socket.end();
    const [lost] = state().pending;
    const next = await reconnect(socket, [], 0n);
    engine.send(1n, "newer");
    await expect(engine.retrySend(lost?.id ?? 0n)).resolves.toBe(true);
    expect(next.sent.at(-1)).toMatchObject({
      case: "sendChat",
      value: { text: "again", modelOverride: { provider: "codex" } },
    });
    expect(pending(state)).toEqual([
      ["newer", "sending"],
      ["again", "sending"],
    ]);
    // Neither one on its way nor one that is gone.
    const { length } = next.sent;
    await expect(engine.retrySend(lost?.id ?? 0n)).resolves.toBe(false);
    engine.discardSend(lost?.id ?? 0n);
    expect(next.sent).toHaveLength(length);
    expect(state().pending).toHaveLength(2);
  });

  it("uploads the images of a retry again, unless its event comes first", async () => {
    route("POST", "/api/chat/images", 200, `{"id":"${"b".repeat(32)}"}`);
    const { engine, state, socket } = await online();
    let next = socket;
    const back = async () => {
      next.end();
      await vi.advanceTimersByTimeAsync(RETRY_BASE_MS);
      next = latest();
      next.open();
      next.receive(ready(2n, latest().cursor, false, true));
      await settle();
    };
    await back();
    const image = {
      image: new Blob(["png"], { type: "image/png" }),
      url: "data:image/png;base64,YQ==",
    };
    engine.send(1n, "", undefined, imagesOf(["a".repeat(32)], [image]));
    await back();
    expect(state().pending).toMatchObject([
      { state: "failed", images: [image], imageCount: 1 },
    ]);
    const id = state().pending[0]?.id ?? 0n;
    const retried = engine.retrySend(id);
    expect(pending(state)).toEqual([["", "sending"]]);
    await settle();
    await expect(retried).resolves.toBe(true);
    expect(next.sent.at(-1)).toMatchObject({
      case: "sendChat",
      value: { imageIds: ["b".repeat(32)] },
    });

    await back();
    const late = engine.retrySend(id);
    next.receive(event(1n, "user", { actorId: 2n, imageCount: 1 }));
    await settle();
    await expect(late).resolves.toBe(false);
    expect(next.sent.some(({ case: kind }) => kind === "sendChat")).toBe(false);
    published();
    expect(state().pending).toEqual([]);
  });

  it("fails the one message a refusal can be about, and says why", async () => {
    const { engine, state, socket } = await online();
    engine.send(1n, "refused");
    socket.receive(failure("invalid"));
    await settle();
    expect(state().pending).toMatchObject([
      { text: "refused", state: "failed", problem: MESSAGES.invalid },
    ]);
    // Told there, and only there.
    expect(state().error).toBeNull();
    engine.discardSend(state().pending[0]?.id ?? 0n);
    expect(state().pending).toEqual([]);
  });

  it("attributes out-of-order receipts to exactly their message, never another action", async () => {
    const { engine, state, socket } = await online();
    engine.send(1n, "one");
    const one = socket.frames.at(-1)?.id;
    engine.decide(7n, true);
    const decision = socket.frames.at(-1)?.id;
    engine.send(5n, "two");
    const two = socket.frames.at(-1)?.id;
    socket.receive(failure("limited"), two);
    await settle();
    expect(pending(state)).toEqual([
      ["one", "sending"],
      ["two", "failed"],
    ]);
    expect(state().pending[1]?.problem).toBe(MESSAGES.limited);
    expect(state().error).toBeNull();
    socket.receive({ case: "ok", value: create(RpcOkSchema) }, one);
    await settle();
    // An acceptance receipt is not the durable user event.
    expect(pending(state)).toEqual([
      ["one", "sending"],
      ["two", "failed"],
    ]);
    socket.receive(failure("conflict"), decision);
    await settle();
    expect(state().error).toBe(MESSAGES.conflict);
    socket.receive(mine(1n, "one"));
    published();
    expect(pending(state)).toEqual([["two", "failed"]]);
    expect(state().error).toBe(MESSAGES.conflict);
  });

  it("reports a stored command's refusal without blaming a later message", async () => {
    const { engine, state, socket } = await online();
    engine.send(1n, "/run uptime");
    const command = socket.frames.at(-1)?.id;
    socket.receive(mine(1n, "/run uptime"));
    published();
    engine.send(1n, "on its way");
    const later = socket.frames.at(-1)?.id;
    socket.receive(failure("unavailable"), command);
    await settle();
    expect(pending(state)).toEqual([["on its way", "sending"]]);
    expect(state().error).toBe(MESSAGES.unavailable);
    socket.receive(failure("invalid"), later);
    await settle();
    expect(pending(state)).toEqual([["on its way", "failed"]]);
  });

  it("ignores receipts from an obsolete socket and never resends an accepted action", async () => {
    const { engine, state, socket } = await online();
    engine.send(1n, "accepted");
    const accepted = socket.frames.at(-1)?.id;
    socket.receive({ case: "ok", value: create(RpcOkSchema) }, accepted);
    await settle();
    const next = await reconnect(socket, [mine(1n, "accepted")], 1n);
    socket.receive(failure("invalid"), accepted);
    await settle();
    expect(state().pending).toEqual([]);
    expect(state().error).toBeNull();
    expect(next.sent.some((payload) => payload.case === "sendChat")).toBe(
      false,
    );
  });

  it("keeps a refused decision visible while later messages succeed", async () => {
    const { engine, state, socket } = await online();
    engine.decide(7n, true);
    const decision = socket.frames.at(-1)?.id;
    engine.send(1n, "with it");
    socket.receive(failure("conflict"), decision);
    await settle();
    socket.receive(mine(1n, "with it"));
    engine.send(1n, "later");
    socket.receive(mine(2n, "later"));
    published();
    expect(state().error).toBe(MESSAGES.conflict);
    await engine.renameNode(3, "");
    engine.send(1n, "latest");
    socket.receive(mine(3n, "latest"));
    published();
    expect(state().error).toBe(MESSAGES.nodeName);
  });

  it("forgets them with the pairing", async () => {
    const { engine, state } = await online();
    engine.send(1n, "private");
    engine.disconnect();
    expect(state().pending).toEqual([]);
    expect(state().confirmed.size).toBe(0);
  });
});

describe("messages taken back", () => {
  const cursors = (state: () => Snapshot) =>
    state().events.map(({ cursor }) => Number(cursor));
  const rewound = (cursor: bigint, text: string) =>
    event(cursor, "chat_rewound", { text });

  it("drops what it held of that chat alone, but an approval that still waits", async () => {
    const { state, socket } = await online([
      event(1n, "approval_requested", { approvalId: 1n }),
      event(2n, "approval_requested", { approvalId: 2n }),
      event(3n, "approval_approved", { approvalId: 2n }),
      event(4n, "user"),
      event(5n, "user", { sessionId: 2n }),
      event(6n, "ai_started", { text: "4" }),
      event(7n, "approval_requested", { approvalId: 3n }),
      event(8n, "ai_cancelled"),
    ]);
    route(
      "GET",
      "/api/chat/tree",
      200,
      treeReply([
        chatRow(1, {
          last_message: {
            cursor: 1,
            kind: "user",
            bot_id: 1,
            actor_id: 1,
            created_at_ms: 0,
            text: "What is left",
          },
        }),
      ]),
    );
    socket.receive(rewound(9n, "4:2"));
    expect(cursors(state)).toEqual([1, 5, 9]);
    await settle();
    expect(state().tree?.chats[0]?.lastMessage?.text).toBe("What is left");

    socket.receive(event(10n, "user", { text: "again" }));
    socket.receive(event(11n, "chat_restored", { text: "9" }));
    expect(cursors(state)).toEqual([1, 5, 11]);
  });

  it("takes a message back with what it knows of the log, and waits for the log to tell", async () => {
    const { engine, state, socket } = await online([
      event(4n, "user"),
      event(6n, "user", { sessionId: 2n }),
    ]);
    const image = "a".repeat(32);
    const file = {
      id: "b".repeat(32),
      name: "plan.csv",
      type: "csv",
      bytes: 12,
      truncated: false,
    };
    const answer = (reply: unknown) => {
      route("POST", "/api/chat/rewind", 200, JSON.stringify(reply));
    };
    const reply = { id: 9, images: [{ id: image }], files: [file] };
    answer(reply);
    const done = vi.fn();
    const rewinding = engine.rewind(1n, 4n).then((result) => {
      done();
      return result;
    });
    await settle();
    expect(calls.at(-1)?.body).toBe('{"session_id":1,"cursor":4,"seen":6}');
    expect(done).not.toHaveBeenCalled();
    socket.receive(rewound(9n, "4:1"));
    await expect(rewinding).resolves.toEqual({
      id: 9n,
      images: [{ id: image }],
      files: [file],
    });
    expect(cursors(state)).toEqual([6, 9]);

    for (const wrong of [
      { ...reply, id: 4 },
      { ...reply, images: [{ id: "short" }] },
      { ...reply, images: [{ id: file.id }] },
      { ...reply, files: [{ ...file, type: "exe" }] },
    ]) {
      answer(wrong);
      await expect(engine.rewind(1n, 4n)).rejects.toMatchObject({
        code: "invalid",
      });
    }
    route("POST", "/api/chat/rewind", 409, '{"error":"conflict"}');
    await expect(engine.rewind(1n, 4n)).rejects.toMatchObject({
      code: "conflict",
    });
    expect(state().error).toBeNull();
  });

  it("does not leave a message sending that was taken back before it was heard of", async () => {
    const { engine, state, socket } = await online([event(1n, "user")]);
    engine.send(1n, "lost");
    engine.send(2n, "elsewhere");
    socket.receive(rewound(5n, "1:2"));
    engine.send(1n, "after");
    socket.receive(event(6n, "user", { actorId: 2n, text: "after" }));
    await vi.advanceTimersByTimeAsync(TAKEN_BACK_MS);
    expect(state().pending.map(({ text, state: now }) => [text, now])).toEqual([
      ["lost", "failed"],
      ["elsewhere", "sending"],
    ]);
  });

  it("opens a fork once the tree holds it, and tells where it comes from", async () => {
    const { engine, state } = await online([event(4n, "user")]);
    route("POST", "/api/chat/fork", 200, '{"id":8}');
    route(
      "GET",
      "/api/chat/tree",
      200,
      treeReply([
        chatRow(1, { connected: true }),
        chatRow(8, { fork: { chat_id: 1, cursor: 4, end: 12 } }),
      ]),
    );
    const forking = engine.fork(1n, 0n);
    await settle();
    await expect(forking).resolves.toBe(8n);
    expect(state().tree?.chats).toMatchObject([
      { id: 1, connected: true },
      { id: 8, fork: { chatId: 1, cursor: 4n, end: 12n } },
    ]);

    route("GET", "/api/chat/tree", 200, treeReply([chatRow(1, { fork: 1 })]));
    await expect(loadTree(KEY)).rejects.toMatchObject({ code: "invalid" });
  });

  it("offers it only for an engine that knows it", async () => {
    vi.mocked(loadKey).mockResolvedValue(KEY);
    const { result } = renderHook(useEngine);
    await act(settle);
    const socket = latest();
    act(() => {
      socket.open();
      socket.receive(ready(2n, latest().cursor));
    });
    expect(result.current.branches).toBeNull();
    act(() => {
      socket.end();
    });
    await act(() => vi.advanceTimersByTimeAsync(RETRY_BASE_MS));
    act(() => {
      latest().open();
      latest().receive(
        ready(2n, latest().cursor, false, false, false, false, true),
      );
    });
    expect(result.current.branches).not.toBeNull();
  });
});

describe("read marks", () => {
  /** Domain marks, after their typed RPC mapping. */
  const told = () =>
    rpcCall.mock.calls.flatMap(([request]) =>
      request.case !== "markRead"
        ? []
        : [
            request.value.room === ""
              ? {
                  chat: Number(request.value.chat),
                  cursor: Number(request.value.cursor),
                }
              : {
                  room: request.value.room,
                  count: Number(request.value.count),
                },
          ],
    );

  async function pause() {
    await vi.advanceTimersByTimeAsync(READ_DELAY_MS);
    await settle();
  }

  async function resume() {
    await vi.advanceTimersByTimeAsync(RETRY_BASE_MS);
    latest().open();
    latest().receive(ready(2n, latest().cursor));
    await settle();
  }

  function mark(cursor: bigint, text: string): Payload {
    return event(cursor, "chat_read", { sessionId: 0n, botId: 0n, text });
  }

  const accepted = (): RpcFrame["payload"] => ({
    case: "ok",
    value: create(RpcOkSchema),
  });

  it("sends the furthest mark of each chat and room, never one twice", async () => {
    const { engine, state } = await online();
    const updates = vi.fn();
    engine.subscribe(updates);
    engine.markRead({ chat: 1, cursor: 5n });
    engine.markRead({ chat: 1, cursor: 9n });
    engine.markRead({ chat: 1, cursor: 7n });
    engine.markRead({ room: "a:b", count: 3 });
    expect(told()).toEqual([]);
    await pause();
    await pause();
    expect(told()).toEqual([
      { chat: 1, cursor: 9 },
      { room: "a:b", count: 3 },
    ]);

    engine.markRead({ chat: 1, cursor: 9n });
    engine.markRead({ room: "a:b", count: 2 });
    await pause();
    expect(told()).toHaveLength(2);
    engine.markRead({ chat: 1, cursor: 10n });
    await pause();
    expect(told().at(-1)).toEqual({ chat: 1, cursor: 10 });
    expect(updates).not.toHaveBeenCalled();
    expect(state().error).toBeNull();
    expect(calls.some(({ url }) => url === "/api/chat/read")).toBe(false);
  });

  it("has one request under way at a time", async () => {
    const { engine } = await online();
    let answer: (reply: RpcFrame["payload"]) => void = () => undefined;
    rpcCall.mockReturnValueOnce(
      new Promise((resolve) => {
        answer = resolve;
      }),
    );
    engine.markRead({ chat: 1, cursor: 5n });
    await pause();
    engine.markRead({ chat: 1, cursor: 5n });
    engine.markRead({ chat: 1, cursor: 6n });
    engine.markRead({ chat: 1, cursor: 8n });
    await pause();
    expect(told()).toEqual([{ chat: 1, cursor: 5 }]);
    answer(accepted());
    await settle();
    await pause();
    expect(told()).toEqual([
      { chat: 1, cursor: 5 },
      { chat: 1, cursor: 8 },
    ]);
  });

  it("does not tell what the log already says, and shows it for rooms", async () => {
    const { engine, state, socket } = await online();
    engine.markRead({ chat: 1, cursor: 5n });
    engine.markRead({ room: "a:b", count: 3 });
    socket.receive(mark(6n, "chat:1:5"));
    socket.receive(mark(7n, "room:a:b:4"));
    published();
    await pause();
    expect(told()).toEqual([]);
    const { roomReads } = state();
    expect([...roomReads]).toEqual([["a:b", 4]]);

    socket.receive(mark(8n, "room:a:b:2"));
    socket.receive(mark(9n, "room:a:b"));
    socket.receive(event(10n, "assistant"));
    published();
    expect(state().roomReads).toBe(roomReads);
  });

  it.each(["visibilitychange", "pagehide"])(
    "flushes waiting marks over RPC on %s, independently of the live socket",
    async (type) => {
      const { engine, socket } = await online();
      engine.markRead({ chat: 1, cursor: 5n });
      await pause();
      let answer: (reply: RpcFrame["payload"]) => void = () => undefined;
      rpcCall.mockReturnValueOnce(
        new Promise((resolve) => {
          answer = resolve;
        }),
      );
      engine.markRead({ chat: 1, cursor: 6n });
      engine.markRead({ room: "a:b", count: 3 });

      const hides = type === "visibilitychange";
      const visibility = vi.spyOn(document, "visibilityState", "get");
      document.documentElement.dataset["croffleIos"] = "true";
      onTestFinished(() => {
        visibility.mockRestore();
        document.documentElement.removeAttribute("data-croffle-ios");
      });
      visibility.mockReturnValue(hides ? "hidden" : "visible");
      (hides ? document : window).dispatchEvent(new Event(type));
      expect(told().at(-1)).toEqual({ chat: 1, cursor: 6 });
      expect(socket.closed).toBe(hides);
      expect(closeRpc).not.toHaveBeenCalledWith(KEY);

      engine.markRead({ chat: 1, cursor: 7n });
      answer(accepted());
      await settle();
      if (hides) {
        expect(told()).toEqual([
          { chat: 1, cursor: 5 },
          { chat: 1, cursor: 6 },
        ]);
        expect(FakeSocket.sockets).toHaveLength(1);
        visibility.mockReturnValue("visible");
        document.dispatchEvent(new Event("visibilitychange"));
        latest().open();
        latest().receive(ready(2n, latest().cursor));
        await pause();
        await pause();
      }
      expect(told().slice(0, 2)).toEqual([
        { chat: 1, cursor: 5 },
        { chat: 1, cursor: 6 },
      ]);
      expect(told().slice(2)).toEqual(
        expect.arrayContaining([
          { room: "a:b", count: 3 },
          { chat: 1, cursor: 7 },
        ]),
      );
      expect(told()).toHaveLength(4);
    },
  );

  it("sends what was read offline once it is back online", async () => {
    const { engine, socket } = await online();
    socket.end();
    engine.markRead({ chat: 1, cursor: 5n });
    await pause();
    expect(told()).toEqual([]);
    await resume();
    await pause();
    expect(told()).toEqual([{ chat: 1, cursor: 5 }]);
  });

  it("sends a failed mark again after the next Ready, not before", async () => {
    rpcCall.mockRejectedValueOnce(new RpcError("unavailable"));
    const { engine, state, socket } = await online();
    engine.markRead({ chat: 1, cursor: 5n });
    await pause();
    await pause();
    expect(told()).toHaveLength(1);
    expect(state().error).toBeNull();
    socket.end();
    await resume();
    await pause();
    await pause();
    expect(told()).toEqual([
      { chat: 1, cursor: 5 },
      { chat: 1, cursor: 5 },
    ]);
  });

  it("sends a mark whose request broke only after reconnect", async () => {
    const { engine, socket } = await online();
    let fail: (reason: Error) => void = () => undefined;
    rpcCall.mockReturnValueOnce(
      new Promise((_, reject) => {
        fail = reject;
      }),
    );
    engine.markRead({ chat: 1, cursor: 5n });
    await pause();
    socket.end();
    await resume();
    await pause();
    expect(told()).toHaveLength(1);
    fail(new RpcError("unavailable"));
    await settle();
    await pause();
    expect(told()).toEqual([
      { chat: 1, cursor: 5 },
      { chat: 1, cursor: 5 },
    ]);
  });

  it.each(["not_found", "invalid", "forbidden"])(
    "does not retry a mark refused as %s or block other chats",
    async (code) => {
      rpcCall.mockRejectedValueOnce(new RpcError(code));
      const { engine, state, socket } = await online();
      engine.markRead({ chat: 9, cursor: 5n });
      await pause();
      engine.markRead({ chat: 2, cursor: 6n });
      await pause();
      socket.end();
      await resume();
      await pause();
      expect(told()).toEqual([
        { chat: 9, cursor: 5 },
        { chat: 2, cursor: 6 },
      ]);
      expect(state().error).toBeNull();
    },
  );

  it("forgets the pairing when RPC authentication is revoked", async () => {
    rpcCall.mockRejectedValueOnce(new RpcError("unauthorized"));
    const { engine, state } = await online();
    engine.markRead({ chat: 1, cursor: 5n });
    await pause();
    expect(state().status).toBe("unpaired");
    expect(closeRpc).toHaveBeenCalledWith(KEY);
  });

  it("forgets marks and closes RPC with the pairing", async () => {
    const { engine } = await online();
    engine.markRead({ chat: 1, cursor: 5n });
    engine.disconnect();
    engine.markRead({ chat: 1, cursor: 6n });
    await pause();
    engine.pair(TOKEN);
    await settle();
    latest().open();
    latest().receive(ready(2n, latest().cursor));
    await pause();
    expect(told()).toEqual([]);
    expect(closeRpc).toHaveBeenCalledWith(KEY);
  });

  it("closes RPC on unmount but not when only the live stream reconnects", async () => {
    const { engine, socket } = await online();
    socket.end();
    expect(closeRpc).not.toHaveBeenCalledWith(KEY);
    await resume();
    engine.stop();
    expect(closeRpc).toHaveBeenCalledWith(KEY);
  });
});

describe("publishing live events", () => {
  const cursorsOf = ({ events }: Snapshot) => events.map((item) => item.cursor);

  /** Every snapshot `engine` shows from now on. */
  function watch(engine: EngineClient): Snapshot[] {
    const shown: Snapshot[] = [];
    onTestFinished(
      engine.subscribe(() => {
        shown.push(engine.getSnapshot());
      }),
    );
    return shown;
  }

  it("shows a lone event at once, and never again", async () => {
    const { engine, socket } = await online();
    const shown = watch(engine);
    socket.receive(event(1n, "user"));
    expect(shown.map(cursorsOf)).toEqual([[1n]]);
    published();
    expect(shown).toHaveLength(1);
    socket.receive(event(2n, "user"));
    expect(shown.map(cursorsOf)).toEqual([[1n], [1n, 2n]]);
  });

  it("shows a burst in a few steps, whole and in order", async () => {
    const { engine, socket } = await online();
    const shown = watch(engine);
    const all = Array.from({ length: 200 }, (_, index) => BigInt(index + 1));
    for (const cursor of all) {
      socket.receive(event(cursor, "result"));
    }
    vi.advanceTimersByTime(200);
    expect(shown.map((snapshot) => snapshot.events.length)).toEqual([1, 200]);
    expect(shown.map(cursorsOf).at(-1)).toEqual(all);

    // Streaming text still uses the shorter window.
    published();
    shown.length = 0;
    for (const cursor of all) {
      socket.receive(event(cursor + 200n, "ai_delta", { text: "a" }));
      vi.advanceTimersByTime(5);
    }
    published();
    expect(shown.length).toBeGreaterThan(10);
    expect(shown.length).toBeLessThanOrEqual(1000 / PUBLISH_MS + 1);
    expect(shown.at(-1)?.events).toHaveLength(400);
  });

  it("shows progress through repeated calls 100 ms to run and 70 ms apart", async () => {
    const { engine, socket } = await online();
    const shown = watch(engine);
    const all = Array.from({ length: 12 }, (_, index) => BigInt(index + 1));
    for (const cursor of all) {
      const call = cursor % 2n === 1n;
      if (cursor !== 1n) vi.advanceTimersByTime(call ? 70 : 100);
      socket.receive(event(cursor, call ? "ai_tool" : "result"));
    }
    // The last result arrives at 950 ms. It needs no further event to show.
    expect(shown.map(cursorsOf)).toEqual(
      [1, 3, 5, 7, 10].map((count) => all.slice(0, count)),
    );
    vi.advanceTimersByTime(50);
    expect(shown.map(cursorsOf).at(-1)).toEqual(all);
    vi.advanceTimersByTime(200);
    expect(shown).toHaveLength(6);
  });

  it("shows the first call after text at once and batches its screen activity", async () => {
    const { engine, socket } = await online();
    socket.receive(event(1n, "ai_delta", { text: "Hi" }));
    socket.receive(event(2n, "ai_boundary", { text: "2" }));
    const shown = watch(engine);
    socket.receive(event(3n, "ai_tool", { text: "/browser screenshot" }));
    expect(shown.map(cursorsOf)).toEqual([[1n, 2n, 3n]]);
    vi.advanceTimersByTime(70);
    socket.receive(event(4n, "ai_screen"));
    vi.advanceTimersByTime(100);
    socket.receive(event(5n, "result"));
    expect(shown).toHaveLength(1);
    vi.advanceTimersByTime(30);
    expect(shown.map(cursorsOf).at(-1)).toEqual([1n, 2n, 3n, 4n, 5n]);
  });

  it.each([
    "ai_delta",
    "user",
    "ask_requested",
    "approval_requested",
    "result", // An approval's outcome, not an automatic tool step.
    "error",
    "assistant",
    "ai_failed",
    "ai_cancelled",
  ])("flushes pending tools immediately with %s, once", async (kind) => {
    const { engine, socket } = await online();
    socket.receive(event(1n, "ai_tool"));
    const shown = watch(engine);
    vi.advanceTimersByTime(10);
    socket.receive(event(2n, "result"));
    socket.receive(event(2n, "result"));
    expect(shown).toHaveLength(0);
    const approvalId = kind === "result" ? 1n : 0n;
    socket.receive(event(3n, kind, { approvalId }));
    expect(shown.map(cursorsOf)).toEqual([[1n, 2n, 3n]]);
    vi.advanceTimersByTime(200);
    expect(shown).toHaveLength(1);
  });

  it("leaves the page free between renders that take longer than the window", async () => {
    const { engine, state, socket } = await online();
    const unmount = engine.subscribe(() => {
      // As React does: it renders after the listeners, before the next event.
      queueMicrotask(() => {
        vi.advanceTimersByTime(4 * PUBLISH_MS);
      });
    });
    socket.receive(event(1n, "user"));
    await Promise.resolve();
    await Promise.resolve();
    unmount();
    socket.receive(event(2n, "user"));
    expect(cursorsOf(state())).toEqual([1n]);
    published();
    expect(cursorsOf(state())).toEqual([1n, 2n]);
  });

  it("shows pending events with any other change, and only once", async () => {
    const { engine, socket } = await online();
    socket.receive(event(1n, "user"));
    engine.decide(7n, true);
    const decision = socket.frames.at(-1)?.id;
    const shown = watch(engine);
    socket.receive(event(2n, "user"));
    expect(shown).toEqual([]);
    socket.receive(failure("conflict"), decision);
    await settle();
    expect(shown).toHaveLength(1);
    expect(shown[0]).toMatchObject({ error: MESSAGES.conflict });
    expect(shown.map(cursorsOf)).toEqual([[1n, 2n]]);
    published();
    expect(shown).toHaveLength(1);
  });

  it("keeps pending events when the connection is lost, and resumes after them", async () => {
    const { engine, socket } = await online();
    socket.receive(event(1n, "user"));
    socket.receive(event(2n, "user"));
    // Known already, though not shown yet.
    socket.receive(event(2n, "user"));
    const shown = watch(engine);
    socket.end();
    expect(shown.map(({ status }) => status)).toEqual(["offline"]);
    expect(shown.map(cursorsOf)).toEqual([[1n, 2n]]);
    published();
    expect(shown).toHaveLength(1);

    await vi.advanceTimersByTimeAsync(RETRY_BASE_MS);
    latest().open();
    expect(latest().sent[0]).toMatchObject({ value: { cursor: 0n } });
    expect(latest().sent[1]).toMatchObject({
      case: "subscribe",
      value: { after: 2n },
    });
  });

  it.each(["user", "ai_tool"])(
    "shows pending %s events as it stops, and nothing after",
    async (kind) => {
      const { engine, socket } = await online();
      socket.receive(event(1n, kind));
      socket.receive(event(2n, kind));
      const shown = watch(engine);
      engine.stop();
      expect(shown.map(cursorsOf)).toEqual([[1n, 2n]]);
      expect(vi.getTimerCount()).toBe(0);
    },
  );

  it("carries no pending event or alert over to another pairing or none", async () => {
    const { engine, state, socket } = await online();
    const notify = vi.fn();
    onTestFinished(subscribeLiveNotifications(notify));
    socket.receive(event(1n, "user"));
    route(
      "POST",
      "/api/pair",
      200,
      `{"id":4,"key":"${OTHER_KEY}","kind":"device"}`,
    );
    engine.pair(TOKEN);
    socket.receive(event(2n, "assistant", { text: "for the old pairing" }));
    await settle();
    published();
    expect(state()).toMatchObject({ key: OTHER_KEY, events: [] });

    latest().open("croffle.rpc.v1", 4n);
    latest().receive(ready(4n, 0n));
    latest().receive(event(1n, "assistant", { text: "for this one" }));
    engine.disconnect();
    published();
    expect(state()).toMatchObject({ key: "", events: [] });
    expect(notify).not.toHaveBeenCalled();
  });

  it("starts a fresh tool run after replacing a pairing mid-burst", async () => {
    const { engine, state, socket } = await online();
    route(
      "POST",
      "/api/pair",
      200,
      `{"id":4,"key":"${OTHER_KEY}","kind":"device"}`,
    );
    engine.pair(TOKEN);
    socket.receive(event(1n, "ai_tool"));
    socket.receive(event(2n, "result"));
    await settle();
    latest().open("croffle.rpc.v1", 4n);
    latest().receive(ready(4n, 0n));
    await settle();
    const shown = watch(engine);
    latest().receive(event(3n, "ai_tool"));
    expect(cursorsOf(state())).toEqual([3n]);
    vi.advanceTimersByTime(200);
    expect(shown).toHaveLength(1);
  });

  it("tells of an event only once it shows", async () => {
    const { state, socket } = await online();
    const told: [bigint, bigint[]][] = [];
    onTestFinished(
      subscribeLiveNotifications((cursor) => {
        told.push([cursor, cursorsOf(state())]);
      }),
    );
    socket.receive(event(1n, "approval_requested"));
    expect(told).toEqual([[1n, [1n]]]);
    socket.receive(event(2n, "approval_requested"));
    socket.receive(event(3n, "assistant", { text: "done" }));
    expect(told).toHaveLength(1);
    published();
    expect(told.slice(1)).toEqual([
      [2n, [1n, 2n, 3n]],
      [3n, [1n, 2n, 3n]],
    ]);
  });
});

describe("live notifications", () => {
  function listen() {
    const notify = vi.fn();
    const stop = subscribeLiveNotifications(notify);
    onTestFinished(stop);
    return { notify, stop };
  }

  it("announces each new reply and question once, never an initial or resumed replay", async () => {
    const { notify, stop } = listen();
    const { socket } = await online([
      event(1n, "assistant", { text: "old reply" }),
      event(2n, "ask_requested", { text: "ab".repeat(16) }),
    ]);
    expect(notify).not.toHaveBeenCalled();
    socket.receive(event(3n, "assistant", { text: "new reply" }));
    socket.receive(event(3n, "assistant", { text: "duplicate" }));
    expect(notify.mock.calls).toEqual([[3n]]);

    socket.end();
    await vi.advanceTimersByTimeAsync(RETRY_BASE_MS);
    const next = latest();
    next.open();
    next.receive(event(4n, "assistant", { text: "while offline" }));
    next.receive(event(5n, "ask_requested", { text: "cd".repeat(16) }));
    next.receive(ready(2n, 5n));
    next.receive(event(5n, "ask_requested", { text: "cd".repeat(16) }));
    next.receive(event(6n, "ask_requested", { text: "ef".repeat(16) }));
    published();
    next.receive(event(6n, "ask_requested", { text: "ef".repeat(16) }));
    stop();
    next.receive(event(7n, "assistant", { text: "after opting out" }));
    published();
    expect(notify.mock.calls).toEqual([[3n], [6n]]);
  });

  it("announces a new post in a room, but neither a note nor what only servers need", async () => {
    const { notify } = listen();
    const { socket } = await online();
    for (const [cursor, kind, step] of [
      [1n, "post", "message"],
      [2n, "post", "reply"],
      [3n, "post", "cancel"],
      [4n, "post_note", "note"],
    ] as const) {
      socket.receive({
        case: "event",
        value: create(EventSchema, {
          cursor,
          kind,
          sessionId: 1n,
          text: "words",
          post: create(PostSchema, {
            id: "ab".repeat(16),
            author: "cd".repeat(16),
            roomSeq: cursor,
            step,
          }),
        }),
      });
    }
    published();
    expect(notify.mock.calls).toEqual([[1n], [2n]]);
  });

  it("ignores partial, failed, stopped and blank replies, including an earlier turn's images", async () => {
    const { socket } = await online();
    const { notify } = listen();
    socket.receive(event(1n, "ai_started"));
    socket.receive(event(2n, "ai_delta", { text: "streaming" }));
    socket.receive(event(3n, "assistant_part", { text: "part" }));
    socket.receive(event(4n, "assistant_images", { imageCount: 1 }));
    socket.receive(event(5n, "ai_failed", { text: "unavailable" }));
    socket.receive(event(6n, "ai_started"));
    socket.receive(event(7n, "ai_cancelled"));
    socket.receive(event(8n, "ai_started"));
    socket.receive(event(9n, "assistant", { text: " \n " }));
    published();
    expect(notify).not.toHaveBeenCalled();
    socket.receive(event(11n, "ai_started"));
    socket.receive(event(12n, "assistant_part", { text: "first" }));
    socket.receive(event(13n, "assistant", { text: "last" }));
    published();
    expect(notify.mock.calls).toEqual([[13n]]);
  });

  it("attributes image-only completions to the right bot, chat and turn, even across replay", async () => {
    const { socket } = await online([
      event(1n, "ai_started"),
      event(2n, "assistant_images", { imageCount: 2 }),
      event(3n, "ai_started", { botId: 2n }),
      event(4n, "ai_started", { sessionId: 2n }),
    ]);
    const { notify } = listen();
    socket.receive(event(5n, "assistant", { botId: 2n }));
    socket.receive(event(6n, "assistant", { sessionId: 2n }));
    published();
    expect(notify).not.toHaveBeenCalled();
    socket.receive(event(7n, "assistant"));
    published();
    expect(notify.mock.calls).toEqual([[7n]]);
    socket.receive(event(8n, "ai_started"));
    socket.receive(event(9n, "assistant"));
    socket.receive(event(10n, "ai_started"));
    socket.receive(event(11n, "assistant_images", { imageCount: 1 }));
    published();
    expect(notify).toHaveBeenCalledOnce();
    socket.receive(event(12n, "assistant"));
    published();
    expect(notify).toHaveBeenCalledTimes(2);
  });

  it.each([
    ["approval_requested", "approval_approved", "approval_denied"],
    ["ask_requested", "ask_resolved", "ask_resolved"],
  ])(
    "announces each new %s once, whoever caused it and also from a channel",
    async (kind, taken, refused) => {
      const { notify } = listen();
      const { socket } = await online([
        event(1n, "assignment"),
        event(2n, "ai_started", { text: "1" }),
        event(3n, kind),
        event(4n, kind, { sessionId: 0n }),
      ]);
      expect(notify).not.toHaveBeenCalled();
      socket.receive(event(5n, kind));
      socket.receive(event(5n, kind));
      socket.receive(event(6n, kind, { sessionId: 0n }));
      socket.receive(event(7n, taken));
      socket.receive(event(8n, refused, { sessionId: 0n }));
      published();
      expect(notify.mock.calls).toEqual([[5n], [6n]]);
    },
  );

  it("skips internal and channel work without silencing a group member or a scheduled answer", async () => {
    const { socket } = await online([
      event(1n, "assignment"),
      event(2n, "ai_started", { text: "1" }),
    ]);
    const { notify } = listen();
    socket.receive(event(3n, "user"));
    socket.receive(event(4n, "ai_started", { botId: 2n, text: "3" }));
    socket.receive(event(5n, "assistant", { text: "delegated work" }));
    socket.receive(event(6n, "channel"));
    socket.receive(event(7n, "ai_started", { text: "6" }));
    socket.receive(event(8n, "assistant", { text: "channel answer" }));
    socket.receive(event(9n, "assistant", { sessionId: 0n, text: "no chat" }));
    published();
    expect(notify).not.toHaveBeenCalled();
    socket.receive(event(10n, "assistant", { botId: 2n, text: "group" }));
    socket.receive(event(11n, "scheduled"));
    socket.receive(event(12n, "ai_started", { text: "11" }));
    socket.receive(event(13n, "assistant", { text: "scheduled answer" }));
    socket.receive(event(14n, "job_done"));
    socket.receive(event(15n, "ai_started", { text: "14" }));
    socket.receive(event(16n, "assistant", { text: "command answer" }));
    published();
    expect(notify.mock.calls).toEqual([[10n], [13n], [16n]]);
  });
});

describe("api actions", () => {
  it("uploads an image as its bytes under its type, with the key in the header", async () => {
    const { engine } = await online();
    const image = new Blob(["bytes"], { type: "image/png" });
    route("POST", "/api/chat/images", 200, `{"id":"${"a".repeat(32)}"}`);
    await expect(engine.uploadImage(image)).resolves.toBe("a".repeat(32));
    expect(calls.at(-1)).toMatchObject({
      method: "POST",
      url: "/api/chat/images",
      authorization: `Bearer ${KEY}`,
    });
    const init = vi.mocked(fetch).mock.calls.at(-1)?.[1];
    expect(init?.body).toBe(image);
    expect(new Headers(init?.headers).get("Content-Type")).toBe("image/png");

    route("POST", "/api/chat/images", 200, `{"id":"../1"}`);
    await expect(engine.uploadImage(image)).rejects.toMatchObject({
      code: "invalid",
    });
  });

  it("uploads file bytes and extracted text through RPC with the current pairing", async () => {
    const { engine } = await online();
    rpcCall.mockResolvedValueOnce({
      case: "uploaded",
      value: create(RpcUploadedSchema, { id: "c".repeat(32) }),
    });
    await expect(
      engine.uploadFile({
        name: "표.pdf",
        type: "pdf",
        data: new Blob([Uint8Array.of(0x25, 0xff, 0x00)]),
        text: "안녕",
        truncated: true,
      }),
    ).resolves.toBe("c".repeat(32));
    const request = rpcCall.mock.calls.at(-1)?.[0];
    expect(request).toMatchObject({
      case: "upload",
      value: {
        name: "표.pdf",
        kind: "pdf",
        size: 3,
        textSize: 6,
        truncated: true,
      },
    });
    if (request?.case !== "upload") throw new Error("no upload");
    expect(new Uint8Array(await request.bytes.arrayBuffer())).toEqual(
      Uint8Array.of(0x25, 0xff, 0x00, ...new TextEncoder().encode("안녕")),
    );
    expect(calls.some(({ url }) => url === "/api/chat/files")).toBe(false);
  });

  it("rejects a late RPC upload after pairing changes and unpairs on revocation", async () => {
    const { engine } = await online();
    const file = {
      name: "a.txt",
      type: "text",
      data: new Blob(["a"]),
    } as const;
    let answer: (reply: RpcFrame["payload"]) => void = () => undefined;
    rpcCall.mockReturnValueOnce(
      new Promise((resolve) => {
        answer = resolve;
      }),
    );
    const pending = engine.uploadFile(file);
    engine.disconnect();
    answer({
      case: "uploaded",
      value: create(RpcUploadedSchema, { id: "d".repeat(32) }),
    });
    await expect(pending).rejects.toMatchObject({ code: "stale" });

    const other = await online();
    rpcCall.mockRejectedValueOnce(new RpcError("unauthorized"));
    await expect(other.engine.uploadFile(file)).rejects.toMatchObject({
      status: 401,
      code: "unauthorized",
    });
    expect(other.state().status).toBe("unpaired");
    expect(closeRpc).toHaveBeenCalledWith(KEY);
  });

  it("unpairs when an upload's key is refused, and tells no ID after unpairing", async () => {
    const { engine, state } = await online();
    const image = new Blob(["bytes"], { type: "image/png" });
    route("POST", "/api/chat/images", 200, `{"id":"${"a".repeat(32)}"}`);
    const late = engine.uploadImage(image);
    engine.disconnect();
    await expect(late).rejects.toMatchObject({ code: "stale" });

    const other = await online();
    route("POST", "/api/chat/images", 401, `{"error":"unauthorized"}`);
    await expect(other.engine.uploadImage(image)).rejects.toMatchObject({
      status: 401,
    });
    expect(other.state().status).toBe("unpaired");
    expect(state().status).toBe("unpaired");
  });

  it("searches messages from where the last page ended, and refuses an answer that gets no further", async () => {
    const { engine } = await online();
    const { signal } = new AbortController();
    const found = {
      cursor: 7,
      session_id: 1,
      bot_id: 0,
      role: "user",
      created_at_ms: 0,
      snippet: "회의",
    };
    const reply = (results: unknown[], next: number | null) => {
      route(
        "POST",
        "/api/chat/search",
        200,
        JSON.stringify({ results, next, partial: next !== null }),
      );
    };
    reply([found], 5);
    await expect(engine.searchMessages("회의", 9n, signal)).resolves.toEqual({
      hits: [
        {
          cursor: 7n,
          sessionId: 1,
          botId: 0,
          role: "user",
          createdAtMs: 0,
          snippet: "회의",
        },
      ],
      next: 5n,
      partial: true,
    });
    expect(vi.mocked(fetch).mock.calls.at(-1)?.[1]?.body).toBe(
      `{"q":"회의","before":9}`,
    );
    reply([found], 9);
    await expect(
      engine.searchMessages("회의", 9n, signal),
    ).rejects.toMatchObject({ code: "invalid" });
  });

  it("applies a grant from the engine's answer, not optimistically", async () => {
    route(
      "POST",
      "/api/nodes/3/scopes",
      200,
      `{"id":3,"scopes":5,"online":true}`,
    );
    const { engine, state } = await online();
    void engine.grant(3, 5);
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
    void engine.grant(3, 16);
    void engine.grant(3, 15);
    await settle();
    expect(calls.at(-1)).toMatchObject({ body: `{"scopes":15}` });
    expect(state().nodes).toEqual([
      { id: 3, scopes: 15, effective: 8, online: true },
    ]);
  });

  it("grants MCP only to an engine that says it supports it", async () => {
    const node = { id: 3, scopes: 7, effective: 7, online: true };
    route("GET", "/api/nodes", 200, JSON.stringify([node]));
    const old = await online();
    const before = calls.length;
    void old.engine.grant(3, 16);
    void old.engine.grant(3, 23);
    await settle();
    expect(calls).toHaveLength(before);
    old.engine.stop();

    // A bit only a newer engine knows is not offered here.
    route(
      "GET",
      "/api/nodes",
      200,
      JSON.stringify([{ ...node, supported: 63 }]),
    );
    const granted = { ...node, scopes: 23, supported: 31 };
    route("POST", "/api/nodes/3/scopes", 200, JSON.stringify(granted));
    const { engine, state } = await online();
    expect(state().nodes).toEqual([{ ...node, supported: 31 }]);
    void engine.grant(3, 32);
    void engine.grant(3, 23);
    await settle();
    expect(
      calls.filter(({ url }) => url === "/api/nodes/3/scopes"),
    ).toMatchObject([{ body: `{"scopes":23}` }]);
    expect(state().nodes).toEqual([granted]);
  });

  it("reads a node's bots and sends them only with a choice of them", async () => {
    const node = { id: 3, scopes: 7, effective: 7, supported: 31 };
    const listed = { ...node, bot_ids: [1, 2], online: true };
    route("GET", "/api/nodes", 200, JSON.stringify([listed]));
    const { engine, state } = await online();
    expect(state().nodes).toEqual([listed]);

    const sent = () =>
      calls
        .filter(({ url }) => url === "/api/nodes/3/scopes")
        .map(({ body }) => body);
    const everyone = { ...listed, bot_ids: null };
    route("POST", "/api/nodes/3/scopes", 200, JSON.stringify(everyone));
    await expect(engine.grant(3, 7, null)).resolves.toBe(true);
    expect(state().nodes).toEqual([everyone]);
    await engine.grant(3, 7, []);
    await engine.grant(3, 7, [1, 2]);
    await engine.grant(3, 0);
    const bodies = [
      `{"scopes":7,"bot_ids":null}`,
      `{"scopes":7,"bot_ids":[]}`,
      `{"scopes":7,"bot_ids":[1,2]}`,
      `{"scopes":0}`,
    ];
    expect(sent()).toEqual(bodies);

    // Never sent: the engine takes up to 128 distinct bots.
    const many = Array.from({ length: 129 }, (_, at) => at + 1);
    for (const bad of [[0], [1.5], [1, 1], many]) {
      await expect(engine.grant(3, 7, bad)).resolves.toBe(false);
    }
    expect(sent()).toEqual(bodies);
  });

  it("does not choose bots on an engine that does not tell them", async () => {
    const { engine, state } = await online();
    const before = calls.length;
    const showFailure = vi.fn<(message: string) => boolean>(() => true);
    await expect(engine.grant(3, 7, [1], showFailure)).resolves.toBe(false);
    expect(calls).toHaveLength(before);
    expect(showFailure).toHaveBeenCalledExactlyOnceWith(MESSAGES.invalid);
    expect(state().error).toBeNull();
  });

  it("tells the engine which node scopes it knows", async () => {
    await online();
    const [, init] =
      vi.mocked(fetch).mock.calls.find(([url]) => url === "/api/nodes") ?? [];
    expect(new Headers(init?.headers).get("X-Croffle-Scopes")).toBe("31");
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
    void engine.createBot("  Helper ", onCreated);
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

  it("keeps a refused import for review and opens only the retried bot's session", async () => {
    const onListed = vi.fn<(botId: number) => void>();
    function NewBot() {
      const engine = useEngine();
      const online = engine.status === "online";
      const { create } = useCreateBot(engine, online, onListed);
      const [open, setOpen] = useState(true);
      if (!open) return null;
      return (
        <CreateBotPage
          engineKey={engine.key}
          ai={{
            state: {
              accounts: [
                {
                  id: 3,
                  provider: "codex",
                  label: "Work",
                  status: "signed_in",
                  lastCheck: 1,
                  accountLabel: null,
                },
              ],
              bots: [],
            },
            reload: () => Promise.resolve(),
            applyBot: vi.fn(),
          }}
          disabled={!online}
          onCreate={create}
          onCancel={vi.fn()}
          onDone={() => {
            setOpen(false);
          }}
        />
      );
    }

    vi.mocked(loadKey).mockResolvedValue(KEY);
    render(<NewBot />);
    await act(settle);
    act(() => {
      latest().open();
      latest().receive(ready(2n, latest().cursor));
    });
    await act(settle);

    const path = "/api/bots/import";
    route("POST", path, 400, `{"error":"invalid"}`);
    const before = calls.length;
    const button = (name: string) => screen.getByRole("button", { name });
    const setup = screen.getByRole("region", { name: "New bot" });
    fireEvent.change(screen.getByRole("textbox", { name: "Bot name" }), {
      target: { value: "  Scout  " },
    });
    fireEvent.click(screen.getByRole("button", { name: /Import a bot/iu }));
    fireEvent.click(screen.getByRole("combobox", { name: "Source" }));
    fireEvent.click(screen.getByRole("option", { name: "Local" }));
    fireEvent.change(screen.getByLabelText("Choose files"), {
      target: { files: [new File(["Original"], "MEMORY.md")] },
    });
    await act(settle);
    expect(screen.queryByRole("combobox", { name: "Source" })).toBeNull();
    fireEvent.click(button("Add more"));
    expect(screen.getByRole("combobox", { name: "Source" })).toHaveTextContent(
      "Local",
    );
    fireEvent.change(screen.getByLabelText("Choose files"), {
      target: { files: [new File(["Leave out"], "SOUL.md")] },
    });
    await act(settle);
    fireEvent.click(
      screen.getByRole("checkbox", { name: "Include personality" }),
    );
    const row = within(screen.getByRole("group", { name: "MEMORY.md" }));
    expect(row.queryByRole("textbox", { name: "Memory" })).toBeNull();
    fireEvent.click(row.getByRole("button", { name: "Review" }));
    expect(row.getByRole("textbox", { name: "Memory" })).toHaveValue(
      "Original",
    );
    const trust = { name: "I reviewed and trust the selected content" };
    expect(button("Use selection")).toBeDisabled();
    fireEvent.click(screen.getByRole("checkbox", trust));
    fireEvent.click(button("Use selection"));
    expect(screen.getByRole("textbox", { name: "Bot name" })).toHaveValue(
      "  Scout  ",
    );
    expect(calls.slice(before)).toMatchObject([
      { method: "GET", url: "/api/nodes", authorization: `Bearer ${KEY}` },
    ]);
    const saving = calls.length;
    fireEvent.click(button("Create bot"));
    await act(settle);
    expect(calls.slice(saving)).toMatchObject([
      { method: "POST", url: path, authorization: `Bearer ${KEY}` },
    ]);
    expect(JSON.parse(calls[saving]?.body ?? "null")).toEqual({
      name: "Scout",
      memory: "Original",
    });
    expect(onListed).not.toHaveBeenCalled();
    expect(within(setup).getByRole("alert")).not.toBeEmptyDOMElement();
    fireEvent.click(button("Edit import"));
    const memory = within(setup).getByRole("textbox", { name: "Memory" });
    expect(memory).toHaveValue("Original");

    route(
      "POST",
      "/api/ai/models",
      200,
      `{"models":[{"id":"model-a","label":"Model A","efforts":[],"fast":false,"default":false}]}`,
    );
    fireEvent.change(memory, { target: { value: "Corrected" } });
    expect(screen.getByRole("checkbox", trust)).not.toBeChecked();
    expect(button("Use selection")).toBeDisabled();
    fireEvent.click(screen.getByRole("checkbox", trust));
    fireEvent.click(button("Use selection"));
    fireEvent.click(screen.getByRole("combobox", { name: "AI account" }));
    fireEvent.click(screen.getByRole("option", { name: "Work (Codex)" }));
    await act(settle);
    fireEvent.click(screen.getByRole("combobox", { name: "Model" }));
    fireEvent.click(screen.getByRole("option", { name: "Model A" }));

    route("POST", path, 201, `{"session_id":9007199254740993}`);
    route(
      "GET",
      "/api/bots",
      200,
      `[{"id":2,"name":"Scout","session_id":9007199254740992},{"id":3,"name":"Scout","session_id":9007199254740993}]`,
    );
    const retry = calls.length;
    fireEvent.click(button("Create bot"));
    await act(settle);
    act(published);
    expect(calls.slice(retry).map(({ method, url }) => [method, url])).toEqual([
      ["POST", path],
      ["GET", "/api/bots"],
      ["GET", "/api/chat/tree"],
    ]);
    expect(JSON.parse(calls[retry]?.body ?? "null")).toEqual({
      name: "Scout",
      ai: { account_id: 3, model: "model-a" },
      memory: "Corrected",
    });
    expect(setup).not.toBeInTheDocument();
    expect(onListed).toHaveBeenCalledExactlyOnceWith(3);
  });

  it("imports reviewed chats and notes without paths, tool data or other preview fields", async () => {
    const path = "/api/bots/import";
    route("POST", path, 201, `{"session_id":7}`);
    const { engine } = await online();
    const before = calls.length;
    const onCreated = vi.fn<(sessionId: bigint) => void>();
    const question = "  First line\nSecond line  ";
    const answer = "답변".repeat(174_762);
    const png =
      "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
    const reviewed = {
      user: "Excluded profile",
      chats: [
        {
          kind: "chat",
          source: "agents/main/sessions/private.jsonl",
          title: "Edited",
          messages: [
            { role: "user", text: question, created_at_ms: PAIRED_AT },
            {
              role: "assistant",
              text: answer,
              created_at_ms: 0,
              reasoning: "Private",
              tool_calls: ["Excluded"],
            },
            {
              role: "user",
              text: "",
              created_at_ms: CONNECTED_AT,
              images: [{ mime: "image/png", data: png, path: "private.png" }],
            },
          ],
        },
      ],
      notes: [
        {
          kind: "note",
          source: "memory/2026-01-01.md",
          title: "Garden",
          content: "North bed",
        },
      ],
    } as const;
    await expect(
      engine.createBot("Scout", onCreated, undefined, reviewed),
    ).resolves.toBeNull();
    expect(onCreated).toHaveBeenCalledExactlyOnceWith(7n);
    expect(calls[before]).toMatchObject({
      method: "POST",
      url: path,
      authorization: `Bearer ${KEY}`,
    });
    expect(JSON.parse(calls[before]?.body ?? "null")).toEqual({
      name: "Scout",
      chats: [
        {
          title: "Edited",
          messages: [
            { role: "user", text: question, created_at_ms: PAIRED_AT },
            { role: "assistant", text: answer, created_at_ms: 0 },
            {
              role: "user",
              text: "",
              created_at_ms: CONNECTED_AT,
              images: [{ mime: "image/png", data: png }],
            },
          ],
        },
      ],
      notes: [{ title: "Garden", content: "North bed" }],
    });
  });

  it("rejects an empty imported message without an image before uploading", async () => {
    const { engine } = await online();
    const before = calls.length;
    const onCreated = vi.fn();
    await expect(
      engine.createBot("Scout", onCreated, undefined, {
        chats: [
          {
            title: "Garden",
            messages: [
              { role: "user", text: "", created_at_ms: 0, images: [] },
            ],
          },
        ],
      }),
    ).resolves.toContain("refused");
    expect(calls.slice(before)).toEqual([]);
    expect(onCreated).not.toHaveBeenCalled();
  });

  it("checks the UTF-8 size of reviewed JSON including escapes before uploading", async () => {
    const { engine, state } = await online();
    const before = calls.length;
    const onCreated = vi.fn();
    const message = {
      role: "user",
      text: "글".repeat(349_525),
      created_at_ms: 0,
    } as const;
    // Each text fits in 1 MiB, but the JSON around them exceeds 32 MiB.
    await expect(
      engine.createBot("Scout", onCreated, undefined, {
        chats: [
          {
            title: "Archive",
            messages: Array.from({ length: 32 }, () => message),
          },
        ],
      }),
    ).resolves.toContain("32 MiB");
    const content = "\\".repeat(8192);
    await expect(
      engine.createBot("Scout", onCreated, undefined, {
        skills: Array.from({ length: 64 }, (_, index) => ({
          title: `Skill ${String(index)}`,
          summary: "Instructions",
          content,
        })),
      }),
    ).resolves.toContain("1 MiB");
    expect(calls.slice(before)).toEqual([]);
    expect(onCreated).not.toHaveBeenCalled();
    expect(state().error).toBeNull();
  });

  it.each([
    [400, "invalid", "credentials"],
    [413, "payload_too_large", "32 MiB"],
    [503, "timeout", "Check your bot list"],
  ] as const)(
    "keeps import error %s in the dialog without retrying",
    async (status, code, hint) => {
      route(
        "POST",
        "/api/bots/import",
        status,
        JSON.stringify({ error: code }),
      );
      const { engine, state } = await online();
      const before = calls.length;
      const onCreated = vi.fn();
      await expect(
        engine.createBot("Scout", onCreated, undefined, {
          notes: [{ title: "Garden", content: "North bed" }],
        }),
      ).resolves.toContain(hint);
      expect(calls.slice(before)).toHaveLength(1);
      expect(onCreated).not.toHaveBeenCalled();
      expect(state().error).toBeNull();
    },
  );

  it.each([
    ["a model", "model-a"],
    ["Auto", ""],
  ])("creates a bot with %s of an account", async (_case, model) => {
    route("POST", "/api/bots", 201, `{"session_id":2}`);
    const { engine } = await online();
    const before = calls.length;
    const onCreated = vi.fn<(sessionId: bigint) => void>();
    void engine.createBot("Helper", onCreated, { accountId: 3, model });
    await settle();
    expect(onCreated).toHaveBeenCalledExactlyOnceWith(2n);
    expect(
      calls.slice(before).map((call) => [call.method, call.url, call.body]),
    ).toEqual([
      [
        "POST",
        "/api/bots",
        `{"name":"Helper","ai":{"account_id":3,"model":"${model}"}}`,
      ],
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
      void engine.createBot("Helper", onCreated);
      await settle();
      expect(onCreated).not.toHaveBeenCalled();
      expect(state().error).toBe(message);
    },
  );

  it.each([
    [409, "conflict", MESSAGES.botSignedOut],
    [400, "invalid", MESSAGES.botModel],
    [503, "unavailable", MESSAGES.unavailable],
  ])(
    "explains a bot's chosen model refused with %i %s",
    async (status, code, message) => {
      route("POST", "/api/bots", status, `{"error":"${code}"}`);
      const { engine, state } = await online();
      const onCreated = vi.fn<(sessionId: bigint) => void>();
      void engine.createBot("Helper", onCreated, {
        accountId: 3,
        model: "model-a",
      });
      await settle();
      expect(onCreated).not.toHaveBeenCalled();
      expect(state().error).toBe(message);
    },
  );

  it("tells no session of a bot created while this device was unpaired", async () => {
    route("POST", "/api/bots", 201, `{"session_id":2}`);
    const { engine } = await online();
    const onCreated = vi.fn<(sessionId: bigint) => void>();
    void engine.createBot("Helper", onCreated);
    engine.disconnect();
    await settle();
    expect(calls.some((call) => call.method === "POST")).toBe(true);
    expect(onCreated).not.toHaveBeenCalled();
  });

  it("reports failed actions and keeps the previous state", async () => {
    route("POST", "/api/nodes/3/scopes", 403, `{"error":"forbidden"}`);
    const { engine, state } = await online();
    void engine.grant(3, 1);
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

  it("distinguishes a second failed request from updates to the same error", async () => {
    route("POST", "/api/ai/cancel", 503, `{"error":"unavailable"}`);
    const { engine, state, socket } = await online();
    await expect(engine.cancel(1n, 6n)).resolves.toBe(false);
    const first = state().errorId;
    socket.receive(event(1n, "chat_tree", { sessionId: 0n }));
    await settle();
    expect(state()).toMatchObject({
      error: MESSAGES.unavailable,
      errorId: first,
    });

    await expect(engine.cancel(1n, 6n)).resolves.toBe(false);
    expect(state().error).toBe(MESSAGES.unavailable);
    expect(state().errorId).not.toBe(first);
  });

  it("tells of unanswered reads while online until they succeed, and keeps what it has", async () => {
    const { state, socket } = await online();
    const respond = vi.mocked(fetch).getMockImplementation();
    if (respond === undefined) {
      throw new Error("fetch is not mocked");
    }
    vi.mocked(fetch).mockRejectedValue(new TypeError("network"));
    latest().changed(RpcMethod.NODES_LIST, RpcMethod.DEVICES_LIST);
    await settle();
    expect(state()).toMatchObject({
      status: "online",
      error: MESSAGES.unanswered,
    });
    vi.mocked(fetch).mockImplementation(respond);
    latest().changed(RpcMethod.NODES_LIST, RpcMethod.DEVICES_LIST);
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

  it("refreshes only pushed resources, with no roster polling", async () => {
    const { socket } = await online();
    const before = calls.length;
    await vi.advanceTimersByTimeAsync(15_000);
    expect(calls).toHaveLength(before);
    socket.changed(RpcMethod.NODES_LIST, RpcMethod.DEVICES_LIST);
    await settle();
    expect(
      calls
        .slice(before)
        .map((call) => call.url)
        .sort(),
    ).toEqual(["/api/devices", "/api/nodes"]);
  });

  it("follows the engine's own browser with the node list, also without nodes", async () => {
    const listed = async (body: string, headers?: Record<string, string>) => {
      route("GET", "/api/nodes", 200, body, headers);
      latest().changed(RpcMethod.NODES_LIST, RpcMethod.DEVICES_LIST);
      await settle();
      await settle();
    };
    const available = { "X-Croffle-Browser": "1" };
    const node = { id: 3, scopes: 0, online: true };
    route("GET", "/api/nodes", 200, JSON.stringify([node]), {
      "X-Croffle-Browser": "0",
    });
    const { engine, state } = await online();
    expect(state()).toMatchObject({ nodes: [node], defaultBrowser: false });

    // Every change updates capabilities even when no node is connected.
    await listed(JSON.stringify([node]), available);
    expect(state()).toMatchObject({ nodes: [node], defaultBrowser: true });
    await listed("[]");
    expect(state()).toMatchObject({ nodes: [], defaultBrowser: false });
    await listed("[]", available);
    expect(state()).toMatchObject({ nodes: [], defaultBrowser: true });

    engine.disconnect();
    expect(state()).toMatchObject({
      status: "unpaired",
      defaultBrowser: false,
    });
  });
});

describe("device list", () => {
  const LONG_IPV6 = "2001:db8:85a3:4c1e:9f2b:7a10:3e44:c0de";

  it("reads pairing and connection details and the gaps older rows leave", async () => {
    const rows = [
      deviceRow(2, { client: "Chrome on macOS" }),
      deviceRow(3, { kind: "node", last_ip: LONG_IPV6, client: null }),
      // The node that the first one's app set up.
      deviceRow(6, { kind: "node", client: null, linked_device_id: 2 }),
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

  it("drops the linked node with its revoked device, and no other", async () => {
    route("POST", "/api/devices/4/revoke", 200, revoked(4));
    const others = [deviceRow(2), deviceRow(5, { kind: "node" })];
    route(
      "GET",
      "/api/devices",
      200,
      JSON.stringify([
        ...others,
        deviceRow(4),
        deviceRow(3, { kind: "node", linked_device_id: 4 }),
      ]),
    );
    const kept = { id: 5, scopes: 2, online: true };
    route(
      "GET",
      "/api/nodes",
      200,
      JSON.stringify([kept, { id: 3, scopes: 2, online: true }]),
    );
    const { engine, state } = await online();
    expect(state().nodes.map(({ id }) => id)).toEqual([5, 3]);

    route("GET", "/api/nodes", 200, JSON.stringify([kept]));
    engine.revoke(4);
    await settle();
    expect(state()).toMatchObject({
      devices: others,
      nodes: [kept],
      error: null,
    });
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
      deviceRow(2, { kind: "node", linked_device_id: 0 }),
      deviceRow(2, { kind: "node", linked_device_id: "1" }),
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
    latest().receive(ready(2n, latest().cursor));
    await settle();
    expect(treeLoads()).toBe(2);
  });

  it("finishes loading an empty account at cursor zero and shows its first live bot", async () => {
    route("GET", "/api/bots", 200, "[]");
    route("GET", TREE, 200, treeReply([]));
    const { state, socket } = await online();
    expect(state()).toMatchObject({
      status: "online",
      error: null,
      bots: [],
      tree: { chats: [], folders: [] },
    });

    latest().changed(RpcMethod.NODES_LIST, RpcMethod.DEVICES_LIST);
    await settle();
    expect(treeLoads()).toBe(1);
    expect(
      calls
        .filter((call) => call.url === "/api/bots")
        .map((call) => call.method),
    ).toEqual(["GET"]);

    route("GET", "/api/bots", 200, `[{"id":1,"name":"Scout","session_id":1}]`);
    route("GET", TREE, 200, treeReply([chatRow(1)]));
    socket.receive(event(1n, "bot", { actorId: 8n }));
    await settle();
    expect(state().bots).toEqual([{ id: 1, name: "Scout", sessionId: 1n }]);
    expect(state().tree?.chats).toMatchObject([{ id: 1, botId: 1 }]);
  });

  it.each(["bot_profile_changed", "chat_tree"])(
    "drops deleted bots and their fixed groups even when only %s refreshes first",
    async (first) => {
      route(
        "GET",
        "/api/bots",
        200,
        `[{"id":1,"name":"A","session_id":1},{"id":2,"name":"B","session_id":2}]`,
      );
      const remaining = chatRow(1);
      const order = [
        { kind: "chat", id: 1 },
        { kind: "folder", id: 2 },
      ];
      const folders = [{ id: 2, title: "Projects", archived: false }];
      route(
        "GET",
        TREE,
        200,
        JSON.stringify({
          chats: [
            remaining,
            chatRow(2, { bot_id: 2, archived: true }),
            chatRow(3, { members: [1, 2] }),
          ],
          folders,
          order: [...order, { kind: "chat", id: 2 }, { kind: "chat", id: 3 }],
        }),
      );
      const { state, socket } = await online();
      route("GET", "/api/bots", 200, `[{"id":1,"name":"A","session_id":1}]`);
      route(
        "GET",
        TREE,
        200,
        JSON.stringify({ chats: [remaining], folders, order }),
      );
      const fields = { sessionId: 0n, botId: 2n, actorId: 8n };
      socket.receive(event(1n, first, fields));
      await settle();
      expect(state().bots.map(({ id }) => id)).toEqual([1]);
      expect(state().tree?.chats.map(({ id }) => id)).toEqual([1]);
      expect(state().tree?.order).toEqual(order);
      socket.receive(
        event(
          2n,
          first === "chat_tree" ? "bot_profile_changed" : "chat_tree",
          fields,
        ),
      );
      await settle();
      expect(state().bots.map(({ id }) => id)).toEqual([1]);
      expect(state().tree?.chats.map(({ id }) => id)).toEqual([1]);
    },
  );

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
    latest().changed(RpcMethod.NODES_LIST, RpcMethod.DEVICES_LIST);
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
    published();
    const during = state().tree;
    socket.receive(event(5n, "ai_delta", { sessionId: 2n }));
    socket.receive(event(6n, "ai_boundary", { sessionId: 2n, text: "1" }));
    published();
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

  /** A `last_message` of a chat row. */
  const messageRow = (
    cursor: number,
    fields: Record<string, unknown> = {},
  ) => ({
    cursor,
    kind: "user",
    bot_id: 1,
    actor_id: 1,
    created_at_ms: PAIRED_AT,
    text: "from the tree",
    ...fields,
  });
  const lastOf = (snapshot: Snapshot, id = 1) =>
    snapshot.tree?.chats.find((chat) => chat.id === id)?.lastMessage;

  it("reads each chat's last message exactly, or none from older engines", async () => {
    const text = "😀".repeat(120);
    route(
      "GET",
      TREE,
      200,
      treeReply([
        chatRow(1),
        chatRow(2, { last_message: null }),
        chatRow(3, {
          last_message: messageRow(7, {
            kind: "assistant",
            bot_id: 2,
            actor_id: 0,
            created_at_ms: 0,
            text,
          }),
        }),
        chatRow(4, { last_message: messageRow(8) }),
        // A user message of a migrated group chat names no bot.
        chatRow(5, {
          members: [1, 2],
          last_message: messageRow(9, { bot_id: 0 }),
        }),
      ]).replace(`"cursor":8`, `"cursor":9007199254740993`),
    );
    const { chats } = await loadTree(KEY);
    expect(chats.map((chat) => chat.lastMessage)).toEqual([
      undefined,
      undefined,
      {
        cursor: 7n,
        kind: "assistant",
        botId: 2n,
        actorId: 0n,
        createdAtMs: 0n,
        text,
      },
      {
        cursor: 9007199254740993n,
        kind: "user",
        botId: 1n,
        actorId: 1n,
        createdAtMs: BigInt(PAIRED_AT),
        text: "from the tree",
      },
      {
        cursor: 9n,
        kind: "user",
        botId: 0n,
        actorId: 1n,
        createdAtMs: BigInt(PAIRED_AT),
        text: "from the tree",
      },
    ]);
  });

  it("follows a room by its posts, not by what only the servers need", async () => {
    const id = "ab".repeat(16);
    route(
      "GET",
      TREE,
      200,
      treeReply([
        chatRow(1, {
          bot_id: 0,
          room: id,
          last_message: {
            cursor: 1,
            author: id,
            author_bot: 0,
            text: "",
            image_count: 2,
            at: PAIRED_AT,
          },
        }),
      ]),
    );
    const { state, socket } = await online();
    expect(state().tree?.chats[0]?.room).toBe(id);
    expect(lastOf(state())).toMatchObject({
      kind: "post",
      author: id,
      imageCount: 2,
    });

    const post = (cursor: bigint, step: string, text: string) => {
      socket.receive({
        case: "event",
        value: create(EventSchema, {
          cursor,
          kind: "post",
          sessionId: 1n,
          text,
          post: create(PostSchema, {
            id: cursor.toString(16).padStart(32, "0"),
            author: id,
            authorBot: 3n,
            roomSeq: cursor,
            step,
          }),
        }),
      });
      published();
    };
    post(2n, "reply", "At noon");
    expect(lastOf(state())).toMatchObject({
      cursor: 2n,
      kind: "post",
      author: id,
      authorBot: 3,
      text: "At noon",
    });
    post(3n, "confirm", "Yes");
    expect(lastOf(state())).toMatchObject({ cursor: 2n, text: "At noon" });
  });

  it("hands on what happens in the rooms, and says when it may have missed some", async () => {
    const { engine, socket } = await online();
    expect(
      socket.frames.find(({ payload }) => payload.case === "subscribe")?.payload
        .value,
    ).toMatchObject({ rooms: true });
    const heard = vi.fn();
    onTestFinished(engine.subscribeRooms(heard));
    const signal = {
      kind: "typing",
      room: "ab".repeat(16),
      author: "cd".repeat(16),
    };
    const send = (json: string) => {
      socket.receive({
        case: "roomSignal",
        value: create(RoomSignalSchema, { json }),
      });
    };
    send(JSON.stringify(signal));
    // One that a later engine knows is left alone.
    send(JSON.stringify({ ...signal, kind: "waving" }));
    send("{");
    const work = {
      ...signal,
      kind: "work",
      question: "ef".repeat(16),
      bot: 3,
      call: 1,
      tool: "/web",
      status: "running",
    };
    send(JSON.stringify(work));
    for (const wrong of [
      { call: 0 },
      { tool: "/web https://example.com" },
      { status: "stopped" },
    ])
      send(JSON.stringify({ ...work, ...wrong }));
    expect(heard.mock.calls).toEqual([[signal], [work]]);
    socket.end();
    expect(heard).toHaveBeenLastCalledWith(null);
  });

  it("keeps the newer of the tree's and the stream's last message", async () => {
    const answer = (cursor: number) => {
      route(
        "GET",
        TREE,
        200,
        treeReply([chatRow(1, { last_message: messageRow(cursor) })]),
      );
    };
    // The tree was read before the replay's newest message.
    answer(3);
    const { state, socket } = await online([
      event(5n, "user", { text: "replayed" }),
    ]);
    expect(lastOf(state())).toMatchObject({ cursor: 5n, text: "replayed" });

    // It is ahead of the stream, which then catches up and passes it.
    answer(9);
    socket.receive(event(6n, "chat_tree", { sessionId: 0n }));
    await settle();
    expect(lastOf(state())).toMatchObject({ cursor: 9n });
    socket.receive(event(8n, "user", { text: "late" }));
    published();
    expect(lastOf(state())).toMatchObject({
      cursor: 9n,
      text: "from the tree",
    });
    socket.receive(
      event(10n, "assistant", {
        botId: 2n,
        actorId: 4n,
        createdAtMs: 12n,
        text: "newest",
      }),
    );
    published();
    expect(lastOf(state())).toEqual({
      cursor: 10n,
      kind: "assistant",
      botId: 2n,
      actorId: 4n,
      createdAtMs: 12n,
      text: "newest",
    });
  });

  it("counts images as a message, with or without text", async () => {
    route(
      "GET",
      TREE,
      200,
      treeReply([
        chatRow(1, {
          last_message: messageRow(2, { text: "", image_count: 3 }),
        }),
      ]),
    );
    const { state, socket } = await online();
    expect(lastOf(state())).toMatchObject({
      cursor: 2n,
      text: "",
      imageCount: 3,
    });

    socket.receive(event(4n, "user", { imageCount: 2 }));
    expect(lastOf(state())).toMatchObject({
      cursor: 4n,
      kind: "user",
      text: "",
      imageCount: 2,
    });
    socket.receive(event(5n, "ai_started"));
    socket.receive(
      event(6n, "assistant_images", { text: "Cats", imageCount: 1 }),
    );
    // A reply of images alone ends without text.
    socket.receive(event(7n, "assistant"));
    published();
    expect(lastOf(state())).toMatchObject({
      cursor: 6n,
      kind: "assistant",
      text: "Cats",
      imageCount: 1,
    });
    socket.receive(event(8n, "assistant", { text: "done" }));
    published();
    expect(lastOf(state())).not.toHaveProperty("imageCount");
  });

  it("takes only messages with text, a reply by the start of its last message", async () => {
    const { state, socket } = await online();
    const start = `${"😀".repeat(119)}ab`;
    socket.receive(event(1n, "user", { text: "ask" }));
    socket.receive(event(2n, "ai_started"));
    socket.receive(event(3n, "ai_delta", { text: "Looking. " }));
    socket.receive(event(4n, "ai_tool", { text: "tool" }));
    socket.receive(event(5n, "channel", { text: "elsewhere" }));
    published();
    expect(lastOf(state())).toMatchObject({ cursor: 1n, text: "ask" });

    // Another bot of the group replies in full meanwhile.
    socket.receive(event(6n, "ai_started", { botId: 2n }));
    socket.receive(event(7n, "assistant_part", { botId: 2n, text: "other" }));
    socket.receive(event(8n, "assistant_part", { text: `Looking. ${start}` }));
    socket.receive(event(9n, "assistant_part", { text: "middle" }));
    socket.receive(event(10n, "assistant", { text: "end" }));
    published();
    expect(lastOf(state())).toMatchObject({
      cursor: 10n,
      kind: "assistant",
      text: `${"😀".repeat(119)}a`,
    });

    // A reply without text says nothing newer.
    socket.receive(event(11n, "ai_started"));
    socket.receive(event(12n, "assistant"));
    published();
    expect(lastOf(state())).toMatchObject({ cursor: 10n });
    socket.receive(event(13n, "assistant", { botId: 2n, text: " end" }));
    published();
    expect(lastOf(state())).toMatchObject({ cursor: 13n, text: "other end" });
  });

  it("reads a reply from its own parts", async () => {
    const { state, socket } = await online();
    socket.receive(event(1n, "assistant_part", { text: "earlier" }));
    socket.receive(event(2n, "ai_failed"));
    socket.receive(event(3n, "ai_started"));
    socket.receive(event(4n, "assistant_part", { text: " \n" }));
    socket.receive(event(5n, "assistant_part", { botId: 2n, text: "bot" }));
    socket.receive(event(6n, "assistant_part", { sessionId: 2n, text: "two" }));
    socket.receive(event(7n, "assistant_part", { text: "\n first" }));
    socket.receive(event(8n, "assistant_part", { text: "second" }));
    socket.receive(event(9n, "assistant", { createdAtMs: 9n, text: "\n" }));
    published();
    expect(lastOf(state())).toMatchObject({
      cursor: 9n,
      createdAtMs: 9n,
      text: "firstsecond\n",
    });

    // Without text in its parts, a reply is its last event.
    socket.receive(event(10n, "ai_started"));
    socket.receive(event(11n, "assistant_part", { text: " " }));
    socket.receive(event(12n, "assistant", { text: "end" }));
    published();
    expect(lastOf(state())).toMatchObject({ cursor: 12n, text: "end" });
  });

  it("keeps the tree's text of a reply whose parts the replay lacks", async () => {
    const listed = messageRow(5, { kind: "assistant", text: "start" });
    route("GET", TREE, 200, treeReply([chatRow(1, { last_message: listed })]));
    const { state } = await online([event(5n, "assistant", { text: "end" })]);
    expect(lastOf(state())).toMatchObject({ cursor: 5n, text: "start" });
  });

  it("still knows a chat's last message once its event is evicted, whatever an older tree says", async () => {
    route(
      "GET",
      TREE,
      200,
      treeReply([chatRow(1, { last_message: messageRow(1) }), chatRow(3)]),
    );
    const { state, socket } = await online();
    socket.receive(event(2n, "user", { text: "evicted" }));
    for (let cursor = 3n; cursor < BigInt(MAX_EVENTS) + 3n; cursor += 1n) {
      socket.receive(event(cursor, "user", { sessionId: 3n, text: "x" }));
    }
    published();
    expect(state().events.some((item) => item.sessionId === 1n)).toBe(false);
    expect(lastOf(state())).toMatchObject({ cursor: 2n, text: "evicted" });

    const loads = treeLoads();
    socket.receive(
      event(BigInt(MAX_EVENTS) + 3n, "chat_tree", { sessionId: 0n }),
    );
    await settle();
    expect(treeLoads()).toBe(loads + 1);
    expect(lastOf(state())).toMatchObject({ cursor: 2n, text: "evicted" });
  });

  it("forgets the old log's last messages when the log restarts", async () => {
    route(
      "GET",
      TREE,
      200,
      treeReply([chatRow(1, { last_message: messageRow(50) }), chatRow(2)]),
    );
    const { state, socket } = await online([
      event(60n, "user", { sessionId: 2n, text: "old" }),
    ]);
    expect(lastOf(state(), 2)).toMatchObject({ cursor: 60n });
    // A tree of the old log is still being read when the log restarts.
    const answers: ((response: Response) => void)[] = [];
    vi.mocked(fetch).mockImplementationOnce(
      () =>
        new Promise<Response>((resolve) => {
          answers.push(resolve);
        }),
    );
    socket.receive(event(61n, "chat_tree", { sessionId: 0n }));
    expect(answers).toHaveLength(1);
    socket.end();
    await vi.advanceTimersByTimeAsync(RETRY_BASE_MS);
    const stale = latest();
    stale.open();
    stale.receive(failure("conflict"));
    stale.end();
    answers[0]?.(
      new Response(
        treeReply([chatRow(1, { last_message: messageRow(50) }), chatRow(2)]),
        { status: 200 },
      ),
    );
    await settle();
    expect(state().tree?.chats).toHaveLength(2);
    expect(lastOf(state(), 1)).toBeUndefined();
    expect(lastOf(state(), 2)).toBeUndefined();

    // Even while the new tree cannot be read, low cursors count again.
    route("GET", TREE, 503, `{"error":"unavailable"}`);
    latest().open();
    latest().receive(ready(2n, latest().cursor));
    await settle();
    latest().receive(event(1n, "user", { text: "new" }));
    published();
    expect(lastOf(state(), 1)).toMatchObject({ cursor: 1n, text: "new" });
    expect(lastOf(state(), 2)).toBeUndefined();
  });

  it("keeps private reactions quiet, ordered and resumable across cursor gaps", async () => {
    const reaction = (cursor: bigint, on = true): Payload =>
      event(cursor, "chat_react", {
        text: `{"of":1,"emoji":"👍🏽","on":${String(on)},"by":"user"}`,
      });
    const { state, socket } = await online([
      event(1n, "user", { text: "Hi" }),
      reaction(5n),
    ]);
    const before = state().tree?.chats[0];
    const loads = treeLoads();
    expect(
      state()
        .chatReactionChanges.get(1n)
        ?.map(({ cursor }) => cursor),
    ).toEqual([5n]);
    const notify = vi.fn();
    const unsubscribe = subscribeLiveNotifications(notify);
    onTestFinished(unsubscribe);
    socket.receive(reaction(9n, false));
    socket.receive(reaction(9n, false));
    socket.receive(
      event(10n, "chat_react", {
        sessionId: 7n,
        text: '{"of":2,"emoji":"🎉","on":true,"by":"bot"}',
      }),
    );
    published();
    await settle();
    expect(
      state()
        .chatReactionChanges.get(1n)
        ?.map(({ cursor }) => cursor),
    ).toEqual([5n, 9n]);
    expect(state().tree?.chats[0]).toEqual(before);
    expect(treeLoads()).toBe(loads);
    expect(notify).not.toHaveBeenCalled();

    socket.end();
    await vi.advanceTimersByTimeAsync(RETRY_BASE_MS);
    latest().open();
    expect(latest().sent[1]).toMatchObject({
      case: "subscribe",
      value: { after: 10n },
    });
    latest().receive(ready(2n, 10n));
    await settle();
    expect(
      state()
        .chatReactionChanges.get(1n)
        ?.map(({ cursor }) => cursor),
    ).toEqual([5n, 9n]);
  });

  it("counts what happens in a chat as activity, but not its creation", async () => {
    const { state, socket } = await online();
    socket.receive(event(1n, "bot", { sessionId: 0n }));
    socket.receive(event(2n, "session", { sessionId: 1n }));
    await settle();
    expect(state().tree?.chats[0]?.activity).toBe(0);

    // A first message from another bot counts like a typed one.
    socket.receive(event(3n, "bot_message", { sessionId: 1n }));
    published();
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
    expect(latest().sent[0]).toMatchObject({
      case: "authenticate",
      value: { cursor: 0n },
    });
    expect(latest().sent[1]).toMatchObject({
      case: "subscribe",
      value: { after: 4n },
    });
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

  it("reads once more for all that changed during a read", async () => {
    const { socket } = await online();
    const answers: ((response: Response) => void)[] = [];
    vi.mocked(fetch).mockImplementationOnce(
      () =>
        new Promise<Response>((resolve) => {
          answers.push(resolve);
        }),
    );
    socket.changed(RpcMethod.CHAT_TREE_GET);
    expect(answers).toHaveLength(1);
    const before = treeLoads();
    for (let at = 0; at < 5; at += 1) socket.changed(RpcMethod.CHAT_TREE_GET);
    await settle();
    expect(treeLoads()).toBe(before);
    answers[0]?.(new Response(treeReply([chatRow(1)]), { status: 200 }));
    await settle();
    expect(treeLoads()).toBe(before + 1);
  });

  it("shows the read after a failed one without telling of the failure", async () => {
    const { state, socket } = await online();
    const answers: ((response: Response) => void)[] = [];
    vi.mocked(fetch).mockImplementationOnce(
      () =>
        new Promise<Response>((resolve) => {
          answers.push(resolve);
        }),
    );
    socket.changed(RpcMethod.CHAT_TREE_GET);
    route("GET", TREE, 200, treeReply([chatRow(1, { title: "Plans" })]));
    socket.changed(RpcMethod.CHAT_TREE_GET);
    answers[0]?.(new Response(`{"error":"unavailable"}`, { status: 503 }));
    await settle();
    expect(state()).toMatchObject({
      error: null,
      tree: { chats: [{ title: "Plans" }] },
    });
  });

  it("renders nothing for a read that finds all as it was, and else keeps what is", async () => {
    const folders = [{ id: 5, title: "Work", archived: false, closed: true }];
    const rows = (title: string) =>
      treeReply([chatRow(1), chatRow(2, { title })], folders);
    route("GET", TREE, 200, rows("Plans"));
    const { engine, state, socket } = await online();
    const before = state();
    const told = vi.fn();
    const stop = engine.subscribe(told);
    socket.changed(
      RpcMethod.BOTS_LIST,
      RpcMethod.NODES_LIST,
      RpcMethod.DEVICES_LIST,
      RpcMethod.CHAT_TREE_GET,
    );
    await settle();
    expect(told).not.toHaveBeenCalled();
    expect(state()).toBe(before);

    route("GET", TREE, 200, rows("Trips"));
    socket.changed(RpcMethod.CHAT_TREE_GET);
    await settle();
    stop();
    const after = state().tree;
    expect(after?.chats[1]?.title).toBe("Trips");
    expect(after?.chats[0]).toBe(before.tree?.chats[0]);
    expect(after?.folders).toBe(before.tree?.folders);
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
    route(
      "GET",
      TREE,
      200,
      treeReply([chatRow(1), chatRow(4, { members: [2, 1] })]),
    );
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

  it("shows a new name and a new folder before the tree is read again", async () => {
    const reply = (title: string) =>
      treeReply([chatRow(1), chatRow(4, { title })]);
    route("GET", TREE, 200, reply("Team"));
    route("POST", TREE, 200, `{"id":4}`);
    const { engine, state } = await online();
    const titles = () => state().tree?.chats.map(({ title }) => title);
    route("GET", TREE, 503, `{"error":"unavailable"}`);
    await expect(
      engine.changeTree({ op: "rename", kind: "chat", id: 4, title: "Plans" }),
    ).resolves.toBe(4);
    expect(titles()).toContain("Plans");
    await expect(
      engine.changeTree({ op: "folder", title: "Work" }),
    ).resolves.toBe(4);
    expect(state().tree?.folders).toContainEqual({
      id: 4,
      title: "Work",
      archived: false,
    });
    route("GET", TREE, 200, reply("As the engine has it"));
    engine.refresh();
    await vi.waitFor(() => {
      expect(titles()).toContain("As the engine has it");
    });
    expect(state().tree?.folders).toEqual([]);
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
    const { engine } = await online();
    const limit = vi.spyOn(AbortSignal, "timeout");
    try {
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

  it("does not hand out a new chat for sending after its bot has been deleted", async () => {
    const { engine, state } = await online();
    route("POST", TREE, 200, `{"id":7}`);
    route("GET", TREE, 200, treeReply([]));
    await expect(
      engine.changeTree({
        op: "chat",
        bot_id: 1,
        members: [],
        title: "Plans",
        folder_id: null,
      }),
    ).rejects.toMatchObject({ code: "invalid" });
    expect(state().bots).toEqual([]);
    expect(state().tree?.chats).toEqual([]);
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
    latest().changed(RpcMethod.NODES_LIST, RpcMethod.DEVICES_LIST);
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
      { op: "move", kind: "folder", id: 4, folder_id: 4 },
      { op: "move", kind: "folder", id: 4, folder_id: -1 },
      { op: "move", kind: "folder", id: 4, folder_id: 5 },
      { op: "move", kind: "bot", id: 4, folder_id: 5 } as unknown as TreeChange,
      { op: "move", kind: "room", id: 1, folder_id: 0 },
      ...([
        { op: "pin", kind: "room", id: 1, pinned: true },
        { op: "rename", kind: "room", id: 1, title: "Work" },
        { op: "archive", kind: "room", id: 1, archived: true },
      ] as unknown as TreeChange[]),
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

  it("reads eight folder levels in any order and rejects broken chains", async () => {
    const root = { id: 1, title: "Work", archived: false };
    const chain = Array.from({ length: 7 }, (_, i) => ({
      ...root,
      id: i + 2,
      parent_id: i + 1,
    }));
    route("GET", TREE, 200, treeReply([], [...chain, root]));
    const tree = await loadTree(KEY);
    expect(tree.folders.at(-1)).toStrictEqual(root);
    expect(tree.folders[6]).toStrictEqual({ ...root, id: 8, parentId: 7 });
    for (const folders of [
      [root, root],
      [{ ...root, parent_id: null }],
      [{ ...root, parent_id: 0 }],
      [{ ...root, parent_id: "1" }],
      [{ ...root, parent_id: 1 }],
      [{ ...root, parent_id: 2 }],
      [{ ...root, parent_id: 2 }, ...chain],
      [root, ...chain, { ...root, id: 9, parent_id: 8 }],
    ]) {
      route("GET", TREE, 200, treeReply([], folders));
      await expect(loadTree(KEY)).rejects.toMatchObject({ code: "invalid" });
    }
  });

  it("refuses missing, ambiguous or malformed room mappings", async () => {
    const a = { id: 1, room_id: "a".repeat(32) };
    const b = { id: 2, room_id: "b".repeat(32) };
    const order = [
      { kind: "room", id: 1 },
      { kind: "room", id: 2 },
    ];
    for (const rooms of [
      undefined,
      [a],
      [a, { ...b, id: 1 }],
      [a, { ...b, id: 3 }],
      [a, { ...b, room_id: a.room_id }],
      [a, { ...b, room_id: "invalid" }],
      [a, { ...b, folder_id: 0 }],
      [a, { ...b, folder_id: null }],
    ]) {
      route(
        "GET",
        TREE,
        200,
        JSON.stringify({ chats: [], folders: [], order, rooms }),
      );
      await expect(loadTree(KEY)).rejects.toMatchObject({ code: "invalid" });
    }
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
      treeReply([chatRow(1, { last_message: "hi" })]),
      ...[
        { kind: "channel" },
        { cursor: 0 },
        { bot_id: -1 },
        { actor_id: -1 },
        { created_at_ms: 8_640_000_000_000_001 },
        { created_at_ms: undefined },
        { text: null },
        { text: "x".repeat(121) },
        { text: "😀".repeat(121) },
      ].map((fields) =>
        treeReply([chatRow(1, { last_message: messageRow(1, fields) })]),
      ),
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

describe("dropping chats before the engine answers", () => {
  const TREE = "/api/chat/tree";
  const START = "c7^ c4 f5 c9/5 c1";

  /**
   * The engine's reply for a tree written in its order: `c4` is a chat, `c4^`
   * a pinned one, `c4/5` one in folder 5, and `f5` that folder; `x` marks what
   * is archived, as in `c4x` and `f5x`.
   */
  function reply(tree: string): string {
    const items = tree.split(" ").map((word) => {
      const [, kind, id, pin, away, folder] =
        /^([cf])(\d+)(\^?)(x?)(?:\/(\d+))?$/u.exec(word) ?? [];
      return {
        kind: kind === "f" ? "folder" : "chat",
        id: Number(id),
        pinned: pin === "^",
        archived: away === "x",
        folder: folder === undefined ? null : Number(folder),
      };
    });
    return JSON.stringify({
      chats: items
        .filter(({ kind }) => kind === "chat")
        .map(({ id, pinned, archived, folder }) =>
          chatRow(id, {
            title: `Chat ${String(id)}`,
            pinned,
            archived,
            folder_id: folder,
          }),
        ),
      folders: items
        .filter(({ kind }) => kind === "folder")
        .map(({ id, archived }) => ({
          id,
          title: `Folder ${String(id)}`,
          archived,
        })),
      order: items.map(({ kind, id }) => ({ kind, id })),
    });
  }

  /** The tree the app shows, written as for `reply`. */
  function written(tree: ChatTree | null): string | undefined {
    return tree?.order
      ?.map(({ kind, id }) => {
        if (kind === "folder") {
          const away = tree.folders.find((each) => each.id === id)?.archived;
          return `f${String(id)}${away === true ? "x" : ""}`;
        }
        const chat = tree.chats.find((each) => each.id === id);
        const folder = chat?.folderId ?? null;
        return [
          `c${String(id)}`,
          chat?.pinned === true ? "^" : "",
          chat?.archived === true ? "x" : "",
          folder === null ? "" : `/${String(folder)}`,
        ].join("");
      })
      .join(" ");
  }

  /** A tree request on its way, answered or lost only when told to. */
  interface Held {
    readonly body: unknown;
    readonly answer: (status: number, body: string) => Promise<void>;
    readonly lose: () => Promise<void>;
  }

  /** Holds every tree request of `method` from now on, in order. */
  function hold(method: "GET" | "POST"): Held[] {
    const held: Held[] = [];
    const others = vi.mocked(fetch).getMockImplementation();
    vi.mocked(fetch).mockImplementation((input, init) => {
      if (init?.method !== method || input !== TREE) {
        if (others === undefined) throw new Error("no routes");
        return others(input, init);
      }
      return new Promise<Response>((resolve, reject) => {
        held.push({
          body: typeof init.body === "string" ? JSON.parse(init.body) : null,
          answer: async (status, body) => {
            resolve(new Response(body, { status }));
            await settle();
          },
          lose: async () => {
            reject(new TypeError("Failed to fetch"));
            await settle();
          },
        });
      });
    });
    return held;
  }

  const refusal = (code: string) => JSON.stringify({ error: code });
  const serve = (tree: string) => {
    route("GET", TREE, 200, reply(tree));
  };

  /** The ID a change resolved to, or the code it was refused with. */
  const outcome = (change: Promise<number>) =>
    change.then(String, (error: unknown) =>
      error instanceof RequestError ? error.code : String(error),
    );

  /** Another device, or the change just made, moved something. */
  const treeChanged = async (socket: FakeSocket, cursor: bigint) => {
    socket.receive(event(cursor, "chat_tree", { sessionId: 0n }));
    await settle();
  };

  const place = (
    id: number,
    after: boolean,
    target_kind: "chat" | "folder",
    target_id: number,
  ) =>
    ({
      op: "reorder",
      kind: "chat",
      id,
      target_kind,
      target_id,
      after,
    }) as const;
  const file = (id: number, folder_id: number | null) =>
    ({ op: "move", kind: "chat", id, folder_id }) as const;
  const pin = (id: number, pinned: boolean) =>
    ({ op: "pin", id, pinned }) as const;
  const archive = (
    id: number,
    archived = true,
    kind: "chat" | "folder" = "chat",
  ) => ({ op: "archive", kind, id, archived }) as const;

  /** Online with the tree START, every change held. */
  async function holding() {
    serve(START);
    const { engine, state, socket } = await online();
    return {
      engine,
      socket,
      posts: hold("POST"),
      shown: () => written(state().tree),
    };
  }

  it("reorders rooms by private ID, keeps a saved drop and rolls back a refusal", async () => {
    const chat = { kind: "chat", id: 1 };
    const folder = { kind: "folder", id: 1 };
    const first = { kind: "room", id: 1 };
    const second = { kind: "room", id: 2 };
    const rooms = [
      { id: 2, room_id: "b".repeat(32) },
      { id: 1, room_id: "a".repeat(32) },
    ];
    const serveOrder = (order: readonly { kind: string; id: number }[]) => {
      route(
        "GET",
        TREE,
        200,
        JSON.stringify({
          chats: [chatRow(1)],
          folders: [{ id: 1, title: "Work", archived: false }],
          rooms,
          order,
        }),
      );
    };
    serveOrder([folder, first, second, chat]);
    const { engine, state } = await online();
    const posts = hold("POST");
    const links = rooms.map(({ id, room_id }) => ({ id, roomId: room_id }));
    expect(state().tree?.rooms).toEqual(links);

    const beforeFolder = {
      op: "reorder",
      kind: "room",
      id: 1,
      target_kind: "folder",
      target_id: 1,
      after: false,
    } as const;
    const saved = [first, folder, second, chat];
    const moved = engine.changeTree(beforeFolder);
    expect(state().tree).toMatchObject({ order: saved, rooms: links });
    await settle();
    expect(posts[0]?.body).toEqual(beforeFolder);
    serveOrder(saved);
    await posts[0]?.answer(200, `{"id":1}`);
    await expect(moved).resolves.toBe(1);
    expect(state().tree).toMatchObject({ order: saved, rooms: links });

    const beforeRoom = {
      ...beforeFolder,
      kind: "chat",
      target_kind: "room",
    } as const;
    const refused = outcome(engine.changeTree(beforeRoom));
    expect(state().tree?.order).toEqual([chat, first, folder, second]);
    await settle();
    expect(posts[1]?.body).toEqual(beforeRoom);
    await posts[1]?.answer(409, refusal("conflict"));
    await expect(refused).resolves.toBe("conflict");
    expect(state().tree).toMatchObject({ order: saved, rooms: links });
  });

  it("moves a room into a subfolder and back, rolling back a refused move alone", async () => {
    const other = { id: 2, roomId: "b".repeat(32), folderId: 2 };
    const loose = { id: 1, roomId: "a".repeat(32) };
    const nested = { ...loose, folderId: 1 };
    const replyRooms = (inside: boolean) =>
      JSON.stringify({
        chats: [chatRow(1)],
        folders: [
          { id: 2, title: "Work", archived: false },
          { id: 1, title: "Team", archived: false, parent_id: 2 },
        ],
        rooms: [
          { id: 2, room_id: other.roomId, folder_id: 2 },
          { id: 1, room_id: loose.roomId, ...(inside ? { folder_id: 1 } : {}) },
        ],
        order: [
          { kind: "folder", id: 2 },
          { kind: "room", id: 1 },
          { kind: "folder", id: 1 },
          { kind: "chat", id: 1 },
          { kind: "room", id: 2 },
        ],
      });
    route("GET", TREE, 200, replyRooms(false));
    const { engine, state } = await online();
    const initial = state().tree;
    const filed = { ...initial, rooms: [other, nested] };
    const posts = hold("POST");
    const move = { op: "move", kind: "room", id: 1, folder_id: 1 } as const;
    const out = { ...move, folder_id: null };

    const saving = engine.changeTree(move);
    expect(state().tree).toStrictEqual(filed);
    await settle();
    expect(posts[0]?.body).toEqual(move);
    route("GET", TREE, 200, replyRooms(true));
    await posts[0]?.answer(200, `{"id":1}`);
    await expect(saving).resolves.toBe(1);
    expect(state().tree).toStrictEqual(filed);

    const reads = hold("GET");
    const refused = outcome(engine.changeTree(out));
    expect(state().tree).toStrictEqual(initial);
    await settle();
    await posts[1]?.answer(409, refusal("conflict"));
    await expect(refused).resolves.toBe("conflict");
    expect(state().tree).toStrictEqual(filed);

    const back = engine.changeTree(out);
    expect(state().tree?.rooms).toStrictEqual([other, loose]);
    await settle();
    expect(posts[2]?.body).toEqual(out);
    await reads[0]?.answer(200, replyRooms(true));
    await posts[2]?.answer(200, `{"id":1}`);
    await reads[1]?.answer(200, replyRooms(false));
    await expect(back).resolves.toBe(1);
    expect(state().tree).toStrictEqual(initial);
  });

  it("moves folders optimistically without moving the same-numbered chat or allowing cycles", async () => {
    const root = { id: 1, title: "Work", archived: false };
    const children = Array.from({ length: 7 }, (_, i) => ({
      ...root,
      id: i + 2,
      parent_id: i + 1,
    }));
    const other = { ...root, id: 9 };
    const chats = [chatRow(1), chatRow(9)];
    const initial = treeReply(chats, [root, ...children, other]);
    route("GET", TREE, 200, initial);
    const { engine, state } = await online();
    const posts = hold("POST");
    const move = (id: number, folder_id: number | null) =>
      ({ op: "move", kind: "folder", id, folder_id }) as const;
    // The root has seven levels below it. Even one extra level is too many.
    expect(await outcome(engine.changeTree(move(1, 9)))).toBe("invalid");
    expect(await outcome(engine.changeTree(move(1, 2)))).toBe("invalid");
    expect(await outcome(engine.changeTree(move(9, 10)))).toBe("invalid");
    expect(posts).toHaveLength(0);

    const nest = move(9, 7);
    const moved = outcome(engine.changeTree(nest));
    expect(state().tree?.folders.at(-1)).toEqual({ ...other, parentId: 7 });
    expect(state().tree?.chats[1]?.folderId).toBeNull();
    expect(await outcome(engine.changeTree(move(7, 9)))).toBe("invalid");
    await settle();
    expect(posts.map(({ body }) => body)).toEqual([nest]);
    route(
      "GET",
      TREE,
      200,
      treeReply(chats, [root, ...children, { ...other, parent_id: 7 }]),
    );
    await posts[0]?.answer(200, `{"id":9}`);
    expect(await moved).toBe("9");

    const back = outcome(engine.changeTree(move(9, null)));
    expect(state().tree?.folders.at(-1)).toStrictEqual(other);
    await settle();
    route("GET", TREE, 200, initial);
    await posts[1]?.answer(200, `{"id":9}`);
    expect(await back).toBe("9");
  });

  it("closes a folder at once, puts it back when refused, and keeps it closed as it moves", async () => {
    const folder = { id: 6, title: "Work", archived: false, closed: false };
    const folders = [{ id: 5, title: "All", archived: false }, folder];
    route("GET", TREE, 200, treeReply([], folders));
    const { engine, state } = await online();
    const posts = hold("POST");
    const refused = outcome(
      engine.changeTree({ op: "fold", id: 6, closed: true }),
    );
    expect(state().tree?.folders[1]?.closed).toBe(true);
    await settle();
    expect(posts[0]?.body).toEqual({ op: "fold", id: 6, closed: true });
    await posts[0]?.answer(400, refusal("invalid"));
    expect(await refused).toBe("invalid");
    expect(state().tree?.folders[1]?.closed).toBe(false);

    const shut = { ...folder, closed: true };
    route(
      "GET",
      TREE,
      200,
      treeReply(
        [],
        [
          { id: 5, title: "All", archived: false },
          { ...shut, parent_id: 5 },
        ],
      ),
    );
    latest().changed(RpcMethod.CHAT_TREE_GET);
    await settle();
    expect(state().tree?.folders[1]).toStrictEqual({ ...shut, parentId: 5 });
    void outcome(
      engine.changeTree({ op: "move", kind: "folder", id: 6, folder_id: null }),
    );
    expect(state().tree?.folders[1]).toStrictEqual(shut);
  });

  it("shows a whole drop at once and never a step of it, however the tree is read meanwhile", async () => {
    const dropped = "c4 f5 c9/5 c7/5 c1";
    const { engine, socket, posts, shown } = await holding();
    const steps = [pin(7, false), file(7, 5), place(7, true, "chat", 9)];
    const [first, ...then] = steps;
    if (first === undefined) throw new Error("no step");
    const moved = outcome(engine.changeTree(first, ...then));
    expect(shown()).toBe(dropped);
    await settle();

    // What the engine holds once it made each step, told before its answer.
    for (const [at, made] of [
      "c7 c4 f5 c9/5 c1",
      "c7/5 c4 f5 c9/5 c1",
      dropped,
    ].entries()) {
      expect(posts.map(({ body }) => body)).toEqual(steps.slice(0, at + 1));
      serve(made);
      await treeChanged(socket, BigInt(at + 1));
      expect(shown()).toBe(dropped);
      await posts[at]?.answer(200, `{"id":7}`);
      expect(shown()).toBe(dropped);
    }
    await expect(moved).resolves.toBe("7");
  });

  it("keeps a drop in place through reads from before it, and shows what others changed", async () => {
    const { engine, socket, posts, shown } = await holding();
    const reads = hold("GET");
    await treeChanged(socket, 1n);
    const moved = outcome(engine.changeTree(place(4, true, "folder", 5)));
    await settle();

    // Another device pinned chat 1.
    await reads[0]?.answer(200, reply("c7^ c4 f5 c9/5 c1^"));
    expect(shown()).toBe("c7^ f5 c4 c9/5 c1^");

    // This read, too, was on its way when the engine made the change.
    await treeChanged(socket, 2n);
    const old = reads.at(-1);
    await posts[0]?.answer(200, `{"id":4}`);
    await old?.answer(200, reply("c7^ c4 f5 c9/5 c1^"));
    expect(shown()).toBe("c7^ f5 c4 c9/5 c1^");

    // Only a read from after the change has the last word.
    expect(reads.at(-1)).not.toBe(old);
    await reads.at(-1)?.answer(200, reply("c1^ c7^ f5 c4 c9/5"));
    expect(shown()).toBe("c1^ c7^ f5 c4 c9/5");
    await expect(moved).resolves.toBe("4");
  });

  it("takes back only the refused drop, even while the tree cannot be read", async () => {
    const { engine, posts, shown } = await holding();
    route("GET", TREE, 503, refusal("unavailable"));
    const refused = outcome(engine.changeTree(place(4, true, "folder", 5)));
    const kept = outcome(engine.changeTree(pin(9, true)));
    expect(shown()).toBe("c7^ f5 c4 c9^/5 c1");
    await settle();

    await posts[0]?.answer(409, refusal("conflict"));
    await expect(refused).resolves.toBe("conflict");
    expect(shown()).toBe("c7^ c4 f5 c9^/5 c1");

    // The one behind it still goes out, and stays once made.
    expect(posts.at(-1)?.body).toEqual(pin(9, true));
    await posts.at(-1)?.answer(200, `{"id":9}`);
    await expect(kept).resolves.toBe("9");
    expect(shown()).toBe("c7^ c4 f5 c9^/5 c1");

    // Until the engine can be read again and says otherwise.
    serve("c1 c7^ c4 f5 c9/5");
    latest().changed(RpcMethod.NODES_LIST, RpcMethod.DEVICES_LIST);
    await settle();
    expect(shown()).toBe("c1 c7^ c4 f5 c9/5");
  });

  it("keeps the steps made before a refused one and sends none after it", async () => {
    const { engine, posts, shown } = await holding();
    route("GET", TREE, 503, refusal("unavailable"));
    const moved = outcome(
      engine.changeTree(pin(7, false), file(7, 5), place(7, true, "chat", 9)),
    );
    await settle();
    await posts[0]?.answer(200, `{"id":7}`);
    await posts[1]?.answer(400, refusal("invalid"));

    await expect(moved).resolves.toBe("invalid");
    expect(shown()).toBe("c7 c4 f5 c9/5 c1");
    expect(posts).toHaveLength(2);
  });

  it.each([
    ["made it", 200, reply("c7^ c4 f5 c9 c1"), "c7^ c4 f5 c9 c1"],
    ["never got it", 200, reply(START), START],
    ["cannot be asked", 503, refusal("unavailable"), START],
  ])(
    "holds a drop whose answer was lost until it learns the engine %s",
    async (_, status, body, after) => {
      const { engine, posts, shown } = await holding();
      const reads = hold("GET");
      const moved = outcome(
        engine.changeTree(file(9, null), place(9, false, "chat", 4)),
      );
      await settle();
      await posts[0]?.lose();
      expect(shown()).toBe("c7^ c9 c4 f5 c1");

      await reads.at(-1)?.answer(status, body);
      await expect(moved).resolves.toBe("unavailable");
      expect(shown()).toBe(after);
      expect(posts).toHaveLength(1);
    },
  );

  it("leaves a chat dropped twice where it was dropped last", async () => {
    const last = "c7^ f5 c9/5 c1 c4";
    const { engine, socket, posts, shown } = await holding();
    const first = outcome(engine.changeTree(place(4, true, "folder", 5)));
    const second = outcome(engine.changeTree(place(4, true, "chat", 1)));
    expect(shown()).toBe(last);
    await settle();
    // Both on their way at once could reach the engine in either order.
    expect(posts).toHaveLength(1);

    serve("c7^ f5 c4 c9/5 c1");
    await posts[0]?.answer(200, `{"id":4}`);
    await treeChanged(socket, 1n);
    expect(shown()).toBe(last);

    expect(posts).toHaveLength(2);
    serve(last);
    await posts[1]?.answer(200, `{"id":4}`);
    expect(shown()).toBe(last);
    await expect(Promise.all([first, second])).resolves.toEqual(["4", "4"]);
  });

  it("loses no chat when the row it was dropped beside goes away meanwhile", async () => {
    const { engine, socket, posts, shown } = await holding();
    const moved = outcome(engine.changeTree(place(4, true, "folder", 5)));
    await settle();
    serve("c7^ c4 c9 c1");
    await treeChanged(socket, 1n);
    expect(shown()).toBe("c7^ c4 c9 c1");

    await posts[0]?.answer(400, refusal("invalid"));
    await expect(moved).resolves.toBe("invalid");
    expect(shown()).toBe("c7^ c4 c9 c1");
  });

  it("keeps a drop in place while the event stream reconnects", async () => {
    const dropped = "c7^ f5 c4 c9/5 c1";
    const { engine, socket, posts, shown } = await holding();
    const moved = outcome(engine.changeTree(place(4, true, "folder", 5)));
    await settle();
    socket.end();
    expect(shown()).toBe(dropped);

    // The tree read on reconnecting still predates the change.
    await vi.advanceTimersByTimeAsync(RETRY_BASE_MS);
    latest().open();
    latest().receive(ready(2n, latest().cursor));
    await settle();
    expect(shown()).toBe(dropped);

    serve(dropped);
    await posts[0]?.answer(200, `{"id":4}`);
    await expect(moved).resolves.toBe("4");
    expect(shown()).toBe(dropped);
  });

  it("carries no drop over to the next pairing", async () => {
    const { engine, posts, shown } = await holding();
    const steps = outcome(
      engine.changeTree(file(9, null), place(9, false, "chat", 4)),
    );
    const waiting = outcome(engine.changeTree(pin(4, true)));
    await settle();
    engine.disconnect();
    await settle();
    expect(shown()).toBeUndefined();

    route(
      "POST",
      "/api/pair",
      200,
      `{"id":4,"key":"${OTHER_KEY}","kind":"device"}`,
    );
    engine.pair(TOKEN);
    await settle();
    latest().open("croffle.rpc.v1", 4n);
    latest().receive(ready(4n, 0n));
    await settle();
    expect(shown()).toBe(START);

    await posts[0]?.answer(200, `{"id":9}`);
    await expect(Promise.all([steps, waiting])).resolves.toEqual([
      "stale",
      "stale",
    ]);
    expect(shown()).toBe(START);
    expect(posts).toHaveLength(1);
  });

  it("archives before the engine answers, however the tree is read meanwhile", async () => {
    const away = "c7^x c4 f5x c9/5 c1";
    const { engine, socket, posts, shown } = await holding();
    const chat = outcome(engine.changeTree(archive(7)));
    const folder = outcome(engine.changeTree(archive(5, true, "folder")));
    // Pins, folders and what lies in them stay as they were.
    expect(shown()).toBe(away);
    await settle();

    // Reads from before either change, and from between them.
    await treeChanged(socket, 1n);
    expect(shown()).toBe(away);
    serve("c7^x c4 f5 c9/5 c1");
    await posts[0]?.answer(200, `{"id":7}`);
    await treeChanged(socket, 2n);
    expect(shown()).toBe(away);
    serve(away);
    await posts[1]?.answer(200, `{"id":5}`);
    await expect(Promise.all([chat, folder])).resolves.toEqual(["7", "5"]);
    expect(shown()).toBe(away);
    expect(posts.map(({ body }) => body)).toEqual([
      archive(7),
      archive(5, true, "folder"),
    ]);
  });

  it("brings back only the archived chat the engine refused", async () => {
    const { engine, posts, shown } = await holding();
    const refused = outcome(engine.changeTree(archive(4)));
    const kept = outcome(engine.changeTree(archive(9)));
    expect(shown()).toBe("c7^ c4x f5 c9x/5 c1");
    await settle();
    await posts[0]?.answer(429, refusal("limited"));
    await expect(refused).resolves.toBe("limited");
    expect(shown()).toBe("c7^ c4 f5 c9x/5 c1");
    serve("c7^ c4 f5 c9x/5 c1");
    await posts[1]?.answer(200, `{"id":9}`);
    await expect(kept).resolves.toBe("9");
    expect(shown()).toBe("c7^ c4 f5 c9x/5 c1");
  });

  it("brings an archived chat back when the engine cannot be reached", async () => {
    const { engine, posts, shown } = await holding();
    route("GET", TREE, 503, refusal("unavailable"));
    const lost = outcome(engine.changeTree(archive(4)));
    await settle();
    await posts[0]?.lose();
    await expect(lost).resolves.toBe("unavailable");
    expect(shown()).toBe(START);
  });

  it.each([
    ["once the archive was answered", true],
    ["before the archive was answered, sending both in order", false],
  ])("undoes an archive at once %s", async (_, answered) => {
    const { engine, socket, posts, shown } = await holding();
    const archived = outcome(engine.changeTree(archive(4)));
    await settle();
    if (answered) {
      serve("c7^ c4x f5 c9/5 c1");
      await posts[0]?.answer(200, `{"id":4}`);
      expect(shown()).toBe("c7^ c4x f5 c9/5 c1");
    }
    const undone = outcome(engine.changeTree(archive(4, false)));
    expect(shown()).toBe(START);
    await settle();
    if (!answered) {
      expect(posts).toHaveLength(1);
      serve("c7^ c4x f5 c9/5 c1");
      await posts[0]?.answer(200, `{"id":4}`);
    }
    // The engine still has it archived as this is read.
    await treeChanged(socket, 1n);
    expect(shown()).toBe(START);
    expect(posts.map(({ body }) => body)).toEqual([
      archive(4),
      archive(4, false),
    ]);
    serve(START);
    await posts[1]?.answer(200, `{"id":4}`);
    await expect(Promise.all([archived, undone])).resolves.toEqual(["4", "4"]);
    expect(shown()).toBe(START);
  });

  it("ends the hiding of a chat as it archives it", async () => {
    route(
      "GET",
      TREE,
      200,
      treeReply([chatRow(1), chatRow(4, { hidden: true })]),
    );
    const { engine, state } = await online();
    hold("POST");
    void outcome(engine.changeTree(archive(4)));
    expect(state().tree?.chats[1]).toMatchObject({
      archived: true,
      hidden: false,
    });
  });

  it("leaves the open chat as it is archived, before the engine answers", async () => {
    serve(START);
    vi.mocked(loadKey).mockResolvedValue(KEY);
    navigate("chat", "4");
    onTestFinished(() => {
      navigate("chat", null);
    });
    const { result } = renderHook(() => {
      const engine = useEngine();
      return { engine, open: useOpenChat(engine).active?.room.id };
    });
    await act(settle);
    act(() => {
      latest().open();
      latest().receive(ready(2n, latest().cursor));
    });
    await act(settle);
    expect(result.current.open).toBe(4);
    hold("POST");
    act(() => {
      const { changeTree } = result.current.engine;
      if (changeTree === undefined) throw new Error("no tree");
      void outcome(changeTree(archive(4)));
    });
    expect(result.current.open).toBeDefined();
    expect(result.current.open).not.toBe(4);
  });

  it("moves the dropped row in the list at once and puts it back when refused", async () => {
    function List() {
      const engine = useEngine();
      return engine.tree === undefined ? null : (
        <Roster
          onSelectMessage={vi.fn()}
          engine={engine}
          tree={engine.tree}
          selectedId={null}
          selectedRef={{ current: null }}
          searchRef={{ current: null }}
          onSelect={vi.fn()}
          onNewChat={vi.fn()}
          onCreateBot={vi.fn()}
        />
      );
    }
    const rows = () =>
      Array.from(
        screen
          .getByRole("list", { name: "Open chats" })
          .querySelectorAll<HTMLElement>("[data-tree-row]"),
        (each) => each.dataset["treeRow"],
      );
    const chat = (id: number) =>
      screen.getByRole("button", {
        name: new RegExp(`^Chat ${String(id)},`, "u"),
      });
    const inFolder = () =>
      within(
        screen.getByRole("group", { name: "Folder 5 contents" }),
      ).queryByRole("button", { name: /^Chat 9,/u });

    serve("c4 f5 c9/5");
    vi.mocked(loadKey).mockResolvedValue(KEY);
    render(<List />);
    await act(settle);
    act(() => {
      latest().open();
      latest().receive(ready(2n, latest().cursor));
    });
    await act(settle);
    expect(rows()).toEqual(["c:4", "f:5", "c:9"]);
    const posts = hold("POST");

    // Out of its folder, to just above chat 4.
    const target = chat(4);
    const line = target.closest("[data-drop-line]");
    if (line === null) throw new Error("No drop line for Chat 4");
    const scroller = line.closest(".roster-scroll");
    if (scroller === null) throw new Error("No roster scroller");
    const viewport = vi
      .spyOn(scroller, "getBoundingClientRect")
      .mockReturnValue(new DOMRect(0, 0, 240, 200));
    const bounds = vi
      .spyOn(line, "getBoundingClientRect")
      .mockReturnValue(new DOMRect(8, 0, 224, 20));
    onTestFinished(() => {
      bounds.mockRestore();
      viewport.mockRestore();
    });
    const pointer = {
      pointerId: 1,
      pointerType: "mouse",
      isPrimary: true,
      button: 0,
      buttons: 1,
      clientX: 10,
      clientY: 5,
    };
    fireEvent.pointerDown(chat(9), { ...pointer, clientY: 100 });
    fireEvent.pointerMove(document, pointer);
    fireEvent.pointerUp(document, { ...pointer, buttons: 0 });
    expect(rows()).toEqual(["c:9", "c:4", "f:5"]);
    expect(inFolder()).toBeNull();

    await act(settle);
    await act(async () => {
      await posts[0]?.answer(409, refusal("conflict"));
    });
    expect(rows()).toEqual(["c:4", "f:5", "c:9"]);
    expect(inFolder()).toBeInTheDocument();
    expect(screen.getByRole("alert")).toBeInTheDocument();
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

  it("decodes private reaction snapshots and indexes historical deltas without moving the live cursor", async () => {
    const { engine, state, socket } = await online([event(50n, "user")]);
    route(
      "POST",
      HISTORY,
      200,
      reply([
        row(1, {
          chat_reactions: {
            changed: 9,
            reactions: [{ emoji: "🧑🏽‍❤️‍💋‍🧑🏻", by: ["user", "bot"] }],
          },
        }),
        row(9, {
          kind: "chat_react",
          text: '{"of":1,"emoji":"🧑🏽‍❤️‍💋‍🧑🏻","on":true,"by":"bot"}',
        }),
      ]),
    );
    const page = await engine.history(1n, { before: 50n });
    expect(page.events[0]?.chatReactions).toMatchObject({
      changed: 9n,
      reactions: [{ emoji: "🧑🏽‍❤️‍💋‍🧑🏻", by: ["user", "bot"] }],
    });
    expect(
      state()
        .chatReactionChanges.get(1n)
        ?.map(({ cursor }) => cursor),
    ).toEqual([9n]);
    expect(page.events.map(({ cursor }) => cursor)).toEqual([1n, 9n]);
    for (const chat_reactions of [
      { changed: 1, reactions: [] },
      { changed: 9, reactions: [{ emoji: "👍", by: ["other"] }] },
      { changed: 9, reactions: [{ emoji: "👍", by: ["bot", "bot"] }] },
    ]) {
      route("POST", HISTORY, 200, reply([row(1, { chat_reactions })]));
      await expect(engine.history(1n, { before: 50n })).rejects.toMatchObject({
        code: "invalid",
      });
    }
    socket.end();
    await vi.advanceTimersByTimeAsync(RETRY_BASE_MS);
    latest().open();
    expect(latest().sent[1]).toMatchObject({
      case: "subscribe",
      value: { after: 50n },
    });
  });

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
    expect(latest().sent[0]).toMatchObject({
      case: "authenticate",
      value: { cursor: 0n },
    });
    expect(latest().sent[1]).toMatchObject({
      case: "subscribe",
      value: { after: 6n },
    });
  });

  it("reads an entry of a room only with all of its post", async () => {
    const { engine } = await online();
    const post = {
      room_seq: 3,
      author: "a".repeat(32),
      author_bot: 0,
      id: "b".repeat(32),
      step: "message",
    };
    const entry = { kind: "post", actor_id: 0, bot_id: 0, post };
    route("POST", HISTORY, 200, reply([row(1, entry)]));
    const { events } = await engine.history(1n, { after: 0n });
    expect(events[0]?.post).toMatchObject({ roomSeq: 3n, to: "", toBot: 0n });
    const image = {
      id: "c".repeat(32),
      type: "image/png",
      size: 9,
      image: true,
    };
    const pictured = { ...entry, post: { ...post, files: [image] } };
    route(
      "POST",
      HISTORY,
      200,
      reply([row(1, { ...pictured, image_count: 1 })]),
    );
    const read = await engine.history(1n, { after: 0n });
    expect(read.events[0]?.post?.files).toMatchObject([image]);
    for (const bad of [
      row(1, pictured),
      row(1, { ...pictured, file_count: 1 }),
      row(1, { ...entry, image_count: 1 }),
      row(1, { ...entry, kind: "user" }),
      row(1, { ...entry, post: undefined }),
      row(1, { ...entry, actor_id: 1 }),
      row(1, { ...entry, post: { ...post, author: "me" } }),
      row(1, { ...entry, post: { ...post, to_bot: 7 } }),
    ]) {
      route("POST", HISTORY, 200, reply([bad]));
      await expect(engine.history(1n, { after: 0n })).rejects.toMatchObject({
        code: "invalid",
      });
    }
  });

  it("reads how many files an event has, six with its images at most", async () => {
    const { engine } = await online();
    route(
      "POST",
      HISTORY,
      200,
      reply([row(1), row(2, { image_count: 2, file_count: 4 })]),
    );
    const { events } = await engine.history(1n, { after: 0n });
    expect(events.map(({ fileCount }) => fileCount)).toEqual([0, 4]);
    for (const bad of [
      row(1, { image_count: 3, file_count: 4 }),
      row(1, { kind: "assistant", file_count: 1 }),
    ]) {
      route("POST", HISTORY, 200, reply([bad]));
      await expect(engine.history(1n, { after: 0n })).rejects.toMatchObject({
        code: "invalid",
      });
    }
  });

  it("reads how many images an event has, none from older engines", async () => {
    const { engine } = await online();
    route(
      "POST",
      HISTORY,
      200,
      reply([
        row(1),
        row(2, { image_count: 6 }),
        row(3, { kind: "assistant_images", image_count: 1 }),
        row(4, { kind: "import_user", image_count: 2 }),
        row(5, { kind: "import_assistant", image_count: 6 }),
        row(6, { kind: "import_assistant", text: "A reply", image_count: 0 }),
      ]),
    );
    const { events } = await engine.history(1n, { after: 0n });
    expect(events.map(({ imageCount }) => imageCount)).toEqual([
      0, 6, 1, 2, 6, 0,
    ]);

    for (const bad of [
      row(1, { image_count: 7 }),
      row(1, { image_count: -1 }),
      row(1, { kind: "assistant", image_count: 1 }),
      row(1, { kind: "assistant_images", image_count: 0 }),
      row(1, { kind: "import_user", image_count: 7 }),
      row(1, { kind: "import_assistant", image_count: 7 }),
      row(1, { kind: "import_user_part", image_count: 1 }),
      row(1, { kind: "import_assistant_part", image_count: 1 }),
    ]) {
      route("POST", HISTORY, 200, reply([bad]));
      await expect(engine.history(1n, { after: 0n })).rejects.toMatchObject({
        code: "invalid",
      });
    }
  });

  it("reads the step an outcome names, none from older engines", async () => {
    const { engine } = await online();
    route(
      "POST",
      HISTORY,
      200,
      `{"events":[${[
        JSON.stringify(row(1, { kind: "ai_tool" })),
        JSON.stringify(row(2, { kind: "result" })),
        JSON.stringify(row(3, { kind: "result", call_id: 0 })),
        JSON.stringify(row(4, { kind: "error", call_id: 1 })),
        JSON.stringify(row(5, { kind: "result", call_id: 1 })).replace(
          '"call_id":1',
          '"call_id":9007199254740993',
        ),
      ].join(",")}],"more":false}`,
    );
    const { events } = await engine.history(1n, { after: 0n });
    expect(events.map(({ callId }) => callId)).toEqual([
      0n,
      0n,
      0n,
      1n,
      9007199254740993n,
    ]);
    for (const bad of [-1, "1", 1.5]) {
      route("POST", HISTORY, 200, reply([row(1, { call_id: bad })]));
      await expect(engine.history(1n, { after: 0n })).rejects.toMatchObject({
        code: "invalid",
      });
    }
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
    await settle();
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
    published();
    expect(state().events[0]?.cursor).toBe(2n);
    expect(state().tail).toBe(2n);
  });
});

describe("notification cleanup", () => {
  it("clears tab alerts when revoked elsewhere", async () => {
    const { socket, state } = await online();
    localStorage.setItem("croffle.tab-notifications", "true");
    socket.receive(failure("unauthorized"));
    expect(state().key).toBe("");
    // Shared preferences are cleared only after checking the stored key.
    await settle();
    expect(clearKey).toHaveBeenCalledOnce();
    expect(localStorage.getItem("croffle.tab-notifications")).toBeNull();
  });

  it.each(["browser", "Mac"])(
    "keeps live notifications connected in the background on %s",
    async (platform) => {
      if (platform === "Mac") {
        document.documentElement.dataset["croffleMac"] = "true";
        onTestFinished(() => {
          document.documentElement.removeAttribute("data-croffle-mac");
        });
      }
      const { socket } = await online();
      const notify = vi.fn();
      onTestFinished(subscribeLiveNotifications(notify));
      vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");
      document.dispatchEvent(new Event("visibilitychange"));
      expect(socket.closed).toBe(false);
      socket.receive(event(1n, "assistant", { text: "done" }));
      expect(notify.mock.calls).toEqual([[1n]]);
    },
  );

  it("disables Mac alerts and removes the paired device’s send token", async () => {
    document.documentElement.dataset["croffleMac"] = "true";
    onTestFinished(() => {
      document.documentElement.removeAttribute("data-croffle-mac");
    });
    const { engine } = await online();
    engine.disconnect();
    await settle();
    expect(nativeNotifications).toHaveBeenCalledExactlyOnceWith("disable", "");
    expect(calls.at(-1)).toMatchObject({
      url: "/api/notifications",
      authorization: `Bearer ${KEY}`,
      body: `{"send_token":null}`,
    });
  });
});

describe.each(["iOS", "Android"])("the %s app", (os) => {
  const marker = os === "Android" ? "data-croffle-android" : "data-croffle-ios";
  let visibility: DocumentVisibilityState = "visible";

  function show(state: DocumentVisibilityState) {
    visibility = state;
    document.dispatchEvent(new Event("visibilitychange"));
  }

  beforeEach(() => {
    visibility = "visible";
    vi.spyOn(document, "visibilityState", "get").mockImplementation(
      () => visibility,
    );
    document.documentElement.setAttribute(marker, "true");
  });

  afterEach(() => {
    vi.restoreAllMocks();
    document.documentElement.removeAttribute(marker);
  });

  it("holds no connection in the background, and resumes where it was", async () => {
    const { socket, state } = await online([event(4n, "bot")]);
    show("hidden");
    expect(socket.closed).toBe(true);
    window.dispatchEvent(new Event("online"));
    await vi.advanceTimersByTimeAsync(10 * RETRY_BASE_MS);
    expect(FakeSocket.sockets).toHaveLength(1);

    show("visible");
    expect(FakeSocket.sockets).toHaveLength(2);
    latest().open();
    expect(latest().sent[0]).toMatchObject({
      case: "authenticate",
      value: { key: KEY, cursor: 0n },
    });
    expect(latest().sent[1]).toMatchObject({
      case: "subscribe",
      value: { after: 4n, recent: true },
    });
    latest().receive(ready(2n, 4n));
    await settle();
    expect(state()).toMatchObject({ status: "online", error: null });
  });

  it("opens nothing for a call made in the background, and starts fresh when shown", async () => {
    const { state } = await online();
    show("hidden");
    // As what releases the view that was open does, after the socket closed.
    const release = rpcFor(KEY).call(
      {
        case: "listFiles",
        value: create(RpcListFilesSchema, { cursor: 300n }),
      },
      { timeoutMs: 180_000 },
    );
    await vi.advanceTimersByTimeAsync(40_000);
    expect(FakeSocket.sockets).toHaveLength(1);

    show("visible");
    expect(FakeSocket.sockets).toHaveLength(2);
    latest().open();
    latest().receive(ready(2n, 0n));
    await settle();
    expect(state()).toMatchObject({ status: "online", error: null });
    const sent = latest().frames.find(
      ({ payload }) => payload.case === "listFiles",
    );
    latest().receive(
      { case: "files", value: create(RpcFilesSchema) },
      sent?.id,
    );
    await expect(release).resolves.toMatchObject({ case: "files" });
  });

  it("does not retry a lost connection until it is shown again", async () => {
    const { socket } = await online();
    socket.end();
    show("hidden");
    await vi.advanceTimersByTimeAsync(10 * RETRY_BASE_MS);
    expect(FakeSocket.sockets).toHaveLength(1);
    show("visible");
    expect(FakeSocket.sockets).toHaveLength(2);
  });

  it("ends notifications before it forgets the key, whatever the engine says", async () => {
    route("POST", "/api/notifications", 503, `{"error":"unavailable"}`);
    const { engine, state } = await online();
    expect(nativeNotifications).not.toHaveBeenCalled();
    engine.disconnect();
    await settle();
    expect(nativeNotifications).toHaveBeenCalledExactlyOnceWith("disable", "");
    expect(clearKey).toHaveBeenCalledOnce();
    expect(
      vi.mocked(nativeNotifications).mock.invocationCallOrder[0],
    ).toBeLessThan(vi.mocked(clearKey).mock.invocationCallOrder[0] ?? 0);
    expect(calls.at(-1)).toMatchObject({
      url: "/api/notifications",
      authorization: `Bearer ${KEY}`,
      body: `{"send_token":null}`,
    });
    expect(state()).toMatchObject({ status: "unpaired", error: null });
  });

  it("pairs and unpairs without waiting for notification commands", async () => {
    vi.mocked(nativeNotifications).mockReturnValue(
      new Promise(() => undefined),
    );
    onTestFinished(() => {
      vi.mocked(nativeNotifications).mockResolvedValue({ token: null });
    });
    const { engine, state } = client();
    engine.start();
    await settle();
    expect(state()).toMatchObject({
      status: "unpaired",
      linkNeed: "required",
    });
    engine.pair(TOKEN);
    await settle();
    expect(state()).toMatchObject({ status: "connecting", key: KEY });
    engine.disconnect();
    await settle();
    expect(state()).toMatchObject({
      status: "unpaired",
      linkNeed: "required",
    });
  });

  it("ends notifications when this device was revoked elsewhere", async () => {
    const { socket, state } = await online();
    socket.receive(failure("unauthorized"));
    await settle();
    expect(nativeNotifications).toHaveBeenCalledExactlyOnceWith("disable", "");
    expect(state().error).toBe(MESSAGES.unauthorized);
  });

  it("ends notifications left on without a key, but not while the key store fails", async () => {
    vi.mocked(loadKey).mockRejectedValueOnce(new Error("locked"));
    client().engine.start();
    await settle();
    expect(nativeNotifications).not.toHaveBeenCalled();
    client().engine.start();
    await settle();
    expect(nativeNotifications).toHaveBeenCalledExactlyOnceWith("disable", "");
  });
});

describe("paired delegation reads", () => {
  const path = "/api/bot-waits?session_id=1&limit=100";
  const replyPath = "/api/bot-waits/12/reply?session_id=1&offset=0";
  const snapshot = JSON.stringify({
    session_id: 1,
    title: null,
    hidden: false,
    waits: [],
    next_before: null,
  });

  it("reads snapshots and originals without changing the log or sending a turn", async () => {
    route("GET", path, 200, snapshot);
    route(
      "GET",
      replyPath,
      200,
      JSON.stringify({
        job_id: 12,
        target_bot_id: 2,
        target_bot_name: "Mochi",
        text: "The original reply",
        offset: 0,
        next: null,
      }),
    );
    const { engine, state, socket } = await online([event(4n, "user")]);
    const events = state().events;
    const sent = socket.sent.length;
    const signal = new AbortController().signal;
    await expect(engine.botWaits(1n, null, signal)).resolves.toMatchObject({
      session_id: 1,
      waits: [],
    });
    await expect(engine.botReply(1n, 12, 0, signal)).resolves.toMatchObject({
      text: "The original reply",
    });
    expect(calls.slice(-2)).toEqual([
      { method: "GET", url: path, authorization: `Bearer ${KEY}`, body: null },
      {
        method: "GET",
        url: replyPath,
        authorization: `Bearer ${KEY}`,
        body: null,
      },
    ]);
    expect(state().events).toBe(events);
    expect(socket.sent).toHaveLength(sent);
    expect(state().error).toBeNull();
  });

  it.each(["waits", "reply"])(
    "unpairs on an unauthorized %s read",
    async (kind) => {
      route(
        "GET",
        kind === "waits" ? path : replyPath,
        401,
        `{"error":"unauthorized"}`,
      );
      const { engine, state } = await online();
      const signal = new AbortController().signal;
      await expect(
        kind === "waits"
          ? engine.botWaits(1n, null, signal)
          : engine.botReply(1n, 12, 0, signal),
      ).rejects.toMatchObject({ status: 401 });
      await settle();
      expect(state().status).toBe("unpaired");
      expect(clearKey).toHaveBeenCalledOnce();
    },
  );

  it("discards a late snapshot from a pairing that was removed", async () => {
    const { engine } = await online();
    let finish: (response: Response) => void = () => undefined;
    const previous = globalThis.fetch;
    vi.stubGlobal("fetch", (url: string, init: RequestInit) => {
      if (url !== path) return previous(url, init);
      return new Promise<Response>((resolve) => {
        finish = resolve;
      });
    });
    const pending = engine.botWaits(1n, null, new AbortController().signal);
    engine.disconnect();
    finish(new Response(snapshot));
    await expect(pending).rejects.toMatchObject({ code: "stale" });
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
      socket.receive(ready(2n, latest().cursor));
    });
    await act(settle);
    expect(engine?.status).toBe("online");
    expect(engine?.key).toBe(KEY);

    view.unmount();
    expect(socket.closed).toBe(true);
  });

  it("refuses stale actions even with identical device, chat and bot IDs", async () => {
    vi.mocked(loadKey).mockResolvedValue(KEY);
    const view = renderHook(useEngine);
    await act(settle);
    act(() => {
      latest().open();
      latest().receive(event(1n, "user", { text: "private" }));
      latest().receive(ready(2n, 1n));
    });
    await act(settle);
    const old = view.result.current;
    route(
      "POST",
      "/api/pair",
      200,
      `{"id":2,"key":"${OTHER_KEY}","kind":"device"}`,
    );
    act(() => {
      old.pair(TOKEN);
    });
    await act(settle);
    const socket = latest();
    act(() => {
      socket.open();
      socket.receive(ready(2n, latest().cursor));
    });
    await act(settle);
    expect(view.result.current).toMatchObject({
      status: "online",
      key: OTHER_KEY,
      events: [],
      deviceId: 2n,
    });
    expect(old.send(1n, "wrong account")).toBe(false);
    old.decide(1n, true);
    old.disconnect();
    expect(socket.closed).toBe(false);
    expect(socket.sent.map(({ case: kind }) => kind)).toEqual([
      "authenticate",
      "subscribe",
    ]);
    expect(view.result.current.send(1n, "right account")).toBe(true);
    view.unmount();
  });

  it("tells what failed in the language of the app, also after a change", async () => {
    onTestFinished(async () => {
      await setLocale("en");
      localStorage.clear();
    });
    const view = renderHook(useEngine);
    await act(settle);
    act(() => {
      view.result.current.pair("not a link");
    });
    expect(view.result.current.error).toBe(MESSAGES.notALink);
    await act(() => setLocale("ko"));
    expect(view.result.current.error).toBe(
      "연결 링크나 64자 토큰을 붙여넣어 주세요.",
    );
    expect(MESSAGES.notALink).toBe(view.result.current.error);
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
