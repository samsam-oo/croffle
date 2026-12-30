import { create } from "@bufbuild/protobuf";

import type { Event } from "../../generated/croffle/v1/envelope_pb";
import {
  AuthenticateSchema,
  PingSchema,
} from "../../generated/croffle/v1/envelope_pb";
import {
  RpcCancelSchema,
  RpcChunkSchema,
  type RpcDownload,
  type RpcFrame,
  type RpcListFiles,
  type RpcMarkRead,
  RpcSubscribeSchema,
  type RpcUpload,
} from "../../generated/croffle/v1/rpc_pb";
import {
  decodeRpc,
  encodeRpc,
  RPC_CHUNK_BYTES,
  RPC_MAX_BYTES,
  RPC_PROTOCOL,
} from "./rpcWire";

export type RpcRequest =
  | { case: "markRead"; value: RpcMarkRead }
  | { case: "listFiles"; value: RpcListFiles }
  | { case: "download"; value: RpcDownload }
  | { case: "upload"; value: RpcUpload; bytes: Blob };

export class RpcError extends Error {
  readonly code: string;

  constructor(code: string) {
    super(code);
    this.name = "RpcError";
    this.code = code;
  }
}

const DEFAULT_TIMEOUT = 30_000;
const MAX_TIMEOUT = 180_000;
const AUTH_TIMEOUT = 10_000;
const PING_INTERVAL = 25_000;
const PONG_TIMEOUT = 10_000;
const MAX_CALLS = 16;
const MAX_UPLOADS = 6;
const BUFFER_LIMIT = 2 * RPC_MAX_BYTES;

type Entry = {
  id: number;
  sent: boolean;
  deadline: number;
  timer: ReturnType<typeof setTimeout> | undefined;
} & (
  | {
      kind: "call";
      request: RpcRequest;
      resolve: (payload: RpcFrame["payload"]) => void;
      reject: (error: RpcError) => void;
      detach: () => void;
      offset: number;
      reading: boolean;
      finished: boolean;
    }
  | {
      kind: "subscription";
      cursor: bigint;
      subscribed: boolean;
      onEvent: (event: Event) => void;
      onError: (code: string) => void;
    }
);

interface Outbound {
  socket: WebSocket;
  entry?: Entry;
  payload: RpcFrame["payload"];
  id: number;
  start: boolean;
}

/** One lazy socket per paired key, with bounded multiplexing and safe retries. */
export class RpcClient {
  readonly #key: string;
  #socket: WebSocket | undefined;
  #ready = false;
  #terminal: string | undefined;
  #nextId = 1;
  #entries = new Set<Entry>();
  #ids = new Map<number, Entry>();
  #outbound: Outbound[] = [];
  #drainTimer: ReturnType<typeof setTimeout> | undefined;
  #reconnectTimer: ReturnType<typeof setTimeout> | undefined;
  #authTimer: ReturnType<typeof setTimeout> | undefined;
  #pingTimer: ReturnType<typeof setTimeout> | undefined;
  #pongTimer: ReturnType<typeof setTimeout> | undefined;
  #retry = 0;
  #nonce = 0n;
  #awaitingPong: bigint | undefined;

  constructor(key: string) {
    this.#key = key;
  }

  call(
    request: RpcRequest,
    options: { timeoutMs?: number; signal?: AbortSignal } = {},
  ): Promise<RpcFrame["payload"]> {
    const timeout = options.timeoutMs ?? DEFAULT_TIMEOUT;
    if (this.#terminal !== undefined) {
      return Promise.reject(new RpcError(this.#terminal));
    }
    if (options.signal?.aborted)
      return Promise.reject(new RpcError("cancelled"));
    if (!Number.isInteger(timeout) || timeout < 1 || timeout > MAX_TIMEOUT) {
      return Promise.reject(new RpcError("invalid"));
    }
    let uploads = 0;
    if (request.case === "upload") {
      for (const entry of this.#entries) {
        if (entry.kind === "call" && entry.request.case === "upload") uploads++;
      }
    }
    if (this.#entries.size >= MAX_CALLS || uploads >= MAX_UPLOADS) {
      return Promise.reject(new RpcError("limited"));
    }
    if (
      request.case === "upload" &&
      (request.value.token.length !== 16 ||
        request.bytes.size !== request.value.size + request.value.textSize)
    ) {
      return Promise.reject(new RpcError("invalid"));
    }
    return new Promise((resolve, reject) => {
      const abort = () => {
        this.#fail(entry, "cancelled", true);
      };
      const entry: Entry = {
        kind: "call",
        id: 0,
        sent: false,
        deadline: Date.now() + timeout,
        timer: undefined,
        request,
        resolve,
        reject,
        detach: () => {
          options.signal?.removeEventListener("abort", abort);
        },
        offset: 0,
        reading: false,
        finished: false,
      };
      this.#entries.add(entry);
      options.signal?.addEventListener("abort", abort, { once: true });
      this.#deadline(entry);
      this.#connect();
      if (this.#ready) this.#start(entry);
    });
  }

  subscribe(
    after: bigint,
    onEvent: (event: Event) => void,
    onError: (code: string) => void,
  ): () => void {
    let hasSubscription = false;
    for (const entry of this.#entries) {
      if (entry.kind === "subscription") {
        hasSubscription = true;
        break;
      }
    }
    const error =
      this.#terminal ??
      (after < 0n
        ? "invalid"
        : this.#entries.size >= MAX_CALLS || hasSubscription
          ? "limited"
          : undefined);
    if (error !== undefined) {
      onError(error);
      return () => undefined;
    }
    const entry: Entry = {
      kind: "subscription",
      id: 0,
      sent: false,
      deadline: Date.now() + DEFAULT_TIMEOUT,
      timer: undefined,
      cursor: after,
      subscribed: false,
      onEvent,
      onError,
    };
    this.#entries.add(entry);
    this.#deadline(entry);
    this.#connect();
    if (this.#ready) this.#start(entry);
    return () => {
      this.#remove(entry, true);
    };
  }

  close(): void {
    this.#stop("closed");
  }

  #deadline(entry: Entry): void {
    clearTimeout(entry.timer);
    entry.timer = setTimeout(
      () => {
        this.#fail(entry, "timeout", true);
      },
      Math.max(0, entry.deadline - Date.now()),
    );
  }

  #connect(): void {
    if (
      this.#terminal !== undefined ||
      this.#socket !== undefined ||
      this.#reconnectTimer !== undefined ||
      this.#entries.size === 0
    )
      return;
    const url = new URL("/rpc", window.location.href);
    url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
    let socket: WebSocket;
    try {
      socket = new WebSocket(url.href, RPC_PROTOCOL);
    } catch {
      this.#reconnect();
      return;
    }
    this.#socket = socket;
    this.#nextId = 1;
    socket.binaryType = "arraybuffer";
    this.#authTimer = setTimeout(() => {
      this.#lost(socket);
    }, AUTH_TIMEOUT);
    socket.onopen = () => {
      if (this.#socket !== socket) return;
      if (socket.protocol !== RPC_PROTOCOL) {
        this.#stop("invalid");
        return;
      }
      this.#queue(0, {
        case: "authenticate",
        value: create(AuthenticateSchema, { key: this.#key }),
      });
    };
    socket.onmessage = (message) => {
      if (this.#socket !== socket) return;
      if (!(message.data instanceof ArrayBuffer)) {
        this.#stop("invalid");
        return;
      }
      const frame = decodeRpc(new Uint8Array(message.data));
      if (frame?.timeoutMs !== 0) {
        this.#stop("invalid");
        return;
      }
      this.#receive(socket, frame);
    };
    socket.onclose = () => {
      this.#lost(socket);
    };
    socket.onerror = () => {
      this.#lost(socket);
    };
  }

  #start(entry: Entry): void {
    if (!this.#ready || !this.#entries.has(entry) || entry.id !== 0) return;
    if (entry.deadline <= Date.now()) {
      this.#fail(entry, "timeout", false);
      return;
    }
    if (this.#nextId > 0xffff_ffff) {
      if (this.#socket !== undefined) this.#lost(this.#socket);
      return;
    }
    entry.id = this.#nextId++;
    entry.sent = false;
    this.#ids.set(entry.id, entry);
    const payload =
      entry.kind === "subscription"
        ? {
            case: "subscribe" as const,
            value: create(RpcSubscribeSchema, { after: entry.cursor }),
          }
        : ({
            case: entry.request.case,
            value: entry.request.value,
          } as RpcFrame["payload"]);
    this.#queue(entry.id, payload, entry, true);
  }

  #queue(
    id: number,
    payload: RpcFrame["payload"],
    entry?: Entry,
    start = false,
  ): void {
    const socket = this.#socket;
    if (socket === undefined) return;
    // Repeated cancellation must not grow an unbounded queue behind a
    // stalled browser send buffer. Reconnect discards unsent control frames.
    if (this.#outbound.length >= 64) {
      this.#lost(socket);
      return;
    }
    this.#outbound.push({
      socket,
      id,
      payload,
      start,
      ...(entry ? { entry } : {}),
    });
    this.#drain();
  }

  #drain(): void {
    clearTimeout(this.#drainTimer);
    this.#drainTimer = undefined;
    while (this.#outbound.length > 0) {
      const item = this.#outbound[0];
      if (item === undefined) break;
      const { socket, entry, id } = item;
      if (
        this.#socket !== socket ||
        (entry !== undefined && (!this.#entries.has(entry) || entry.id !== id))
      ) {
        this.#outbound.shift();
        continue;
      }
      if (socket.bufferedAmount > BUFFER_LIMIT - RPC_MAX_BYTES) {
        this.#drainTimer = setTimeout(() => {
          this.#drain();
        }, 10);
        return;
      }
      this.#outbound.shift();
      if (entry !== undefined && item.start && entry.deadline <= Date.now()) {
        this.#fail(entry, "timeout", false);
        continue;
      }
      try {
        const timeout =
          item.start && entry !== undefined
            ? Math.min(MAX_TIMEOUT, Math.max(1, entry.deadline - Date.now()))
            : 0;
        socket.send(encodeRpc(id, timeout, item.payload));
        if (item.start && entry !== undefined) entry.sent = true;
      } catch (error) {
        if (error instanceof RangeError && entry !== undefined) {
          this.#fail(entry, "invalid", false);
          continue;
        }
        this.#lost(socket);
        return;
      }
    }
  }

  #receive(socket: WebSocket, frame: RpcFrame): void {
    const payload = frame.payload;
    if (frame.id === 0) {
      if (payload.case === "error") {
        const { code } = payload.value;
        if (
          code === "limited" ||
          code === "unavailable" ||
          code === "timeout"
        ) {
          this.#lost(socket);
        } else {
          this.#stop(code);
        }
      } else if (
        payload.case === "ready" &&
        !this.#ready &&
        payload.value.deviceId > 0n
      ) {
        clearTimeout(this.#authTimer);
        this.#ready = true;
        this.#retry = 0;
        this.#schedulePing(socket);
        for (const entry of this.#entries) this.#start(entry);
      } else if (
        payload.case === "ping" &&
        this.#ready &&
        payload.value.nonce === this.#awaitingPong
      ) {
        clearTimeout(this.#pongTimer);
        this.#awaitingPong = undefined;
        this.#schedulePing(socket);
      } else {
        this.#stop("invalid");
      }
      return;
    }
    if (!this.#ready) {
      this.#stop("invalid");
      return;
    }
    const entry = this.#ids.get(frame.id);
    // Canceled/deadline-expired calls may still have a result in flight.
    if (entry === undefined) return;
    if (payload.case === "error") {
      this.#fail(entry, payload.value.code, false);
      return;
    }
    if (entry.kind === "subscription") {
      if (payload.case === "event") {
        if (payload.value.cursor <= entry.cursor) return;
        // Advance only after the consumer applied the event successfully.
        try {
          entry.onEvent(payload.value);
        } catch {
          this.#fail(entry, "internal", true);
          return;
        }
        if (this.#entries.has(entry)) entry.cursor = payload.value.cursor;
      } else if (
        payload.case === "subscribed" &&
        !entry.subscribed &&
        payload.value.through >= entry.cursor
      ) {
        entry.cursor = payload.value.through;
        entry.subscribed = true;
        clearTimeout(entry.timer);
        entry.timer = undefined;
      } else {
        this.#stop("invalid");
      }
      return;
    }
    if (entry.request.case === "upload" && payload.case === "credit") {
      if (
        entry.reading ||
        entry.finished ||
        payload.value.offset !== entry.offset
      ) {
        this.#stop("invalid");
        return;
      }
      void this.#chunk(socket, entry);
      return;
    }
    const expected = {
      markRead: "ok",
      listFiles: "files",
      download: "data",
      upload: "uploaded",
    }[entry.request.case];
    if (payload.case !== expected) {
      this.#stop("invalid");
      return;
    }
    if (entry.request.case === "download" && payload.case === "data") {
      const { offset, size, data } = payload.value;
      if (
        offset !== entry.request.value.offset ||
        offset > size ||
        data.length !== Math.min(RPC_CHUNK_BYTES, size - offset)
      ) {
        this.#stop("invalid");
        return;
      }
    }
    this.#remove(entry, false);
    entry.resolve(payload);
  }

  async #chunk(
    socket: WebSocket,
    entry: Extract<Entry, { kind: "call" }>,
  ): Promise<void> {
    if (entry.request.case !== "upload") return;
    const id = entry.id;
    const offset = entry.offset;
    entry.reading = true;
    let data: Uint8Array;
    try {
      data = new Uint8Array(
        await entry.request.bytes
          .slice(offset, offset + RPC_CHUNK_BYTES)
          .arrayBuffer(),
      );
    } catch {
      if (
        this.#socket === socket &&
        entry.id === id &&
        this.#entries.has(entry)
      ) {
        this.#fail(entry, "invalid", true);
      }
      return;
    }
    if (this.#socket !== socket || entry.id !== id || !this.#entries.has(entry))
      return;
    entry.reading = false;
    entry.offset += data.length;
    entry.finished = entry.offset === entry.request.bytes.size;
    this.#queue(
      id,
      { case: "chunk", value: create(RpcChunkSchema, { offset, data }) },
      entry,
    );
  }

  #schedulePing(socket: WebSocket): void {
    clearTimeout(this.#pingTimer);
    this.#pingTimer = setTimeout(() => {
      if (this.#socket !== socket) return;
      this.#awaitingPong = ++this.#nonce;
      this.#queue(0, {
        case: "ping",
        value: create(PingSchema, { nonce: this.#nonce }),
      });
      this.#pongTimer = setTimeout(() => {
        this.#lost(socket);
      }, PONG_TIMEOUT);
    }, PING_INTERVAL);
  }

  #remove(entry: Entry, cancel: boolean): void {
    if (!this.#entries.delete(entry)) return;
    this.#ids.delete(entry.id);
    clearTimeout(entry.timer);
    if (entry.kind === "call") entry.detach();
    if (cancel && entry.sent && this.#ready) {
      this.#queue(entry.id, { case: "cancel", value: create(RpcCancelSchema) });
    }
    if (this.#entries.size === 0) {
      clearTimeout(this.#reconnectTimer);
      this.#reconnectTimer = undefined;
    }
  }

  #fail(entry: Entry, code: string, cancel: boolean): void {
    if (!this.#entries.has(entry)) return;
    this.#remove(entry, cancel);
    if (entry.kind === "call") entry.reject(new RpcError(code));
    else entry.onError(code);
  }

  #clearSocket(): void {
    const socket = this.#socket;
    this.#socket = undefined;
    this.#ready = false;
    this.#ids.clear();
    this.#outbound = [];
    clearTimeout(this.#authTimer);
    clearTimeout(this.#pingTimer);
    clearTimeout(this.#pongTimer);
    clearTimeout(this.#drainTimer);
    this.#awaitingPong = undefined;
    if (socket !== undefined) {
      socket.onopen = null;
      socket.onmessage = null;
      socket.onclose = null;
      socket.onerror = null;
      socket.close();
    }
  }

  #lost(socket: WebSocket): void {
    if (this.#socket !== socket) return;
    this.#clearSocket();
    for (const entry of this.#entries) {
      entry.id = 0;
      entry.sent = false;
      if (entry.kind === "call") {
        // These are all explicitly retry-safe: monotone read marks, read-only
        // methods, and device/token-deduplicated uploads. No generic replay.
        entry.offset = 0;
        entry.reading = false;
        entry.finished = false;
      } else if (entry.subscribed) {
        entry.subscribed = false;
        entry.deadline = Date.now() + DEFAULT_TIMEOUT;
        this.#deadline(entry);
      }
    }
    this.#reconnect();
  }

  #reconnect(): void {
    if (this.#terminal !== undefined || this.#entries.size === 0) return;
    const delay = Math.min(250 * 2 ** Math.min(this.#retry++, 5), 8_000);
    this.#reconnectTimer = setTimeout(() => {
      this.#reconnectTimer = undefined;
      this.#connect();
    }, delay);
  }

  #stop(code: string): void {
    if (this.#terminal !== undefined) return;
    this.#terminal = code;
    clearTimeout(this.#reconnectTimer);
    this.#reconnectTimer = undefined;
    this.#clearSocket();
    let subscription: Entry | undefined;
    for (const entry of this.#entries) {
      if (entry.kind === "subscription") subscription = entry;
      else this.#fail(entry, code, false);
    }
    // Consumer callbacks may throw; all unary work is already settled.
    if (subscription !== undefined) this.#fail(subscription, code, false);
  }
}

const clients = new Map<string, RpcClient>();

export function rpcFor(key: string): RpcClient {
  let client = clients.get(key);
  if (client === undefined) {
    client = new RpcClient(key);
    clients.set(key, client);
  }
  return client;
}

export function closeRpc(key: string): void {
  const client = clients.get(key);
  clients.delete(key);
  client?.close();
}
