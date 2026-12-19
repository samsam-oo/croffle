/**
 * Engine connection state machine behind `useEngine`: pairing, the stored
 * device key, the authenticated `/ws` event stream with resumable cursors,
 * and the JSON API. Chat stays in memory only; nothing here is persisted
 * except the device key, through the storage feature.
 */
import type { Event } from "../../generated/croffle/v1/envelope_pb";
import type { Bot, Device, EngineStatus, NodeInfo, Stream } from "./types";

import { clearKey, loadKey, saveKey } from "../storage";
import * as api from "./http";
import {
  PROTOCOL,
  type Payload,
  authenticateFrame,
  decideFrame,
  decode,
  isChatText,
  isKey,
  pairingToken,
  pingFrame,
  sendChatFrame,
} from "./protocol";

/** First reconnect delay; doubles per failed attempt up to the maximum. */
export const RETRY_BASE_MS = 1000;
export const RETRY_MAX_MS = 30_000;
/** Interval of the node and device poll while online. */
export const POLL_MS = 15_000;
/** Watchdog tick: ping cadence and stalled-socket detection. */
export const WATCHDOG_MS = 5000;
/** Time to reach `Ready` before a connection attempt is abandoned. */
export const CONNECT_TIMEOUT_MS = 15_000;
/** Idle time after which the engine is pinged. */
export const PING_AFTER_MS = 25_000;
/** Silence after which an online socket counts as dead. */
export const DEAD_AFTER_MS = 60_000;
/** Events kept in memory; older ones are dropped first. */
export const MAX_EVENTS = 5000;
/** Characters kept of a streamed reply. */
export const MAX_STREAM_CHARS = 64 * 1024;
/** Longest bot name accepted for creation. */
const MAX_NAME_CHARS = 64;
const ALL_SCOPES = 7;

export const MESSAGES = {
  badToken:
    "This pairing link is invalid, expired, or already used. Ask for a new link.",
  nodeToken:
    "This link pairs a node, not an app. Use it with croffle-node pair and ask for a new device link.",
  pairLimited: "Too many pairing attempts. Wait a minute and try again.",
  saveFailed:
    "Could not store the device key on this device, so the new pairing was undone. Fix the key store, then pair again with a new link.",
  storeFailed:
    "The device key store could not be read, so pairing is blocked and the link was not used. Unlock the system keychain or clear this site's stored data, then try again.",
  storeUnsupported:
    "This device has no supported secure key store, so it cannot be paired here. The link was not used; open it in a browser or the desktop app.",
  clearFailed:
    "Could not remove the stored device key. Close the app and try again.",
  unauthorized:
    "This device was revoked or its key is no longer valid. Pair it again.",
  unreachable: "Cannot reach the engine. Retrying…",
  requestFailed: "Cannot reach the engine. Check the connection and try again.",
  notConnected: "Not connected to the engine. Try again once it is online.",
  forbidden: "This device may not do that.",
  conflict: "Another device already handled this.",
  limited: "Too many requests. Wait a moment and try again.",
  invalid: "The engine refused this request. Check it and try again.",
  unavailable: "The engine could not finish this request. Try again.",
  stranded: (id: number) =>
    `Could not undo the new pairing: device ${String(id)} is still active. Revoke device ${String(id)} from another paired device or with croffle-engine revoke ${String(id)}.`,
} as const;

export interface Snapshot {
  status: EngineStatus;
  error: string | null;
  deviceId: bigint;
  key: string;
  bots: readonly Bot[];
  nodes: readonly NodeInfo[];
  devices: readonly Device[];
  events: readonly Event[];
  stream: Stream | null;
}

type Resource = "bots" | "nodes" | "devices";
type Blocked = "unsupported" | "failed" | null;

function codeMessage(code: string): string {
  switch (code) {
    case "unauthorized":
      return MESSAGES.unauthorized;
    case "forbidden":
      return MESSAGES.forbidden;
    case "conflict":
      return MESSAGES.conflict;
    case "limited":
      return MESSAGES.limited;
    case "invalid":
      return MESSAGES.invalid;
    default:
      return MESSAGES.unavailable;
  }
}

export class EngineClient {
  #snapshot: Snapshot;
  readonly #listeners = new Set<() => void>();

  #running = false;
  #loading: Promise<Blocked> | null = null;
  #loaded = false;
  /** Why the key store cannot be used; pairing is refused while set. */
  #blocked: Blocked = null;
  #pairing = false;
  /** Bumped on disconnect, so a pairing still in flight is discarded. */
  #epoch = 0;

  #key = "";
  #error: string | null = null;
  #deviceId = 0n;
  #bots: readonly Bot[] = [];
  #nodes: readonly NodeInfo[] = [];
  #devices: readonly Device[] = [];
  #events: Event[] = [];
  /** Published copy of `#events`, replaced whenever they change. */
  #published: readonly Event[] = [];
  #stream: Stream | null = null;

  #socket: WebSocket | null = null;
  #ready = false;
  /** Connection attempts that failed since the last `Ready`. */
  #failures = 0;
  /** The log is stale (engine `conflict` on resume); replay from zero. */
  #reset = false;
  #cursor = 0n;
  #openedAt = 0;
  #lastFrame = 0;
  #lastPing = 0;
  #nonce = 0n;
  #retry: number | undefined;
  #watchdog: number | undefined;
  #poll: number | undefined;
  readonly #requests: Record<Resource, number> = {
    bots: 0,
    nodes: 0,
    devices: 0,
  };

  constructor() {
    this.#snapshot = this.#build();
  }

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  readonly getSnapshot = (): Snapshot => this.#snapshot;

  /** Loads the stored key once and connects; safe to call again after stop. */
  readonly start = (): void => {
    if (this.#running) {
      return;
    }
    this.#running = true;
    window.addEventListener("online", this.#onOnline);
    if (this.#loaded) {
      this.#connect();
    } else {
      void this.#load();
    }
  };

  /** Closes the socket and timers; an in-flight pairing still completes. */
  readonly stop = (): void => {
    if (!this.#running) {
      return;
    }
    this.#running = false;
    window.removeEventListener("online", this.#onOnline);
    this.#close();
    this.#emit();
  };

  readonly pair = (input: string): void => {
    if (this.#pairing) {
      return;
    }
    const parsed = pairingToken(input, window.location.origin);
    if ("error" in parsed) {
      this.#error = parsed.error;
      this.#emit();
      return;
    }
    this.#pairing = true;
    this.#error = null;
    this.#emit();
    void this.#redeem(parsed.token);
  };

  /** Forgets the key on this device; the engine keeps the device listed. */
  readonly disconnect = (): void => {
    this.#epoch += 1;
    this.#forget(null);
  };

  readonly send = (sessionId: bigint, text: string): boolean => {
    const socket = this.#socket;
    if (
      socket === null ||
      !this.#ready ||
      sessionId <= 0n ||
      !isChatText(text)
    ) {
      return false;
    }
    socket.send(sendChatFrame(sessionId, text));
    return true;
  };

  readonly decide = (approvalId: bigint, approve: boolean): void => {
    const socket = this.#socket;
    if (socket === null || !this.#ready) {
      this.#error = MESSAGES.notConnected;
      this.#emit();
      return;
    }
    if (approvalId > 0n) {
      socket.send(decideFrame(approvalId, approve));
    }
  };

  readonly grant = (nodeId: number, scopes: number): void => {
    if (
      !Number.isSafeInteger(nodeId) ||
      nodeId <= 0 ||
      !Number.isInteger(scopes) ||
      scopes < 0 ||
      scopes > ALL_SCOPES
    ) {
      return;
    }
    this.#act(
      (key) => api.grantNode(key, nodeId, scopes),
      (node) => {
        this.#requests.nodes += 1;
        this.#nodes = this.#nodes.map((known) =>
          known.id === node.id ? node : known,
        );
      },
    );
  };

  readonly revoke = (id: number): void => {
    if (!Number.isSafeInteger(id) || id <= 0) {
      return;
    }
    this.#act(
      (key) => api.revokeDevice(key, id),
      () => {
        if (BigInt(id) === this.#deviceId) {
          this.#forget(null);
        } else {
          this.#fetch("devices");
        }
      },
    );
  };

  readonly createBot = (name: string): void => {
    const trimmed = name.trim();
    const chars = Array.from(trimmed).length;
    if (chars === 0 || chars > MAX_NAME_CHARS || /\p{Cc}/u.test(trimmed)) {
      this.#error = MESSAGES.invalid;
      this.#emit();
      return;
    }
    this.#act(
      (key) => api.createBot(key, trimmed),
      () => {
        this.#fetch("bots");
      },
    );
  };

  readonly refresh = (): void => {
    this.#fetch("bots");
    this.#fetch("nodes");
    this.#fetch("devices");
  };

  #build(): Snapshot {
    return {
      status: this.#status(),
      error: this.#error,
      deviceId: this.#deviceId,
      key: this.#key,
      bots: this.#bots,
      nodes: this.#nodes,
      devices: this.#devices,
      events: this.#published,
      stream: this.#stream,
    };
  }

  #status(): EngineStatus {
    if (this.#pairing) {
      return "pairing";
    }
    if (!this.#loaded) {
      return "connecting";
    }
    if (this.#key === "") {
      return "unpaired";
    }
    if (this.#ready) {
      return "online";
    }
    return this.#failures === 0 ? "connecting" : "offline";
  }

  #emit(): void {
    this.#snapshot = this.#build();
    for (const listener of this.#listeners) {
      listener();
    }
  }

  /** Loads the stored key once; resolves to why the store is unusable. */
  #load(): Promise<Blocked> {
    this.#loading ??= (async () => {
      let key: string | null;
      try {
        key = await loadKey();
        if (key !== null && !isKey(key)) {
          throw new Error("unreadable device key");
        }
        if (this.#blocked !== null) {
          this.#error = null;
        }
        this.#blocked = null;
      } catch (error) {
        key = null;
        // The native shell rejects with the keychain's code as the cause.
        this.#blocked =
          error instanceof Error && error.cause === "unsupported"
            ? "unsupported"
            : "failed";
        this.#error = this.#blockedMessage();
      }
      this.#loaded = true;
      if (key !== null && this.#key === "") {
        this.#key = key;
        this.#connect();
      }
      this.#emit();
      return this.#blocked;
    })();
    return this.#loading;
  }

  async #redeem(token: string): Promise<void> {
    const epoch = this.#epoch;
    if (!(await this.#storeReady())) {
      this.#pairing = false;
      this.#error = this.#blockedMessage();
      this.#emit();
      return;
    }
    let paired: api.Paired;
    try {
      paired = await api.redeem(token);
      if (paired.kind !== "device") {
        throw new api.RequestError(0, "node");
      }
    } catch (error) {
      this.#pairing = false;
      this.#error = this.#pairingMessage(error);
      this.#emit();
      return;
    }
    if (epoch !== this.#epoch) {
      // Disconnected meanwhile: the new device must not stay paired.
      await this.#undo(paired, null);
      return;
    }
    try {
      await saveKey(paired.key);
    } catch {
      // The previous key, if any, stays in use.
      await this.#undo(paired, MESSAGES.saveFailed);
      return;
    }
    if (epoch !== this.#epoch) {
      this.#forget(null);
      await this.#undo(paired, null);
      return;
    }
    this.#pairing = false;
    this.#close();
    this.#clearData();
    this.#key = paired.key;
    this.#error = null;
    this.#connect();
    this.#emit();
  }

  /**
   * Whether the key store can hold a new key, checked before a token is
   * redeemed so that a refused store never consumes it. A store that failed
   * to load is retried once; if the retry finds an existing pairing, that
   * pairing is kept and nothing is redeemed.
   */
  async #storeReady(): Promise<boolean> {
    const blocked = await this.#load();
    if (blocked !== "failed") {
      return blocked === null;
    }
    this.#loading = null;
    const retried = await this.#load();
    return retried === null && this.#key === "";
  }

  #blockedMessage(): string | null {
    switch (this.#blocked) {
      case "unsupported":
        return MESSAGES.storeUnsupported;
      case "failed":
        return MESSAGES.storeFailed;
      case null:
        return null;
    }
  }

  /** Revokes a device this client paired but cannot keep, with its own key. */
  async #undo(paired: api.Paired, error: string | null): Promise<void> {
    let undone = true;
    try {
      await api.revokeDevice(paired.key, paired.id);
    } catch {
      undone = false;
    }
    this.#pairing = false;
    this.#error = undone ? error : MESSAGES.stranded(paired.id);
    this.#emit();
  }

  #pairingMessage(error: unknown): string {
    if (!(error instanceof api.RequestError)) {
      return MESSAGES.requestFailed;
    }
    if (error.code === "node") {
      return MESSAGES.nodeToken;
    }
    if (error.status === 429) {
      return MESSAGES.pairLimited;
    }
    return error.status === 401 || error.status === 400
      ? MESSAGES.badToken
      : codeMessage(error.code);
  }

  /** Drops the key here and in storage, with all engine data. */
  #forget(error: string | null): void {
    this.#close();
    this.#clearData();
    this.#key = "";
    this.#error = error;
    this.#emit();
    clearKey().catch(() => {
      this.#error = MESSAGES.clearFailed;
      this.#emit();
    });
  }

  #clearData(): void {
    this.#deviceId = 0n;
    this.#bots = [];
    this.#nodes = [];
    this.#devices = [];
    this.#events = [];
    this.#published = [];
    this.#stream = null;
    this.#cursor = 0n;
    this.#failures = 0;
    this.#reset = false;
  }

  readonly #onOnline = (): void => {
    if (this.#socket === null && this.#retry !== undefined) {
      this.#connect();
    }
  };

  #connect(): void {
    if (!this.#running || this.#key === "" || this.#socket !== null) {
      return;
    }
    window.clearTimeout(this.#retry);
    this.#retry = undefined;
    const url = new URL("/ws", window.location.href);
    url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
    url.search = "";
    url.hash = "";
    const socket = new WebSocket(url.href, PROTOCOL);
    socket.binaryType = "arraybuffer";
    this.#socket = socket;
    this.#openedAt = Date.now();
    const key = this.#key;
    socket.onopen = () => {
      if (socket !== this.#socket) {
        return;
      }
      if (socket.protocol !== PROTOCOL) {
        this.#drop(socket);
        return;
      }
      socket.send(authenticateFrame(key, this.#cursor));
    };
    socket.onmessage = (message: MessageEvent<unknown>) => {
      this.#receive(socket, message.data);
    };
    socket.onclose = () => {
      this.#closed(socket);
    };
    this.#watchdog = window.setInterval(this.#watch, WATCHDOG_MS);
  }

  readonly #watch = (): void => {
    const socket = this.#socket;
    if (socket === null) {
      return;
    }
    const now = Date.now();
    if (!this.#ready) {
      if (now - this.#openedAt > CONNECT_TIMEOUT_MS) {
        this.#drop(socket);
      }
      return;
    }
    if (now - this.#lastFrame > DEAD_AFTER_MS) {
      this.#drop(socket);
    } else if (
      now - Math.max(this.#lastFrame, this.#lastPing) >
      PING_AFTER_MS
    ) {
      this.#lastPing = now;
      this.#nonce += 1n;
      socket.send(pingFrame(this.#nonce));
    }
  };

  /** Closes the socket without a reconnect. */
  #close(): void {
    const socket = this.#socket;
    this.#socket = null;
    this.#ready = false;
    this.#stream = null;
    window.clearTimeout(this.#retry);
    window.clearInterval(this.#watchdog);
    window.clearInterval(this.#poll);
    this.#retry = undefined;
    this.#watchdog = undefined;
    this.#poll = undefined;
    if (socket !== null) {
      socket.onopen = null;
      socket.onmessage = null;
      socket.onclose = null;
      socket.close();
    }
  }

  /** Abandons a broken socket and reconnects. */
  #drop(socket: WebSocket): void {
    socket.onclose = null;
    socket.close();
    this.#closed(socket);
  }

  #closed(socket: WebSocket): void {
    if (socket !== this.#socket) {
      return;
    }
    this.#close();
    if (this.#reset) {
      this.#reset = false;
      this.#connect();
    } else {
      this.#failures += 1;
      this.#error ??= MESSAGES.unreachable;
      const delay = Math.min(
        RETRY_MAX_MS,
        RETRY_BASE_MS * 2 ** Math.min(this.#failures - 1, 16),
      );
      this.#retry = window.setTimeout(() => {
        this.#retry = undefined;
        this.#connect();
      }, delay);
    }
    this.#emit();
  }

  #receive(socket: WebSocket, data: unknown): void {
    if (socket !== this.#socket) {
      return;
    }
    const payload =
      data instanceof ArrayBuffer ? decode(new Uint8Array(data)) : null;
    if (payload === null) {
      this.#drop(socket);
      return;
    }
    this.#lastFrame = Date.now();
    this.#handle(socket, payload);
  }

  #handle(socket: WebSocket, payload: Payload): void {
    switch (payload.case) {
      case "event":
        this.#append(payload.value);
        return;
      case "delta": {
        const { sessionId, text } = payload.value;
        const previous =
          this.#stream?.sessionId === sessionId ? this.#stream.text : "";
        this.#stream = {
          sessionId,
          text: (previous + text).slice(0, MAX_STREAM_CHARS),
        };
        this.#emit();
        return;
      }
      case "ready":
        if (this.#ready) {
          this.#drop(socket);
          return;
        }
        this.#ready = true;
        this.#failures = 0;
        this.#error = null;
        this.#deviceId = payload.value.deviceId;
        if (payload.value.cursor > this.#cursor) {
          this.#cursor = payload.value.cursor;
        }
        this.#poll = window.setInterval(() => {
          this.#fetch("nodes");
          this.#fetch("devices");
        }, POLL_MS);
        this.#published = this.#events.slice();
        this.refresh();
        this.#emit();
        return;
      case "error":
        this.#refused(payload.value.code);
        return;
      default:
        return;
    }
  }

  #append(event: Event): void {
    // Cursors only grow; a repeated or older event is a duplicate.
    if (event.cursor <= this.#cursor) {
      return;
    }
    this.#cursor = event.cursor;
    this.#events.push(event);
    if (this.#events.length > MAX_EVENTS) {
      this.#events.splice(0, this.#events.length - MAX_EVENTS);
    }
    if (
      this.#stream?.sessionId === event.sessionId &&
      (event.kind === "assistant" || event.kind === "error")
    ) {
      this.#stream = null;
    }
    // The replay before Ready is published at once with Ready.
    if (this.#ready) {
      if (event.kind === "bot" || event.kind === "session") {
        this.#fetch("bots");
      }
      this.#published = this.#events.slice();
      this.#emit();
    }
  }

  #refused(code: string): void {
    if (code === "unauthorized" || code === "forbidden") {
      this.#forget(MESSAGES.unauthorized);
      return;
    }
    if (!this.#ready) {
      // Refused before Ready: the engine closes the socket next.
      if (code === "conflict") {
        // Our cursor is ahead of the engine's log: drop it and replay.
        this.#reset = true;
        this.#events = [];
        this.#published = [];
        this.#cursor = 0n;
      }
      return;
    }
    this.#error = codeMessage(code);
    this.#emit();
  }

  /** Runs an authenticated request and applies its result. */
  #act<T>(run: (key: string) => Promise<T>, apply: (result: T) => void): void {
    const key = this.#key;
    if (key === "") {
      this.#error = MESSAGES.notConnected;
      this.#emit();
      return;
    }
    run(key).then(
      (result) => {
        if (key !== this.#key) {
          return;
        }
        this.#error = null;
        apply(result);
        this.#emit();
      },
      (error: unknown) => {
        this.#failed(key, error);
      },
    );
  }

  /** Reloads one resource; only the newest response is applied. */
  #fetch(resource: Resource): void {
    const key = this.#key;
    if (key === "") {
      return;
    }
    this.#requests[resource] += 1;
    const request = this.#requests[resource];
    const fresh = () =>
      key === this.#key && request === this.#requests[resource];
    const failed = (error: unknown) => {
      if (fresh()) {
        this.#failed(key, error);
      }
    };
    switch (resource) {
      case "bots":
        api.listBots(key).then((bots) => {
          if (fresh()) {
            this.#bots = bots;
            this.#emit();
          }
        }, failed);
        return;
      case "nodes":
        api.listNodes(key).then((nodes) => {
          if (fresh()) {
            this.#nodes = nodes;
            this.#emit();
          }
        }, failed);
        return;
      case "devices":
        api.listDevices(key).then((devices) => {
          if (fresh()) {
            this.#devices = devices;
            this.#emit();
          }
        }, failed);
        return;
    }
  }

  #failed(key: string, error: unknown): void {
    if (key !== this.#key) {
      return;
    }
    if (error instanceof api.RequestError) {
      if (error.status === 401) {
        this.#forget(MESSAGES.unauthorized);
        return;
      }
      this.#error = codeMessage(error.code);
    } else {
      this.#error = MESSAGES.requestFailed;
    }
    this.#emit();
  }
}
