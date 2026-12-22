/**
 * Engine connection state machine behind `useEngine`: pairing, the stored
 * device key, the authenticated `/ws` event stream with resumable cursors,
 * and the JSON API. Chat stays in memory only; nothing here is persisted
 * except the device key, through the storage feature.
 */
import type { Event } from "../../generated/croffle/v1/envelope_pb";
import type {
  Bot,
  ChatHistory,
  ChatRoom,
  ChatTree,
  Device,
  EngineStatus,
  HistoryPage,
  ModelOverride,
  NodeInfo,
  TreeChange,
} from "./types";

import { cancelTurn } from "../ai/api";
import { clearKey, loadKey, saveKey } from "../storage";
import { compactTurn } from "./compact";
import * as api from "./http";
import {
  PROTOCOL,
  type Payload,
  authenticateFrame,
  decideFrame,
  decode,
  isChatText,
  isKey,
  isModelOverride,
  pairingToken,
  pingFrame,
  sendChatFrame,
} from "./protocol";
import { NEW_CHAT_TITLE, checkChange } from "./tree";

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
/**
 * Newest events the engine replays to a client resuming from cursor zero
 * (the engine's `RECENT_LIMIT`), besides the starts of older open turns
 * sent ahead of them.
 */
export const RECENT_EVENTS = 100;
/**
 * Kind of a message in a connected or linked channel. The app shows none of
 * them, also when an engine from before they stayed there sends them.
 */
const CHANNEL = "channel";
/** Event kinds that end an AI turn. */
const TERMINAL: Readonly<Record<string, true>> = {
  assistant: true,
  ai_cancelled: true,
  ai_failed: true,
};
/** Event kinds that carry an open AI turn's reply. */
const PIECES: Readonly<Record<string, true>> = {
  ai_delta: true,
  ai_boundary: true,
  ai_steered: true,
  assistant_part: true,
  ai_fallback: true,
};
/**
 * Event kinds after which the chat tree is reloaded. They tell of the tree
 * itself, so they never count as activity of the chat they name.
 */
const TREE_CHANGES: Readonly<Record<string, true>> = {
  bot: true,
  session: true,
  chat_tree: true,
};
/**
 * Names the AI turn `event` belongs to: a session runs at most one turn per
 * bot at a time, and a group session one per answering bot at once.
 */
function turnKey(event: Event): string {
  return `${String(event.sessionId)}:${String(event.botId)}`;
}
/** Longest name of a bot or node. */
const MAX_NAME_CHARS = 64;
const ALL_SCOPES = 15;

/** `name` trimmed, or null when the engine would refuse it. */
function checkedName(name: string): string | null {
  const trimmed = name.trim();
  const chars = Array.from(trimmed).length;
  return chars === 0 || chars > MAX_NAME_CHARS || /\p{Cc}/u.test(trimmed)
    ? null
    : trimmed;
}

export const MESSAGES = {
  badToken:
    "This pairing link is invalid, expired, already used, or not a device link. Make sure it came from croffle-engine pair device, or ask for a new one.",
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
  unanswered: "The engine did not answer. Trying again…",
  requestFailed: "Cannot reach the engine. Check the connection and try again.",
  notConnected: "Not connected to the engine. Try again once it is online.",
  forbidden: "This device may not do that.",
  conflict: "Another device already handled this.",
  limited: "Too many requests. Wait a moment and try again.",
  invalid: "The engine refused this request. Check it and try again.",
  nodeName: `Use a name of 1 to ${String(MAX_NAME_CHARS)} characters, without control characters.`,
  unavailable: "The engine could not finish this request. Try again.",
  stranded:
    "Could not undo the new pairing, so it may still have access. On a paired device, open Settings → Devices and revoke the device paired just now that never connected; if none is listed, it is already gone. Without a paired device, pair one with a new link first.",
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
  tail: bigint | null;
  log: number;
  /** Null until the first tree loads after pairing. */
  tree: ChatTree | null;
}

type Resource = "bots" | "nodes" | "devices" | "tree";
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
  /** Whether `#bots` was read since pairing; the tree waits for it. */
  #botsRead = false;
  #nodes: readonly NodeInfo[] = [];
  #devices: readonly Device[] = [];
  #tree: ChatTree | null = null;
  /**
   * Newest event cursor seen per session ID, so a tree that was read before
   * those events arrived still shows their activity.
   */
  readonly #activity = new Map<number, number>();
  /** Tree reloads waiting for a reply to their request or a newer one. */
  #treeWaiters: { request: number; done: (read: boolean) => void }[] = [];
  #events: Event[] = [];
  /**
   * Cursor of each open AI turn, by `turnKey`, kept apart from eviction: a
   * group session runs one turn per answering bot at once.
   */
  readonly #open = new Map<string, bigint>();
  /** Published copy of `#events`, replaced whenever they change. */
  #published: readonly Event[] = [];
  /**
   * First cursor of the replay from zero that the engine's recent window
   * holds, once `Ready` ended that replay; null until then.
   */
  #start: bigint | null = null;
  /** Cursors of the last `RECENT_EVENTS` events of the replay from zero. */
  #replay: bigint[] = [];
  /** One past the newest cursor `#trim` dropped, or 0n. */
  #cut = 0n;
  /** Bumped when the log is reloaded from zero, staling history pages. */
  #log = 0;

  #socket: WebSocket | null = null;
  #ready = false;
  /**
   * Whether this connection's `Ready` announced that the engine honors a
   * pinned `ChatModel.account_id`; an engine that does not would answer a
   * pinned message from another account.
   */
  #accountOverride = false;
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
    tree: 0,
  };
  /** Resources whose newest read failed; the poll reads them again. */
  readonly #unread = new Set<Resource>();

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

  readonly send = (
    sessionId: bigint,
    text: string,
    modelOverride?: ModelOverride,
  ): boolean => {
    const socket = this.#socket;
    if (
      socket === null ||
      !this.#ready ||
      sessionId <= 0n ||
      !isChatText(text) ||
      (modelOverride !== undefined &&
        (!isModelOverride(modelOverride) ||
          (modelOverride.accountId !== undefined && !this.#accountOverride)))
    ) {
      return false;
    }
    socket.send(sendChatFrame(sessionId, text, modelOverride));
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

  readonly cancel = (sessionId: bigint, turn: bigint): Promise<boolean> => {
    if (sessionId <= 0n || turn <= 0n) {
      return Promise.resolve(false);
    }
    return this.#act(
      async (key) => {
        try {
          await cancelTurn(key, sessionId, turn);
        } catch (error) {
          // The turn already ended: nothing is left to stop.
          if (!(
            error instanceof api.RequestError && error.code === "conflict"
          )) {
            throw error;
          }
        }
      },
      () => undefined,
    );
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
    void this.#act(
      (key) => api.grantNode(key, nodeId, scopes),
      (node) => {
        this.#requests.nodes += 1;
        this.#nodes = this.#nodes.map((known) =>
          known.id === node.id ? node : known,
        );
      },
    );
  };

  readonly renameNode = async (
    nodeId: number,
    name: string | null,
    showFailure?: (message: string) => boolean,
  ): Promise<boolean> => {
    if (!Number.isSafeInteger(nodeId) || nodeId <= 0) {
      this.#report(MESSAGES.invalid, showFailure);
      return false;
    }
    const checked = name === null ? null : checkedName(name);
    if (name !== null && checked === null) {
      this.#report(MESSAGES.nodeName, showFailure);
      return false;
    }
    return this.#act(
      (key) => api.renameNode(key, nodeId, checked),
      (node) => {
        // Lists requested before the ack may still hold the old name.
        this.#requests.nodes += 1;
        this.#nodes = this.#nodes.map((known) =>
          known.id === node.id ? node : known,
        );
        // The device list names the node too: both change at once.
        this.#devices = this.#devices.map((known) => {
          if (known.id !== node.id) {
            return known;
          }
          const device = { ...known };
          delete device.name;
          return node.name === undefined
            ? device
            : { ...device, name: node.name };
        });
        this.#fetch("devices");
      },
      showFailure,
    );
  };

  readonly revoke = (id: number): void => {
    if (!Number.isSafeInteger(id) || id <= 0) {
      return;
    }
    void this.#act(
      (key) => api.revokeDevice(key, id),
      () => {
        if (BigInt(id) === this.#deviceId) {
          this.#forget(null);
          return;
        }
        // A list requested before the ack may still hold the device.
        this.#requests.devices += 1;
        const revoked = this.#devices.find((device) => device.id === id);
        this.#devices = this.#devices.filter((device) => device.id !== id);
        if (revoked === undefined || revoked.kind === "node") {
          this.#nodes = this.#nodes.filter((node) => node.id !== id);
          // Replaces a node list from before the ack that is still in flight.
          this.#fetch("nodes");
        }
      },
    );
  };

  readonly createBot = (
    name: string,
    onCreated: (sessionId: bigint) => void,
  ): void => {
    const checked = checkedName(name);
    if (checked === null) {
      this.#error = MESSAGES.invalid;
      this.#emit();
      return;
    }
    void this.#act(
      (key) => api.createBot(key, checked),
      (sessionId) => {
        this.#fetch("bots");
        this.#fetch("tree");
        onCreated(sessionId);
      },
    );
  };

  readonly refresh = (): void => {
    this.#fetch("bots");
    this.#fetch("nodes");
    this.#fetch("devices");
    this.#fetch("tree");
  };

  readonly changeTree = async (change: TreeChange): Promise<number> => {
    const checked = checkChange(change);
    if (checked === null) {
      throw api.invalid();
    }
    const key = this.#key;
    const stale = () => new api.RequestError(0, "stale");
    if (key === "") {
      throw stale();
    }
    let changed: number;
    try {
      changed = await api.changeTree(key, checked);
    } catch (error) {
      if (key !== this.#key) {
        throw stale();
      }
      if (!(error instanceof api.RequestError)) {
        throw new api.RequestError(0, "unavailable");
      }
      if (error.status === 401) {
        this.#forget(MESSAGES.unauthorized);
      }
      throw error;
    }
    if (key !== this.#key) {
      throw stale();
    }
    this.#error = null;
    // Only a tree read after the change holds it. A failed read is repeated
    // by the poll or after a reconnect; the change stays applied and shows
    // then, so the ID is still the answer.
    const read = await this.#reloadTree();
    if (key !== this.#key) {
      throw stale();
    }
    if (!read && checked.op === "chat") {
      this.#addChat(changed, checked);
    }
    return changed;
  };

  /**
   * Puts chat `id`, which the engine just created as asked, in the tree
   * whose reload failed, so it can be opened. The next tree read replaces
   * it with what the engine says, also when the chat is archived or gone.
   */
  #addChat(id: number, asked: Extract<TreeChange, { op: "chat" }>): void {
    const tree = this.#tree;
    if (tree === null || tree.chats.some((chat) => chat.id === id)) {
      return;
    }
    const chat: ChatRoom = {
      id,
      botId: asked.bot_id,
      members: asked.members,
      title: asked.title,
      folderId: asked.folder_id,
      pinned: false,
      archived: false,
      activity: this.#activity.get(id) ?? 0,
    };
    this.#tree = {
      ...tree,
      chats: [...tree.chats, chat],
      ...(tree.order === undefined
        ? {}
        : { order: [{ kind: "chat" as const, id }, ...tree.order] }),
    };
    this.#emit();
  }

  /**
   * Reloads the tree; resolves once this read or a newer one settled, to
   * whether it was read.
   */
  #reloadTree(): Promise<boolean> {
    this.#fetch("tree");
    if (this.#key === "") {
      return Promise.resolve(false);
    }
    const request = this.#requests.tree;
    return new Promise<boolean>((done) => {
      this.#treeWaiters.push({ request, done });
    });
  }

  readonly history = async (
    sessionId: bigint,
    page: HistoryPage,
  ): Promise<ChatHistory> => {
    const key = this.#key;
    const log = this.#log;
    const fresh = () => key !== "" && key === this.#key && log === this.#log;
    if (!fresh()) {
      throw new api.RequestError(0, "stale");
    }
    let next = page;
    for (;;) {
      let result: ChatHistory;
      try {
        result = await api.loadHistory(key, sessionId, next);
      } catch (error) {
        if (!fresh()) {
          throw new api.RequestError(0, "stale");
        }
        if (error instanceof api.RequestError && error.status === 401) {
          this.#forget(MESSAGES.unauthorized);
        }
        throw error;
      }
      if (!fresh()) {
        throw new api.RequestError(0, "stale");
      }
      const events = result.events.filter((event) => event.kind !== CHANNEL);
      const edge = result.events.at("before" in next ? 0 : -1);
      if (events.length > 0 || !result.more || edge === undefined) {
        return { events, more: result.more };
      }
      // Nothing to show on this page, but more past it: go on from its end.
      next =
        "before" in next ? { before: edge.cursor } : { after: edge.cursor };
    }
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
      // Without the bots that own its chats a tree would look empty.
      tree: this.#botsRead ? this.#tree : null,
      tail:
        this.#start === null
          ? null
          : this.#start > this.#cut
            ? this.#start
            : this.#cut,
      log: this.#log,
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
    this.#error = undone ? error : MESSAGES.stranded;
    this.#emit();
  }

  #pairingMessage(error: unknown): string {
    if (!(error instanceof api.RequestError)) {
      return MESSAGES.requestFailed;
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
    this.#botsRead = false;
    this.#nodes = [];
    this.#devices = [];
    this.#tree = null;
    this.#unread.clear();
    // Replies to tree requests sent before are dropped.
    this.#requests.tree += 1;
    this.#release(this.#requests.tree, false);
    this.#events = [];
    this.#open.clear();
    this.#published = [];
    this.#restart();
    this.#failures = 0;
    this.#reset = false;
  }

  /** Forgets the stream position, so the next replay starts from zero. */
  #restart(): void {
    this.#cursor = 0n;
    this.#start = null;
    this.#replay = [];
    this.#cut = 0n;
    this.#log += 1;
    this.#activity.clear();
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
    this.#accountOverride = false;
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
      if (this.#error === null || this.#error === MESSAGES.unanswered) {
        this.#error = MESSAGES.unreachable;
      }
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
      case "ready":
        if (this.#ready) {
          this.#drop(socket);
          return;
        }
        this.#ready = true;
        this.#accountOverride = payload.value.chatAccountOverride;
        this.#failures = 0;
        this.#error = null;
        this.#deviceId = payload.value.deviceId;
        if (payload.value.cursor > this.#cursor) {
          this.#cursor = payload.value.cursor;
        }
        if (this.#start === null) {
          // Fewer events than the window: the replay was the whole log.
          // Otherwise the window starts no later than the last
          // `RECENT_EVENTS` replayed, even with older open turns' starts
          // ahead of it and new events after it.
          this.#start =
            this.#replay.length < RECENT_EVENTS ? 0n : (this.#replay[0] ?? 0n);
          this.#replay = [];
        }
        this.#poll = window.setInterval(() => {
          for (const resource of new Set<Resource>([
            "nodes",
            "devices",
            ...this.#unread,
          ])) {
            this.#fetch(resource);
          }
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
    if (
      this.#start === null &&
      this.#replay.push(event.cursor) > RECENT_EVENTS
    ) {
      this.#replay.shift();
    }
    // It moves the stream's position and the replay's window, nothing else.
    if (event.kind === CHANNEL) {
      return;
    }
    const room = Number(event.sessionId);
    const first = room > 0 && !this.#activity.has(room);
    if (room > 0 && TREE_CHANGES[event.kind] !== true) {
      this.#activity.set(room, Number(event.cursor));
    }
    if (event.kind === "ai_started") {
      this.#open.set(turnKey(event), event.cursor);
    } else if (TERMINAL[event.kind] === true) {
      this.#open.delete(turnKey(event));
    }
    if (event.kind === "assistant") {
      // Pieces stay only as the record of a stopped or failed reply, and
      // other bots' turns running alongside keep all of theirs.
      compactTurn(this.#events, event);
    }
    this.#events.push(event);
    if (this.#events.length > MAX_EVENTS) {
      this.#trim();
    }
    // The replay before Ready is published at once with Ready.
    if (this.#ready) {
      if (event.kind === "bot" || event.kind === "session") {
        this.#fetch("bots");
      }
      if (TREE_CHANGES[event.kind] === true) {
        this.#fetch("tree");
      } else if (PIECES[event.kind] !== true) {
        this.#touch(room, event.kind, first);
      }
      this.#published = this.#events.slice();
      this.#emit();
    }
  }

  /**
   * Raises the activity of chat `room` to its newest event, without a reload;
   * reply pieces are skipped, so a streaming reply keeps the tree as it is.
   * A first message in a chat still titled as new reloads the tree, which
   * then shows that message as its title. So does the `first` event of a
   * chat the tree lacks: a read under way may predate that message.
   */
  #touch(room: number, kind: string, first: boolean): void {
    const tree = this.#tree;
    const index = tree?.chats.findIndex((chat) => chat.id === room) ?? -1;
    const chat = tree?.chats[index];
    if (tree === null || chat === undefined) {
      if (first) {
        this.#fetch("tree");
      }
      return;
    }
    if (kind === "user" && chat.title === NEW_CHAT_TITLE) {
      this.#fetch("tree");
    }
    const activity = this.#activity.get(room) ?? 0;
    if (activity > chat.activity) {
      const chats = tree.chats.slice();
      chats[index] = { ...chat, activity };
      this.#tree = { ...tree, chats };
    }
  }

  /** Applies a loaded tree with the activity seen since it was read. */
  #applyTree(tree: ChatTree): void {
    this.#tree = {
      ...tree,
      chats: tree.chats.map((chat) => {
        const activity = this.#activity.get(chat.id) ?? 0;
        return activity > chat.activity ? { ...chat, activity } : chat;
      }),
    };
  }

  /**
   * Settles the tree reloads waiting on `request` or an older one with
   * whether the tree was `read`.
   */
  #release(request: number, read: boolean): void {
    const waiting = this.#treeWaiters;
    this.#treeWaiters = waiting.filter((waiter) => waiter.request > request);
    for (const waiter of waiting) {
      if (waiter.request <= request) {
        waiter.done(read);
      }
    }
  }

  /**
   * Drops the oldest events down to `MAX_EVENTS`. An open turn's
   * `ai_started` and its pieces are kept, so its reply stays whole and can
   * still be stopped; dropping an ended turn's `ai_started` drops the rest of
   * that turn with it, so no reply is ever shown cut at the front. Turns are
   * told apart by session and bot, so other bots' turns in a group session
   * age out on their own. Only when open turns alone overflow the cap are
   * their oldest pieces, then their starts, dropped as well. The scan stops
   * as soon as nothing more must go, so a full log costs only the few events
   * it looks at.
   */
  #trim(): void {
    const events = this.#events;
    let excess = events.length - MAX_EVENTS;
    // Turns, by `turnKey`, being dropped up to their terminal event.
    const dropping = new Set<string>();
    const kept: Event[] = [];
    // Newest cursor dropped; the log is whole again after it.
    let cut = 0n;
    // Events looked at from the front; everything after stays as it is.
    let index = 0;
    for (const event of events) {
      if (excess <= 0 && dropping.size === 0) {
        break;
      }
      index += 1;
      const turn = event.kind === "ai_started" || PIECES[event.kind] === true;
      const terminal = TERMINAL[event.kind] === true;
      // Only a turn's own events are looked up by their key.
      const key = turn || terminal ? turnKey(event) : "";
      const open = turn ? this.#open.get(key) : undefined;
      // A turn cut off without its terminal event ends at its bot's next
      // start.
      if (event.kind === "ai_started") {
        dropping.delete(key);
      }
      if ((turn || terminal) && dropping.has(key)) {
        if (terminal) {
          dropping.delete(key);
        }
        cut = event.cursor;
        excess -= 1;
      } else if (
        excess <= 0 ||
        (turn && open !== undefined && event.cursor >= open)
      ) {
        kept.push(event);
      } else {
        if (event.kind === "ai_started") {
          dropping.add(key);
        }
        cut = event.cursor;
        excess -= 1;
      }
    }
    events.splice(0, index, ...kept);
    let over = events.length - MAX_EVENTS;
    if (over > 0) {
      const rest = events.filter((event) => {
        if (over > 0 && PIECES[event.kind] === true) {
          over -= 1;
          cut = event.cursor > cut ? event.cursor : cut;
          return false;
        }
        return true;
      });
      const dropped = Math.max(over, 0);
      const last = rest[dropped - 1];
      if (last !== undefined && last.cursor > cut) {
        cut = last.cursor;
      }
      this.#events = rest.slice(dropped);
    }
    if (cut >= this.#cut) {
      this.#cut = cut + 1n;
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
        this.#open.clear();
        this.#published = [];
        this.#restart();
      }
      return;
    }
    this.#error = codeMessage(code);
    this.#emit();
  }

  /**
   * Runs an authenticated request and applies its result; resolves to
   * whether the request succeeded. A failure is reported as by `#report`.
   */
  async #act<T>(
    run: (key: string) => Promise<T>,
    apply: (result: T) => void,
    showFailure?: (message: string) => boolean,
  ): Promise<boolean> {
    const key = this.#key;
    if (key === "") {
      this.#report(MESSAGES.notConnected, showFailure);
      return false;
    }
    let result: T;
    try {
      result = await run(key);
    } catch (error) {
      this.#failed(key, error, showFailure);
      return false;
    }
    if (key !== this.#key) {
      return false;
    }
    this.#error = null;
    apply(result);
    this.#emit();
    return true;
  }

  /**
   * Reloads one resource; only the newest response is applied. While online,
   * a read that gets no answer is told until every failed read succeeded;
   * once the connection is lost too, it is that one problem.
   */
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
        this.#unread.add(resource);
        if (error instanceof api.RequestError) {
          this.#failed(key, error);
        } else {
          this.#error ??= this.#ready
            ? MESSAGES.unanswered
            : MESSAGES.unreachable;
          this.#emit();
        }
        if (resource === "tree") {
          this.#release(request, false);
        }
      }
    };
    const succeeded = () => {
      this.#unread.delete(resource);
      if (this.#unread.size === 0 && this.#error === MESSAGES.unanswered) {
        this.#error = null;
      }
    };
    switch (resource) {
      case "tree":
        api.loadTree(key).then((tree) => {
          if (fresh()) {
            succeeded();
            this.#applyTree(tree);
            this.#emit();
            this.#release(request, true);
          }
        }, failed);
        return;
      case "bots":
        api.listBots(key).then((bots) => {
          if (fresh()) {
            succeeded();
            this.#bots = bots;
            this.#botsRead = true;
            this.#emit();
          }
        }, failed);
        return;
      case "nodes":
        api.listNodes(key).then((nodes) => {
          if (fresh()) {
            succeeded();
            this.#nodes = nodes;
            this.#emit();
          }
        }, failed);
        return;
      case "devices":
        api.listDevices(key).then((devices) => {
          if (fresh()) {
            succeeded();
            this.#devices = devices;
            this.#emit();
          }
        }, failed);
        return;
    }
  }

  #failed(
    key: string,
    error: unknown,
    showFailure?: (message: string) => boolean,
  ): void {
    if (key !== this.#key) {
      return;
    }
    if (!(error instanceof api.RequestError)) {
      this.#report(MESSAGES.requestFailed, showFailure);
    } else if (error.status === 401) {
      this.#forget(MESSAGES.unauthorized);
    } else {
      this.#report(codeMessage(error.code), showFailure);
    }
  }

  /** Puts `message` in `error`, unless `showFailure` shows it to the user. */
  #report(message: string, showFailure?: (message: string) => boolean): void {
    if (showFailure?.(message) === true) {
      return;
    }
    this.#error = message;
    this.#emit();
  }
}
