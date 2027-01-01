import { create } from "@bufbuild/protobuf";

import type {
  Decide,
  Event,
  Ready,
  SendChat,
} from "../../generated/croffle/v1/envelope_pb";
import {
  AuthenticateSchema,
  PingSchema,
} from "../../generated/croffle/v1/envelope_pb";
import {
  RpcCancelSchema,
  RpcChunkSchema,
  type RpcDownload,
  type RpcFrame,
  type RpcInvoke,
  type RpcListFiles,
  type RpcMarkRead,
  type RpcMethod,
  type RpcReply,
  RpcSubscribeSchema,
  type RpcUpload,
} from "../../generated/croffle/v1/rpc_pb";
import {
  decodeRpc,
  encodeRpc,
  knownMethods,
  RPC_CHUNK_BYTES,
  RPC_MAX_BYTES,
  RPC_MAX_INPUT_BYTES,
  RPC_MAX_REPLY_BYTES,
  RPC_PROTOCOL,
} from "./rpcWire";

export type RpcRequest =
  | { case: "markRead"; value: RpcMarkRead }
  | { case: "listFiles"; value: RpcListFiles }
  | { case: "download"; value: RpcDownload }
  | { case: "upload"; value: RpcUpload; bytes: Blob }
  | { case: "invoke"; value: RpcInvoke; bytes?: Blob }
  | { case: "sendChat"; value: SendChat }
  | { case: "decide"; value: Decide };

export interface RpcSubscribeOptions {
  recent?: boolean;
  /** Also friend and group chats, with `onRoomSignal` for what is not stored. */
  rooms?: boolean;
  onReady?: (ready: Ready) => void;
  onLost?: () => void;
  onChanged?: (methods: RpcMethod[]) => void;
  onRoomSignal?: (json: string) => void;
}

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
/** The same for a connection that may have died while nobody could tell. */
const WAKE_TIMEOUT = 5_000;
const MAX_CALLS = 16;
const MAX_UPLOADS = 6;
const MAX_PENDING = 256;
const MAX_PENDING_BYTES = 2 * RPC_MAX_INPUT_BYTES;
const BUFFER_LIMIT = 2 * RPC_MAX_BYTES;
export const RPC_RETRY_BASE = 1_000;
export const RPC_RETRY_MAX = 30_000;

function requestBytes(request: RpcRequest): number {
  if (request.case === "upload") return request.bytes.size;
  return request.case === "invoke" ? request.value.size : 0;
}

function streamed(request: RpcRequest): boolean {
  return (
    request.case === "upload" ||
    (request.case === "invoke" && request.value.size > RPC_CHUNK_BYTES)
  );
}

function transient(code: string): boolean {
  return code === "limited" || code === "unavailable" || code === "timeout";
}

type Entry = {
  id: number;
  sent: boolean;
  /** Of a whole call, but only of one attempt to catch up with the log. */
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
      maxBytes: number;
      reply?: { meta: RpcReply; data: Uint8Array<ArrayBuffer>; offset: number };
    }
  | {
      kind: "subscription";
      cursor: bigint;
      subscribed: boolean;
      onEvent: (event: Event) => void;
      onError: (code: string) => void;
      options: RpcSubscribeOptions;
      resumed: boolean;
    }
);

interface Outbound {
  socket: WebSocket;
  entry?: Entry;
  payload: RpcFrame["payload"];
  id: number;
  start: boolean;
}

/**
 * One lazy socket per paired key; only explicitly idempotent calls replay.
 *
 * While a subscription stands, there is always a next step with an end: every
 * connection, authentication, catch-up and ping has a deadline that leads to
 * the next attempt. Only a refusal the engine would repeat ends it.
 */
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
  /** When the socket was asked what it has not answered yet: Ready or a pong. */
  #asked: number | undefined;
  /** Nothing connects, and calls wait, until it is resumed. */
  #paused = false;
  #pendingBytes = 0;
  #replyBytes = 0;
  #scheduling = false;
  #deviceId = 0n;

  constructor(key: string) {
    this.#key = key;
  }

  call(
    request: RpcRequest,
    options: {
      timeoutMs?: number;
      signal?: AbortSignal;
      maxBytes?: number;
    } = {},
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
    const maxBytes = options.maxBytes ?? RPC_MAX_REPLY_BYTES;
    if (
      !Number.isInteger(maxBytes) ||
      maxBytes < 0 ||
      maxBytes > RPC_MAX_REPLY_BYTES
    ) {
      return Promise.reject(new RpcError("invalid"));
    }
    if (
      request.case === "upload" &&
      (request.value.token.length !== 16 ||
        request.bytes.size !== request.value.size + request.value.textSize)
    ) {
      return Promise.reject(new RpcError("invalid"));
    }
    if (
      request.case === "invoke" &&
      (!Number.isInteger(request.value.size) ||
        request.value.size < 0 ||
        request.value.size > RPC_MAX_INPUT_BYTES ||
        (request.value.size <= RPC_CHUNK_BYTES
          ? request.value.data.length !== request.value.size ||
            (request.bytes !== undefined &&
              request.bytes.size !== request.value.size)
          : request.value.data.length !== 0 ||
            request.bytes?.size !== request.value.size))
    ) {
      return Promise.reject(new RpcError("invalid"));
    }
    const bytes = requestBytes(request);
    if (
      this.#entries.size >= MAX_PENDING ||
      bytes > MAX_PENDING_BYTES - this.#pendingBytes
    ) {
      return Promise.reject(new RpcError("limited"));
    }
    // The web runtime targets ES2023, before Promise.withResolvers.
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
        maxBytes,
      };
      this.#entries.add(entry);
      this.#pendingBytes += bytes;
      options.signal?.addEventListener("abort", abort, { once: true });
      this.#deadline(entry);
      this.#connect();
      this.#schedule();
    });
  }

  subscribe(
    after: bigint,
    onEvent: (event: Event) => void,
    onError: (code: string) => void,
    options: RpcSubscribeOptions = {},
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
        : this.#entries.size >= MAX_PENDING || hasSubscription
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
      deadline: Infinity,
      timer: undefined,
      cursor: after,
      subscribed: false,
      onEvent,
      onError,
      options,
      resumed: false,
    };
    this.#entries.add(entry);
    this.#connect();
    this.#schedule();
    return () => {
      this.#remove(entry, true);
    };
  }

  close(): void {
    this.#stop("closed");
  }

  /** Resume immediately after an online/visible wake, without replaying actions. */
  reconnect(): void {
    if (this.#terminal !== undefined) return;
    if (this.#socket !== undefined) this.#lost(this.#socket);
    clearTimeout(this.#reconnectTimer);
    this.#reconnectTimer = undefined;
    this.#connect();
  }

  /**
   * The page or its network is back. Timers may have stood still and the
   * connection may be gone without a word, so nothing waits for them: an
   * open one has to answer now, and anything overdue starts over.
   */
  wake(): void {
    const socket = this.#socket;
    if (socket === undefined) this.reconnect();
    else if (this.#asked === undefined) this.#ping(socket, WAKE_TIMEOUT);
    else if (Date.now() - this.#asked >= PONG_TIMEOUT) this.reconnect();
  }

  /** Leaves no socket behind in an app that the system is about to suspend. */
  pause(): void {
    this.#paused = true;
    if (this.#socket !== undefined) this.#lost(this.#socket);
    clearTimeout(this.#reconnectTimer);
    this.#reconnectTimer = undefined;
  }

  resume(): void {
    this.#paused = false;
    this.#connect();
  }

  #deadline(entry: Entry): void {
    clearTimeout(entry.timer);
    entry.timer = setTimeout(
      () => {
        this.#expire(entry, true);
      },
      Math.max(0, entry.deadline - Date.now()),
    );
  }

  /** A call ends; a subscription tries again on another connection. */
  #expire(entry: Entry, cancel: boolean): void {
    if (entry.kind === "call") this.#fail(entry, "timeout", cancel);
    else if (this.#socket !== undefined) this.#lost(this.#socket);
  }

  #connect(): void {
    if (
      this.#paused ||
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
      for (const entry of this.#entries) {
        if (entry.kind !== "subscription") continue;
        entry.resumed = true;
        try {
          entry.options.onLost?.();
        } catch {
          this.#fail(entry, "internal", false);
        }
      }
      return;
    }
    this.#socket = socket;
    this.#asked = Date.now();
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

  #schedule(): void {
    if (!this.#ready || this.#scheduling) return;
    this.#scheduling = true;
    try {
      let uploads = 0;
      for (const entry of this.#ids.values()) {
        if (entry.kind === "call" && streamed(entry.request)) uploads++;
      }
      // Reserve a free slot for the UI log before starting more queued reads.
      for (const entry of this.#entries) {
        if (entry.kind === "subscription" && entry.id === 0) {
          if (this.#ids.size < MAX_CALLS) this.#start(entry);
          break;
        }
      }
      for (const entry of this.#entries) {
        if (this.#socket === undefined || this.#ids.size >= MAX_CALLS) break;
        if (entry.id !== 0 || entry.kind !== "call") continue;
        const upload = streamed(entry.request);
        if (upload && uploads >= MAX_UPLOADS) continue;
        const started = this.#start(entry);
        if (upload && started) uploads++;
      }
    } finally {
      this.#scheduling = false;
    }
  }

  #start(entry: Entry): boolean {
    if (!this.#ready || !this.#entries.has(entry) || entry.id !== 0)
      return false;
    if (entry.kind === "subscription") {
      entry.deadline = Date.now() + DEFAULT_TIMEOUT;
      this.#deadline(entry);
    } else if (entry.deadline <= Date.now()) {
      this.#fail(entry, "timeout", false);
      return false;
    }
    if (this.#nextId > 0xffff_ffff) {
      if (this.#socket !== undefined) this.#lost(this.#socket);
      return false;
    }
    entry.id = this.#nextId++;
    entry.sent = false;
    this.#ids.set(entry.id, entry);
    const payload =
      entry.kind === "subscription"
        ? {
            case: "subscribe" as const,
            value: create(RpcSubscribeSchema, {
              after: entry.cursor,
              recent: entry.options.recent ?? false,
              rooms: entry.options.rooms ?? false,
            }),
          }
        : ({
            case: entry.request.case,
            value: entry.request.value,
          } as RpcFrame["payload"]);
    this.#queue(entry.id, payload, entry, true);
    return this.#ids.get(entry.id) === entry;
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
        this.#expire(entry, false);
        continue;
      }
      try {
        const timeout =
          item.start && entry !== undefined
            ? Math.min(MAX_TIMEOUT, Math.max(1, entry.deadline - Date.now()))
            : 0;
        const bytes = encodeRpc(id, timeout, item.payload);
        // A send failure is not proof that an action never reached the server.
        if (item.start && entry !== undefined) entry.sent = true;
        socket.send(bytes);
        if (
          entry?.kind === "call" &&
          item.payload.case === "chunk" &&
          this.#entries.has(entry)
        ) {
          entry.reading = false;
          entry.offset += item.payload.value.data.length;
          entry.finished = entry.offset === requestBytes(entry.request);
        }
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
        if (transient(code)) {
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
        this.#asked = undefined;
        this.#ready = true;
        this.#deviceId = payload.value.deviceId;
        this.#retry = 0;
        this.#schedulePing(socket);
        this.#schedule();
      } else if (
        payload.case === "ping" &&
        this.#ready &&
        payload.value.nonce === this.#awaitingPong
      ) {
        clearTimeout(this.#pongTimer);
        this.#asked = undefined;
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
    // Canceled/completed calls may still have a result in flight, but a
    // server cannot reply to an ID this socket has never assigned or sent.
    if (entry === undefined) {
      if (frame.id >= this.#nextId) this.#stop("invalid");
      return;
    }
    if (!entry.sent) {
      this.#stop("invalid");
      return;
    }
    if (payload.case === "error") {
      if (entry.kind === "subscription" && transient(payload.value.code)) {
        this.#lost(socket);
      } else if (payload.value.code === "unauthorized") {
        this.#stop(payload.value.code);
      } else {
        this.#fail(entry, payload.value.code, false);
      }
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
        const ready = payload.value.ready;
        if (
          (ready !== undefined &&
            (ready.deviceId !== this.#deviceId ||
              ready.cursor !== payload.value.through)) ||
          (entry.options.onReady !== undefined && ready === undefined)
        ) {
          this.#stop("invalid");
          return;
        }
        entry.cursor = payload.value.through;
        entry.subscribed = true;
        entry.deadline = Infinity;
        clearTimeout(entry.timer);
        entry.timer = undefined;
        try {
          if (ready !== undefined) entry.options.onReady?.(ready);
          if (entry.resumed && this.#entries.has(entry)) {
            entry.options.onChanged?.([]);
          }
        } catch {
          this.#fail(entry, "internal", true);
        }
      } else if (payload.case === "roomSignal" && entry.subscribed) {
        try {
          entry.options.onRoomSignal?.(payload.value.json);
        } catch {
          this.#fail(entry, "internal", true);
        }
      } else if (payload.case === "changed" && entry.subscribed) {
        try {
          const methods = knownMethods(payload.value.methods);
          if (methods.length || !payload.value.methods.length)
            entry.options.onChanged?.(methods);
        } catch {
          this.#fail(entry, "internal", true);
        }
      } else {
        this.#stop("invalid");
      }
      return;
    }
    if (streamed(entry.request) && payload.case === "credit") {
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
      invoke: "reply",
      sendChat: "ok",
      decide: "ok",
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
    if (entry.request.case === "invoke" && payload.case === "reply") {
      if (streamed(entry.request) && !entry.finished) {
        this.#stop("invalid");
        return;
      }
      this.#reply(entry, payload.value);
      return;
    }
    this.#remove(entry, false);
    entry.resolve(payload);
  }

  async #chunk(
    socket: WebSocket,
    entry: Extract<Entry, { kind: "call" }>,
  ): Promise<void> {
    const source =
      entry.request.case === "upload" || entry.request.case === "invoke"
        ? entry.request.bytes
        : undefined;
    if (source === undefined) return;
    const id = entry.id;
    const offset = entry.offset;
    entry.reading = true;
    let data: Uint8Array;
    try {
      data = new Uint8Array(
        await source.slice(offset, offset + RPC_CHUNK_BYTES).arrayBuffer(),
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
    if (data.length !== Math.min(RPC_CHUNK_BYTES, source.size - offset)) {
      this.#fail(entry, "invalid", true);
      return;
    }
    // Keep the credit consumed until this chunk actually leaves backpressure.
    this.#queue(
      id,
      { case: "chunk", value: create(RpcChunkSchema, { offset, data }) },
      entry,
    );
  }

  #reply(entry: Extract<Entry, { kind: "call" }>, reply: RpcReply): void {
    const { size, offset, data } = reply;
    const assembly = entry.reply;
    if (size > entry.maxBytes) {
      this.#fail(entry, "limited", true);
      return;
    }
    if (
      offset !== (assembly?.offset ?? 0) ||
      offset > size ||
      data.length !== Math.min(RPC_CHUNK_BYTES, size - offset) ||
      reply.cookie !== "" ||
      (assembly !== undefined &&
        (reply.status !== assembly.meta.status ||
          reply.etag !== assembly.meta.etag ||
          reply.browser !== assembly.meta.browser ||
          reply.mime !== assembly.meta.mime ||
          size !== assembly.meta.size))
    ) {
      this.#stop("invalid");
      return;
    }
    if (assembly === undefined && data.length === size) {
      this.#remove(entry, false);
      entry.resolve({ case: "reply", value: reply });
      return;
    }
    if (assembly === undefined) {
      if (size > RPC_MAX_REPLY_BYTES - this.#replyBytes) {
        this.#fail(entry, "limited", true);
        return;
      }
      this.#replyBytes += size;
      entry.reply = {
        // Retain metadata, not the first chunk's redundant backing buffer.
        meta: { ...reply, data: new Uint8Array(0) },
        data: new Uint8Array(size),
        offset: 0,
      };
    }
    const current = entry.reply;
    if (current === undefined) return;
    current.data.set(data, offset);
    current.offset += data.length;
    if (current.offset === size) {
      const result: RpcReply = {
        ...current.meta,
        offset: 0,
        data: current.data,
      };
      this.#remove(entry, false);
      entry.resolve({ case: "reply", value: result });
    }
  }

  #schedulePing(socket: WebSocket): void {
    clearTimeout(this.#pingTimer);
    this.#pingTimer = setTimeout(() => {
      if (this.#socket === socket) this.#ping(socket, PONG_TIMEOUT);
    }, PING_INTERVAL);
  }

  #ping(socket: WebSocket, timeout: number): void {
    clearTimeout(this.#pingTimer);
    this.#asked = Date.now();
    this.#awaitingPong = ++this.#nonce;
    this.#pongTimer = setTimeout(() => {
      this.#lost(socket);
    }, timeout);
    this.#queue(0, {
      case: "ping",
      value: create(PingSchema, { nonce: this.#nonce }),
    });
  }

  #remove(entry: Entry, cancel: boolean): void {
    if (!this.#entries.delete(entry)) return;
    this.#ids.delete(entry.id);
    clearTimeout(entry.timer);
    if (entry.kind === "call") {
      entry.detach();
      this.#pendingBytes -= requestBytes(entry.request);
      this.#releaseReply(entry);
    }
    if (cancel && entry.sent && this.#ready) {
      this.#queue(entry.id, { case: "cancel", value: create(RpcCancelSchema) });
    }
    if (this.#entries.size === 0) {
      clearTimeout(this.#reconnectTimer);
      this.#reconnectTimer = undefined;
    }
    this.#schedule();
  }

  #releaseReply(entry: Extract<Entry, { kind: "call" }>): void {
    if (entry.reply !== undefined) {
      this.#replyBytes -= entry.reply.data.length;
      delete entry.reply;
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
    this.#asked = undefined;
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
    let subscription: Extract<Entry, { kind: "subscription" }> | undefined;
    for (const entry of this.#entries) {
      if (
        entry.kind === "call" &&
        entry.sent &&
        (entry.request.case === "invoke" ||
          entry.request.case === "sendChat" ||
          entry.request.case === "decide")
      ) {
        this.#fail(entry, "disconnected", false);
        continue;
      }
      entry.id = 0;
      entry.sent = false;
      if (entry.kind === "call") {
        this.#releaseReply(entry);
        entry.offset = 0;
        entry.reading = false;
        entry.finished = false;
      } else {
        subscription = entry;
        entry.resumed = true;
        entry.subscribed = false;
        // However long the engine stays away, it is not given up.
        entry.deadline = Infinity;
        clearTimeout(entry.timer);
      }
    }
    this.#reconnect();
    if (subscription !== undefined) {
      try {
        subscription.options.onLost?.();
      } catch {
        this.#fail(subscription, "internal", false);
      }
    }
  }

  #reconnect(): void {
    if (
      this.#paused ||
      this.#terminal !== undefined ||
      this.#entries.size === 0
    )
      return;
    const delay = Math.min(
      RPC_RETRY_BASE * 2 ** Math.min(this.#retry++, 5),
      RPC_RETRY_MAX,
    );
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
