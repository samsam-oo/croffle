/**
 * Engine connection state machine behind `useEngine`: pairing, the stored
 * device key, the authenticated `/ws` event stream with resumable cursors,
 * and the JSON API. Chat stays in memory only; nothing here is persisted
 * except the device key, through the storage feature.
 */
import type { Event } from "../../generated/croffle/v1/envelope_pb";
import type {
  Attachments,
  Bot,
  BotModel,
  ChatHistory,
  ChatRoom,
  ChatTree,
  Device,
  EngineStatus,
  HistoryPage,
  Invitation,
  JoinProfile,
  LastMessage,
  LinkNeed,
  LinkRetry,
  MessagePage,
  ModelOverride,
  NodeInfo,
  PendingSend,
  Quote,
  ReadMark,
  Rewound,
  SentFile,
  TreeChange,
} from "./types";

import { inAndroidApp } from "../../android";
import { cancelPushChoice } from "../../browserPush";
import { inDesktopApp } from "../../desktop";
import { t } from "../../i18n";
import { haptic, inIosApp } from "../../ios";
import { notifyLive } from "../../liveNotifications";
import { canChangeServer } from "../../server";
import { cancelTurn } from "../ai/api";
import type { BotImport } from "../bots/botImport";
import { disconnectNotifications } from "../settings/notificationPlatform";
import { clearKey, loadKey, saveKey } from "../storage";
import { PairingStore } from "../storage/pairing";
import { compactTurn } from "./compact";
import * as api from "./http";
import { Outbox, type Refusal } from "./outbox";
import {
  PROTOCOL,
  type Payload,
  authenticateFrame,
  decideFrame,
  decode,
  areUploadIds,
  isChatText,
  isKey,
  isModelOverride,
  pairingToken,
  pingFrame,
  sendChatFrame,
} from "./protocol";
import { ReadReports, readMark } from "./reads";
import { replyTail } from "./replyTail";
import {
  NEW_CHAT_TITLE,
  type Placement,
  checkChange,
  isPlacement,
  place,
  validFolderMoves,
} from "./tree";

/** Maximum time to hold a link here. The server counts from issue. */
const LINK_LIMIT_MS = 5 * 60_000;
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
/** Time between updates in an ordinary burst of live events. */
export const PUBLISH_MS = 50;
/** Longest wait for the events of a change this device just made. */
export const FOLLOW_MS = 3000;
/**
 * Time for a message on its way to be logged after others of its chat were
 * taken back; the engine may have taken it back with them.
 */
export const TAKEN_BACK_MS = 10_000;
/** Consecutive tool steps can arrive too far apart for the ordinary window. */
const TOOL_PUBLISH_MS = 200;
/** Events kept in memory; older ones are dropped first. */
export const MAX_EVENTS = 5000;
/**
 * Newest events the engine replays to a client resuming from cursor zero
 * (the engine's `RECENT_LIMIT`), besides older open-turn context and
 * pending approvals sent ahead of them.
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
/** Event kinds that say what became of a node action. */
const ACTED: Readonly<Record<string, true>> = {
  approval_requested: true,
  approval_denied: true,
  result: true,
  error: true,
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
 * Event kinds after which older events of their chat may not show any more,
 * or show again.
 */
const REWRITES: Readonly<Record<string, true>> = {
  chat_rewound: true,
  chat_restored: true,
};
/**
 * Event kinds after which the chat tree is reloaded. They tell of the tree
 * itself, so they never count as activity of the chat they name.
 */
const TREE_CHANGES: Readonly<Record<string, true>> = {
  bot: true,
  session: true,
  chat_tree: true,
  ...REWRITES,
};
/** The first message a `chat_rewound` text says was taken back. */
const FIRST_REWOUND = /^[1-9][0-9]{0,18}(?=:)/;
/**
 * Names the AI turn `event` belongs to: a session runs at most one turn per
 * bot at a time, and a group session one per answering bot at once.
 */
function turnKey(event: Event): string {
  return `${String(event.sessionId)}:${String(event.botId)}`;
}

interface OpenTurn {
  readonly cursor: bigint;
  readonly internal: boolean;
  images: boolean;
}
/** Longest name of a bot or node. */
const MAX_NAME_CHARS = 64;
/** The node scopes an engine that does not tell them may know. */
const LEGACY_SCOPES = 15;

/** Whether the engine takes `ids` as the bots of a node. */
function isBotList(ids: readonly number[]): boolean {
  return (
    ids.length <= api.MAX_NODE_BOTS &&
    new Set(ids).size === ids.length &&
    ids.every((id) => Number.isSafeInteger(id) && id > 0)
  );
}

/** `name` trimmed, or null when the engine would refuse it. */
function checkedName(name: string): string | null {
  const trimmed = name.trim();
  const chars = Array.from(trimmed).length;
  return chars === 0 || chars > MAX_NAME_CHARS || /\p{Cc}/u.test(trimmed)
    ? null
    : trimmed;
}

export const MESSAGES = {
  badToken: "This pairing link is invalid or expired. Ask for a new one.",
  pairLimited: "Too many pairing attempts. Wait a minute and try again.",
  pairUnavailable: "The server could not check this link. Try again shortly.",
  saveFailed:
    "Could not store the device key. Fix the key store, then pair again.",
  storeFailed:
    "Could not read the device key store. Unlock it, then try again.",
  androidStoreFailed:
    "Could not read the device key. Unlock your device and reopen Croffle.",
  keychainFailed: "Could not read Keychain. Unlock it, then try again.",
  computerFailed: "Could not read the saved device key. Reopen the app.",
  storeUnsupported:
    "No supported key store. Open the link in a browser or the desktop app.",
  clearFailed:
    "Could not remove the stored device key. Close the app and try again.",
  unauthorized: "This device is no longer paired. Pair it again.",
  unreachable: "Cannot reach the engine. Retrying…",
  unanswered: "The engine did not answer. Trying again…",
  requestFailed: "Cannot reach the engine. Check the connection and try again.",
  notConnected: "Not connected to the engine. Try again once it is online.",
  unconfirmed: "The connection was lost before the engine confirmed it.",
  attachmentsNotSent: "Its attachments could not be sent.",
  forbidden: "This device may not do that.",
  conflict: "Another device already handled this.",
  limited: "Too many requests. Wait a moment and try again.",
  invalid: "The engine refused this request. Check it and try again.",
  botSignedOut:
    "Bot not created: its AI account is signed out. Sign in or choose another.",
  botModel: "Bot not created: its AI account or model is gone. Choose another.",
  nodeName: `Use a name of 1 to ${String(MAX_NAME_CHARS)} characters, without control characters.`,
  unavailable: "The engine could not finish this request. Try again.",
  stranded:
    "Could not undo the pairing. On a paired device, revoke the one that never connected.",
} as const;

const NOTHING_ATTACHED: Attachments = {
  imageIds: [],
  images: [],
  fileIds: [],
  files: [],
};

export interface Snapshot {
  status: EngineStatus;
  error: string | null;
  errorId: number;
  linkNeed: LinkNeed | null;
  linkRetry: LinkRetry | null;
  invitation: Invitation | null;
  deviceId: bigint;
  key: string;
  bots: readonly Bot[];
  nodes: readonly NodeInfo[];
  defaultBrowser: boolean;
  devices: readonly Device[];
  events: readonly Event[];
  pending: readonly PendingSend[];
  confirmed: ReadonlyMap<string, string>;
  tail: bigint | null;
  log: number;
  /** Whether the engine, as last connected, takes images with a message. */
  chatImages: boolean;
  /** Whether it takes files. */
  chatFiles: boolean;
  /** Whether a message can answer another one. */
  chatReplies: boolean;
  /** Whether chats can be forked and messages taken back. */
  chatBranches: boolean;
  /** Null until the first tree loads after pairing. */
  tree: ChatTree | null;
  roomReads: ReadonlyMap<string, number>;
}

type Resource = "bots" | "nodes" | "devices" | "tree";
type Blocked = "unsupported" | "failed" | null;

/** A step of a move, shown until the engine's tree tells its outcome. */
interface Move {
  readonly change: Placement;
  /**
   * The newest tree request when the step was answered or given up: any
   * later one tells its outcome. Null while it is not.
   */
  settled: number | null;
}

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

/** A background socket can still answer pings, suppressing mobile push. */
function away(): boolean {
  if (document.visibilityState !== "hidden") return false;
  return inIosApp() || inAndroidApp();
}

/** What went wrong creating a bot with a chosen AI account and model. */
function botModelMessage({ status, code }: api.RequestError): string {
  switch (status) {
    case 409:
      return MESSAGES.botSignedOut;
    case 400:
      return MESSAGES.botModel;
    default:
      return codeMessage(code);
  }
}

function botImportMessage(
  error: api.RequestError,
  imported: BotImport,
): string {
  // A timed-out request or malformed success reply may have committed.
  if (error.code === "timeout" || error.status === 0 || error.status === 504) {
    return MESSAGES.requestFailed;
  }
  switch (error.status) {
    case 400:
      return "The engine refused the import. Deselect items with credentials or long messages.";
    case 413:
      return imported.chats !== undefined || imported.notes !== undefined
        ? "The import is over 32 MiB. Deselect large chats or notes."
        : "The import is over 1 MiB. Shorten the text or select fewer skills.";
    case 404:
      return "This engine cannot import bots. Update it and try again.";
    default:
      return botModelMessage(error);
  }
}

export class EngineClient {
  #snapshot: Snapshot;
  #settled: Snapshot;
  readonly #listeners = new Set<() => void>();

  #running = false;
  #loading: Promise<Blocked> | null = null;
  #loaded = false;
  /** Why the key store cannot be used; pairing is refused while set. */
  #blocked: Blocked = null;
  #pairing = false;
  /** Shared by the first request, explicit retries and profile corrections. */
  #link: { token: string; expiresAt: number; timer: number } | null = null;
  #linkRetry: LinkRetry | null = null;
  #invitation: Invitation | null = null;
  /** Bumped on disconnect, so a pairing still in flight is discarded. */
  #epoch = 0;

  readonly #store = new PairingStore();
  #unwatch: (() => void) | undefined;
  #key = "";
  /** Kept for replacement or disconnect only, never exposed to the UI. */
  #suspended = "";
  #replaced = false;
  #error: string | null = null;
  #errorId = 0;
  /** Told only while unpaired; null while the last key is being removed. */
  #linkNeed: LinkNeed | null = null;
  /** Settles once the last removal of a stored key ended. */
  #clearing: Promise<void> = Promise.resolve();
  #deviceId = 0n;
  #bots: readonly Bot[] = [];
  /** Whether `#bots` was read since pairing; the tree waits for it. */
  #botsRead = false;
  #nodes: readonly NodeInfo[] = [];
  #defaultBrowser = false;
  #devices: readonly Device[] = [];
  /** The tree as last read, without `#moves`. */
  #tree: ChatTree | null = null;
  /** Moves to show on top of `#tree`, oldest first; replaced on change. */
  #moves: readonly Move[] = [];
  /** `#tree` with `#moves`, kept while both stay the same. */
  #moved: {
    readonly tree: ChatTree;
    readonly moves: readonly Move[];
    readonly shown: ChatTree;
  } | null = null;
  /** Settles once every move made so far was sent and answered. */
  #sending: Promise<unknown> = Promise.resolve();
  /**
   * Newest event cursor seen per session ID, so a tree that was read before
   * those events arrived still shows their activity.
   */
  readonly #activity = new Map<number, number>();
  /**
   * Start of the newest message seen per session ID, for a tree read before
   * it once its event is no longer in `#events`.
   */
  readonly #messages = new Map<number, LastMessage>();
  /** Changes made here that wait until `#published` tells of them. */
  readonly #followers = new Set<{
    readonly told: (event: Event) => boolean;
    readonly done: () => void;
  }>();
  /** Tree reloads waiting for a reply to their request or a newer one. */
  #treeWaiters: { request: number; done: (read: boolean) => void }[] = [];
  #events: Event[] = [];
  /**
   * Each open AI turn, by `turnKey`, kept apart from eviction: a group
   * session runs one turn per answering bot at once.
   */
  readonly #open = new Map<string, OpenTurn>();
  /** An assignment and its start are appended together, in this order. */
  #internalCause: string | null = null;
  /** Published copy of `#events`, replaced by the next `#emit` after Ready. */
  #published: readonly Event[] = [];
  /** Messages sent that `#published` does not hold yet. */
  readonly #outbox = new Outbox();
  /** What was read here and the engine does not know yet. */
  readonly #reads = new ReadReports((mark) => this.#postRead(mark));
  /** Read marks of shared rooms the log told of; replaced on change. */
  #roomReads: ReadonlyMap<string, number> = new Map();
  /** The refusal `#error` tells of under `errorId`, while it does. */
  #refusal: { readonly of: Refusal; readonly errorId: number } | null = null;
  /** Whether live events were appended since `#published` was copied. */
  #unpublished = false;
  /** Whether any of those is more than a piece of a reply. */
  #unsettled = false;
  /** Alerts of those events, told once they are published. */
  #alerts: bigint[] = [];
  /** When `#published` was last copied and shown, by `performance.now()`. */
  #publishedAt = -Infinity;
  /** Whether the live stream is in a run of tool events. */
  #toolTraffic = false;
  /** Publishes events that came too soon after the last publish. */
  #trailing: number | undefined;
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
  /** Whether the last `Ready` announced that the engine takes images. */
  #chatImages = false;
  /** Whether it announced that it takes files. */
  #chatFiles = false;
  /** Whether it announced that a message can answer another one. */
  #chatReplies = false;
  /** Whether it announced forks and taking messages back. */
  #chatBranches = false;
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
    this.#settled = this.#snapshot;
  }

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  readonly getSnapshot = (): Snapshot => this.#snapshot;

  /**
   * The snapshot before the reply pieces that came since: the same object for
   * as long as nothing but such pieces came, several of them a second.
   */
  readonly getSettled = (): Snapshot => this.#settled;

  /** Loads the stored key once and connects; safe to call again after stop. */
  readonly start = (): void => {
    if (this.#running) {
      return;
    }
    this.#running = true;
    this.#unwatch = this.#store.watch(this.#checkStore);
    window.addEventListener("online", this.#onOnline);
    window.addEventListener("pagehide", this.#onPageHide);
    document.addEventListener("visibilitychange", this.#onVisibility);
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
    this.#unwatch?.();
    window.removeEventListener("online", this.#onOnline);
    window.removeEventListener("pagehide", this.#onPageHide);
    document.removeEventListener("visibilitychange", this.#onVisibility);
    this.#close();
    this.#emit();
  };

  readonly pair = (input: string): void => {
    if (this.#pairing || this.#link !== null || this.#replaced) {
      return;
    }
    const parsed = pairingToken(input, window.location.origin);
    if ("error" in parsed) {
      this.#error = parsed.error;
      this.#linkNeed = "refused";
      this.#emit();
      return;
    }
    this.#link = {
      token: parsed.token,
      expiresAt: Date.now() + LINK_LIMIT_MS,
      timer: window.setTimeout(() => {
        // Discard the token, but don't interrupt a request that may already
        // have spent it. Accept its credentials, never offer another retry.
        this.#link = null;
        if (!this.#pairing) this.#leaveLink(true);
      }, LINK_LIMIT_MS),
    };
    void this.#redeem();
  };

  /** Forgets the key on this device; the engine keeps the device listed. */
  readonly disconnect = (): void => {
    if (!this.#replaced) this.#forget(null);
  };

  readonly send = (
    sessionId: bigint,
    text: string,
    modelOverride?: ModelOverride,
    attached: Attachments = NOTHING_ATTACHED,
    replyTo = 0n,
  ): boolean => {
    const { imageIds, images, fileIds, files } = attached;
    if (
      !this.#sendChat(
        sessionId,
        text,
        modelOverride,
        imageIds,
        fileIds,
        replyTo,
      )
    ) {
      return false;
    }
    this.#outbox.add(
      sessionId,
      text,
      modelOverride,
      images,
      imageIds.length,
      files,
      replyTo,
    );
    this.#emit();
    return true;
  };

  readonly holdSend = (
    sessionId: bigint,
    text: string,
    modelOverride?: ModelOverride,
    attached: Attachments = NOTHING_ATTACHED,
    replyTo = 0n,
  ): void => {
    const { imageIds, images, files } = attached;
    const sent = this.#outbox.add(
      sessionId,
      text,
      modelOverride,
      images,
      imageIds.length,
      files,
      replyTo,
    );
    this.#outbox.fail(
      sent,
      this.#ready ? MESSAGES.invalid : MESSAGES.notConnected,
    );
    this.#emit();
  };

  /** Hands a message to the connection, unless it cannot take it. */
  #sendChat(
    sessionId: bigint,
    text: string,
    modelOverride: ModelOverride | undefined,
    imageIds: readonly string[],
    fileIds: readonly string[],
    replyTo: bigint,
  ): boolean {
    const images = imageIds.length > 0;
    const files = fileIds.length > 0;
    const socket = this.#socket;
    if (
      socket === null ||
      !this.#ready ||
      sessionId <= 0n ||
      !(isChatText(text) || ((images || files) && text === "")) ||
      !areUploadIds(imageIds, fileIds) ||
      (images && !this.#chatImages) ||
      (files && !this.#chatFiles) ||
      replyTo < 0n ||
      (replyTo > 0n && !this.#chatReplies) ||
      (modelOverride !== undefined &&
        (!isModelOverride(modelOverride) ||
          (modelOverride.accountId !== undefined && !this.#accountOverride)))
    ) {
      return false;
    }
    socket.send(
      sendChatFrame(sessionId, text, modelOverride, imageIds, fileIds, replyTo),
    );
    return true;
  }

  readonly retrySend = async (id: bigint): Promise<boolean> => {
    const sent = this.#outbox.resume(id);
    if (sent === null) {
      return false;
    }
    const imageIds: string[] = [];
    const fileIds: string[] = [];
    if (sent.imageCount > 0 || sent.files.length > 0) {
      this.#emit();
      try {
        // Uploads serve one message each, for a few minutes only.
        for (const { image } of sent.images) {
          imageIds.push(await this.uploadImage(image));
        }
        for (const file of sent.files) {
          fileIds.push(await this.uploadFile(file));
        }
      } catch {
        if (this.#outbox.waits(sent)) {
          this.#outbox.fail(sent, MESSAGES.attachmentsNotSent);
          this.#emit();
        }
        return false;
      }
      // The first try can still have turned up in the log meanwhile.
      if (!this.#outbox.waits(sent)) {
        return false;
      }
    }
    const taken = this.#sendChat(
      sent.sessionId,
      sent.text,
      sent.override,
      imageIds,
      fileIds,
      sent.replyTo,
    );
    if (taken) {
      this.#outbox.resent(sent);
    } else {
      this.#outbox.fail(
        sent,
        this.#ready ? MESSAGES.invalid : MESSAGES.notConnected,
      );
    }
    this.#emit();
    return taken;
  };

  readonly discardSend = (id: bigint): void => {
    this.#outbox.discard(id);
    this.#emit();
  };

  readonly uploadImage = (image: Blob): Promise<string> =>
    this.#upload((key) => api.uploadImage(key, image));

  readonly uploadFile = (file: SentFile): Promise<string> =>
    this.#upload((key) => api.uploadFile(key, file));

  async #upload(upload: (key: string) => Promise<string>): Promise<string> {
    const key = this.#key;
    const stale = () => new api.RequestError(0, "stale");
    if (key === "") {
      throw stale();
    }
    let uploaded: string;
    try {
      uploaded = await upload(key);
    } catch (error) {
      if (key !== this.#key) {
        throw stale();
      }
      if (error instanceof api.RequestError && error.status === 401) {
        this.#forget(MESSAGES.unauthorized);
      }
      throw error;
    }
    if (key !== this.#key) {
      throw stale();
    }
    return uploaded;
  }

  readonly markRead = (mark: ReadMark): void => {
    if (this.#key !== "") this.#reads.add(mark);
  };

  async #postRead(mark: ReadMark): Promise<void> {
    const key = this.#key;
    try {
      await api.markRead(key, mark);
    } catch (error) {
      if (
        key === this.#key &&
        error instanceof api.RequestError &&
        error.status === 401
      ) {
        this.#forget(MESSAGES.unauthorized);
      }
      throw error;
    }
  }

  readonly decide = (approvalId: bigint, approve: boolean): void => {
    const socket = this.#socket;
    if (socket === null || !this.#ready) {
      this.#report(MESSAGES.notConnected);
      return;
    }
    if (approvalId > 0n) {
      this.#outbox.decided(approvalId);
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

  readonly grant = async (
    nodeId: number,
    scopes: number,
    botIds?: readonly number[] | null,
    showFailure?: (message: string) => boolean,
  ): Promise<boolean> => {
    const known = this.#nodes.find(({ id }) => id === nodeId);
    if (
      !Number.isSafeInteger(nodeId) ||
      nodeId <= 0 ||
      !Number.isInteger(scopes) ||
      scopes < 0 ||
      (scopes & ~(known?.supported ?? LEGACY_SCOPES)) !== 0 ||
      // An engine that does not tell a node's bots would ignore them.
      (botIds !== undefined &&
        (known?.bot_ids === undefined ||
          (botIds !== null && !isBotList(botIds))))
    ) {
      this.#report(MESSAGES.invalid, showFailure);
      return false;
    }
    return this.#act(
      (key) => api.grantNode(key, nodeId, scopes, botIds),
      (node) => {
        this.#requests.nodes += 1;
        this.#nodes = this.#nodes.map((known) =>
          known.id === node.id ? node : known,
        );
      },
      showFailure,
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
        // The node linked with a device goes with it.
        const linked = this.#devices.find(
          (device) => device.linked_device_id === id,
        );
        const left = (entry: { readonly id: number }) =>
          entry.id !== id && entry.id !== linked?.id;
        this.#devices = this.#devices.filter(left);
        if (
          revoked === undefined ||
          revoked.kind === "node" ||
          linked !== undefined
        ) {
          this.#nodes = this.#nodes.filter(left);
          // Replaces a node list from before the ack that is still in flight.
          this.#fetch("nodes");
        }
      },
    );
  };

  readonly createBot = (
    name: string,
    onCreated: (sessionId: bigint) => void,
    ai?: BotModel,
    imported?: BotImport,
  ): Promise<string | null> | undefined => {
    const checked = checkedName(name);
    if (checked === null) {
      if (imported !== undefined) return Promise.resolve(MESSAGES.invalid);
      this.#report(MESSAGES.invalid);
      return undefined;
    }
    // A change of workspace can end the request without reporting an
    // error to the previous pairing.
    let failure: string = MESSAGES.notConnected;
    const showImportFailure = (message: string) => {
      failure =
        message === MESSAGES.requestFailed
          ? "Could not confirm the import. Check your bot list before trying again."
          : message;
      return true;
    };
    const explain = ai === undefined ? undefined : botModelMessage;
    const result = this.#act(
      (key) => api.createBot(key, checked, ai, imported),
      (sessionId) => {
        this.#fetch("bots");
        this.#fetch("tree");
        onCreated(sessionId);
      },
      imported === undefined ? undefined : showImportFailure,
      imported === undefined
        ? explain
        : (error) => botImportMessage(error, imported),
    );
    if (imported === undefined) {
      void result;
      return undefined;
    }
    return result.then((ok) => (ok ? null : failure));
  };

  readonly refresh = (): void => {
    this.#fetch("bots");
    this.#fetch("nodes");
    this.#fetch("devices");
    this.#fetch("tree");
  };

  readonly changeTree = async (
    change: TreeChange,
    ...then: readonly TreeChange[]
  ): Promise<number> => {
    const steps = [change, ...then].map((step) => {
      const checked = checkChange(step);
      if (checked === null) {
        throw api.invalid();
      }
      return checked;
    });
    const key = this.#key;
    if (key === "") {
      throw new api.RequestError(0, "stale");
    }
    if (!validFolderMoves(this.#shownTree()?.folders ?? [], steps)) {
      throw api.invalid();
    }
    let changed = 0;
    if (steps.every(isPlacement)) {
      changed = await this.#move(key, steps);
    } else {
      for (const step of steps) {
        changed = await this.#change(key, step);
      }
    }
    // Only a tree read after the change holds it. A failed read is repeated
    // by the poll or after a reconnect; the change stays applied and shows
    // then, so the ID is still the answer.
    const read = await this.#reloadTree();
    if (key !== this.#key) {
      throw new api.RequestError(0, "stale");
    }
    const last = steps.at(-1);
    if (last?.op === "chat") {
      // Another device can delete a recipient between creation and the
      // first send. Never reopen a vanished chat or send its draft.
      if (read) {
        if (!this.#tree?.chats.some(({ id }) => id === changed)) {
          throw api.invalid();
        }
      } else {
        const recipients = last.members.length ? last.members : [last.bot_id];
        if (
          !recipients.every((id) => this.#bots.some((bot) => bot.id === id))
        ) {
          throw api.invalid();
        }
        this.#addChat(changed, last);
      }
    }
    return changed;
  };

  /** Sends one checked change; resolves to the ID it answers. */
  async #change(key: string, change: TreeChange): Promise<number> {
    const stale = () => new api.RequestError(0, "stale");
    if (key !== this.#key) {
      throw stale();
    }
    let changed: number;
    try {
      changed = await api.changeTree(key, change);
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
    return changed;
  }

  /**
   * Shows `steps` at once, then sends them one after another, up to the
   * first that fails, once every move made before was answered; resolves to
   * the ID the last one answers.
   */
  async #move(key: string, steps: readonly Placement[]): Promise<number> {
    const moves = steps.map((change): Move => ({ change, settled: null }));
    this.#moves = [...this.#moves, ...moves];
    this.#emit();
    const sent = this.#sending.then(async () => {
      let changed = 0;
      for (const move of moves) {
        changed = await this.#change(key, move.change);
        move.settled = this.#requests.tree;
      }
      return changed;
    });
    this.#sending = sent.catch(() => undefined);
    try {
      return await sent;
    } catch (error) {
      // Unpairing dropped every move already.
      if (key === this.#key) {
        await this.#giveUp(
          moves.filter((move) => move.settled === null),
          error,
        );
        if (key !== this.#key) {
          throw new api.RequestError(0, "stale");
        }
      }
      throw error;
    }
  }

  /**
   * Takes back `moves`, the first of which failed with `error` and the rest
   * of which were never sent. One the engine refused changed nothing. Any
   * other may have been made all the same: it stays where it shows until
   * the tree is read again, instead of going back and forth.
   */
  async #giveUp(moves: readonly Move[], error: unknown): Promise<void> {
    const refused =
      error instanceof api.RequestError &&
      error.status >= 400 &&
      error.status < 500;
    if (refused) {
      // The list the move was made on may be out of date.
      this.#fetch("tree");
    } else {
      for (const move of moves) {
        move.settled = this.#requests.tree;
      }
      if (await this.#reloadTree()) {
        return;
      }
    }
    this.#moves = this.#moves.filter((move) => !moves.includes(move));
    this.#emit();
  }

  /** The last tree read with the moves it may not hold yet. */
  #shownTree(): ChatTree | null {
    const tree = this.#tree;
    const moves = this.#moves;
    if (tree === null || moves.length === 0) {
      return tree;
    }
    if (this.#moved?.tree !== tree || this.#moved.moves !== moves) {
      const shown = moves.reduce((now, { change }) => place(now, change), tree);
      this.#moved = { tree, moves, shown };
    }
    return this.#moved.shown;
  }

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
    const chat = this.#withSeen({
      id,
      botId: asked.bot_id,
      members: asked.members,
      title: asked.title,
      folderId: asked.folder_id,
      pinned: false,
      archived: false,
      activity: 0,
    });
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

  readonly quotes = async (
    sessionId: bigint,
    cursors: readonly bigint[],
  ): Promise<readonly Quote[]> => {
    const key = this.#key;
    const log = this.#log;
    const fresh = () => key !== "" && key === this.#key && log === this.#log;
    if (!fresh()) {
      throw new api.RequestError(0, "stale");
    }
    try {
      const quotes = await api.loadQuotes(key, sessionId, cursors);
      if (fresh()) {
        return quotes;
      }
    } catch (error) {
      if (fresh()) {
        if (error instanceof api.RequestError && error.status === 401) {
          this.#forget(MESSAGES.unauthorized);
        }
        throw error;
      }
    }
    throw new api.RequestError(0, "stale");
  };

  readonly fork = async (
    sessionId: bigint,
    cursor: bigint,
  ): Promise<bigint> => {
    const key = this.#key;
    const forked = await this.#branch((key) =>
      api.forkChat(key, sessionId, cursor),
    );
    // A failed read is repeated by the poll; the chat shows then.
    await this.#reloadTree();
    if (key !== this.#key) {
      throw new api.RequestError(0, "stale");
    }
    return forked;
  };

  readonly rewind = async (
    sessionId: bigint,
    cursor: bigint,
  ): Promise<Rewound> => {
    const rewound = await this.#branch((key) =>
      api.rewindChat(key, sessionId, cursor, this.#cursor),
    );
    await this.#follow(
      (event) => event.sessionId === sessionId && event.cursor >= rewound.id,
    );
    return rewound;
  };

  readonly restore = async (sessionId: bigint, id: bigint): Promise<void> => {
    await this.#branch((key) => api.restoreChat(key, sessionId, id));
    await this.#follow(
      ({ kind, text }) => kind === "chat_restored" && text === String(id),
    );
  };

  /** Runs one request on `Branches`, which rejects as `history` does. */
  async #branch<T>(run: (key: string) => Promise<T>): Promise<T> {
    const key = this.#key;
    const log = this.#log;
    const fresh = () => key !== "" && key === this.#key && log === this.#log;
    if (!fresh()) {
      throw new api.RequestError(0, "stale");
    }
    try {
      const result = await run(key);
      if (fresh()) {
        return result;
      }
    } catch (error) {
      if (fresh()) {
        if (error instanceof api.RequestError && error.status === 401) {
          this.#forget(MESSAGES.unauthorized);
        }
        throw error;
      }
    }
    throw new api.RequestError(0, "stale");
  }

  /**
   * Resolves once an event published is `told` to be the one waited for, the
   * connection is lost, or `FOLLOW_MS` passed.
   */
  #follow(told: (event: Event) => boolean): Promise<void> {
    if (!this.#ready || this.#published.some(told)) {
      return Promise.resolve();
    }
    return new Promise((resolve) => {
      const follower = {
        told,
        done: () => {
          window.clearTimeout(timer);
          this.#followers.delete(follower);
          resolve();
        },
      };
      const timer = window.setTimeout(follower.done, FOLLOW_MS);
      this.#followers.add(follower);
    });
  }

  readonly searchMessages = async (
    query: string,
    before: bigint | null,
    signal: AbortSignal,
  ): Promise<MessagePage> => {
    const key = this.#key;
    const log = this.#log;
    const fresh = () => key !== "" && key === this.#key && log === this.#log;
    let page: MessagePage | null = null;
    let failure: unknown = null;
    if (fresh()) {
      try {
        page = await api.searchMessages(key, query, before, signal);
      } catch (error) {
        failure = error;
      }
    }
    if (!fresh()) {
      throw new api.RequestError(0, "stale");
    }
    if (page === null) {
      if (failure instanceof api.RequestError && failure.status === 401) {
        this.#forget(MESSAGES.unauthorized);
      }
      throw failure;
    }
    return page;
  };

  #build(): Snapshot {
    const status = this.#status();
    return {
      status,
      error: this.#error,
      errorId: this.#errorId,
      linkNeed: status === "unpaired" ? this.#linkNeed : null,
      linkRetry: this.#linkRetry,
      invitation: this.#invitation,
      deviceId: this.#deviceId,
      key: this.#key,
      bots: this.#bots,
      nodes: this.#nodes,
      defaultBrowser: this.#defaultBrowser,
      devices: this.#devices,
      events: this.#published,
      pending: this.#outbox.shown,
      confirmed: this.#outbox.confirmed,
      // Without the bots that own its chats a tree would look empty.
      tree: this.#botsRead ? this.#shownTree() : null,
      tail:
        this.#start === null
          ? null
          : this.#start > this.#cut
            ? this.#start
            : this.#cut,
      log: this.#log,
      chatImages: this.#chatImages,
      chatFiles: this.#chatFiles,
      chatReplies: this.#chatReplies,
      chatBranches: this.#chatBranches,
      roomReads: this.#roomReads,
    };
  }

  #status(): EngineStatus {
    if (this.#replaced) return "replaced";
    if (this.#pairing || this.#link !== null) {
      return "pairing";
    }
    if (this.#suspended !== "") return "suspended";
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

  /**
   * Publishes the state as it now is, with any live events still pending;
   * `pieces` when nothing changed but for some that are pieces of a reply.
   */
  #emit(pieces = false): void {
    window.clearTimeout(this.#trailing);
    this.#trailing = undefined;
    if (this.#refusal?.of.told === true) {
      const { of, errorId } = this.#refusal;
      this.#refusal = null;
      if (errorId === this.#errorId && of.problem === this.#error) {
        this.#error = null;
      }
    }
    const publishing = this.#unpublished;
    let alerts: readonly bigint[] = [];
    if (publishing) {
      this.#unpublished = false;
      this.#unsettled = false;
      this.#published = this.#events.slice();
      this.#outbox.publish();
      alerts = this.#alerts;
      this.#alerts = [];
      this.#publishedAt = performance.now();
    }
    this.#snapshot = this.#build();
    if (!pieces) {
      this.#settled = this.#snapshot;
    }
    for (const listener of this.#listeners) {
      listener();
    }
    if (publishing) {
      // React renders in a microtask the listeners queued. Counting from its
      // end leaves the page free in between, however long a render takes.
      queueMicrotask(() => {
        this.#publishedAt = performance.now();
      });
    }
    for (const cursor of alerts) {
      notifyLive(cursor);
    }
    for (const { told, done } of this.#followers) {
      if (!this.#ready || (publishing && this.#published.some(told))) {
        done();
      }
    }
  }

  /**
   * Show the first tool step at once. Anything else (including text, errors,
   * approvals and turn endings) flushes that run at once, in log order.
   * A split marker or read mark on its own neither starts nor interrupts a
   * run.
   */
  #emitEvents({ kind, approvalId }: Event): void {
    const tools =
      kind === "ai_boundary" || kind === "chat_read"
        ? this.#toolTraffic
        : kind === "ai_tool" ||
          kind === "ai_screen" ||
          (kind === "result" && approvalId === 0n);
    if (tools !== this.#toolTraffic) {
      this.#toolTraffic = tools;
      this.#emit();
      return;
    }
    // A timer, not an animation frame, so a hidden page keeps up too.
    const interval = tools ? TOOL_PUBLISH_MS : PUBLISH_MS;
    const left = this.#publishedAt + interval - performance.now();
    if (left <= 0) {
      this.#emit(!this.#unsettled);
    } else {
      this.#trailing ??= window.setTimeout(() => {
        this.#emit(!this.#unsettled);
      }, left);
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
        if (key === null) {
          // Finishes what an app closed while disconnecting left behind.
          disconnectNotifications("");
          this.#linkNeed = "required";
        }
        if (this.#blocked !== null) {
          this.#error = null;
        }
        this.#blocked = null;
      } catch (error) {
        key = null;
        // The native shell rejects with its key store's code as the cause.
        this.#blocked =
          error instanceof Error && error.cause === "unsupported"
            ? "unsupported"
            : "failed";
        this.#error = this.#blockedMessage();
        this.#linkNeed = "held";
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

  /** A change elsewhere ends this tab, never signs it into another account. */
  readonly #checkStore = (): void => {
    if (this.#replaced || this.#blocked !== null) return;
    void this.#checkCurrent();
  };

  async #checkCurrent(): Promise<boolean> {
    await this.#loading;
    await this.#clearing;
    const key = this.#suspended || this.#key;
    const epoch = this.#epoch;
    const current = await this.#store.current(key).catch(() => false);
    if (epoch !== this.#epoch || key !== (this.#suspended || this.#key)) {
      return false;
    }
    if (!current) this.#replace();
    return current && !this.#replaced;
  }

  #replace(): void {
    this.#epoch += 1;
    this.#dropLink();
    this.#replaced = true;
    cancelPushChoice();
    this.#close();
    this.#clearData();
    this.#suspended = "";
    this.#key = "";
    this.#error = null;
    this.#emit();
  }

  #dropLink(): void {
    if (this.#link !== null) window.clearTimeout(this.#link.timer);
    this.#link = null;
    this.#linkRetry = null;
    this.#invitation = null;
  }

  #leaveLink(expired: boolean): void {
    this.#dropLink();
    this.#error = expired ? MESSAGES.badToken : null;
    this.#linkNeed = expired ? "refused" : "required";
    this.#emit();
  }

  /** Also check the clock: a background tab's timer can be late. */
  #currentToken(): string | null {
    return this.#link !== null && Date.now() < this.#link.expiresAt
      ? this.#link.token
      : null;
  }

  #offerRetry(message: string): void {
    const retry: LinkRetry = {
      busy: false,
      message,
      retry: () => {
        if (this.#linkRetry === retry) void this.#redeem();
      },
      cancel: () => {
        if (this.#linkRetry === retry) this.#leaveLink(false);
      },
    };
    this.#linkRetry = retry;
  }

  #askProfile(): void {
    this.#linkRetry = null;
    const cancel = () => {
      if (this.#invitation?.cancel === cancel && !this.#pairing) {
        this.#leaveLink(false);
      }
    };
    this.#invitation = {
      busy: false,
      problem: null,
      cancel,
      submit: (profile) => {
        if (this.#invitation?.cancel !== cancel || this.#pairing) return;
        void this.#redeem(profile);
      },
    };
  }

  async #redeem(profile?: JoinProfile): Promise<void> {
    const epoch = this.#epoch;
    const previous = this.#suspended || this.#key;
    this.#pairing = true;
    this.#error = null;
    if (this.#linkRetry !== null) {
      this.#linkRetry = { ...this.#linkRetry, busy: true };
    }
    if (this.#invitation !== null) {
      this.#invitation = { ...this.#invitation, busy: true, problem: null };
    }
    this.#emit();
    // A removal that is still under way could take the new key with it.
    await this.#clearing;
    if (!(await this.#storeReady())) {
      this.#pairing = false;
      this.#dropLink();
      this.#error = this.#blockedMessage();
      this.#linkNeed = "held";
      this.#emit();
      return;
    }
    // A form or link may have been waiting in this tab while a different
    // tab paired. In that case leave both its key and this token alone.
    if (
      previous !== (this.#suspended || this.#key) ||
      !(await this.#checkCurrent()) ||
      epoch !== this.#epoch
    ) {
      this.#pairing = false;
      this.#dropLink();
      this.#emit();
      return;
    }
    const token = this.#currentToken();
    if (token === null) {
      this.#pairing = false;
      this.#leaveLink(true);
      return;
    }
    let paired: api.Paired;
    try {
      paired = await api.redeem(token, profile);
    } catch (error) {
      this.#pairing = false;
      if (epoch === this.#epoch) this.#pairingFailed(error);
      this.#emit();
      return;
    }
    this.#dropLink();
    if (epoch !== this.#epoch) {
      // Disconnected meanwhile: the new device must not stay paired.
      await this.#undo(paired, null);
      return;
    }
    let saved: boolean;
    try {
      saved = await this.#store.change(previous, async () => {
        await saveKey(paired.key);
        // End the old opt-in before releasing the pairing lock to other tabs.
        if (previous !== "") disconnectNotifications(previous);
      });
    } catch {
      // The previous key, if any, stays in use.
      await this.#undo(paired, MESSAGES.saveFailed);
      return;
    }
    if (!saved) {
      this.#replace();
      await this.#undo(paired, null);
      return;
    }
    if (epoch !== this.#epoch) {
      // A disconnect raced the write. Never erase a newer tab's pairing.
      await this.#store.change(paired.key, clearKey).catch(() => false);
      await this.#undo(paired, null);
      return;
    }
    if (previous === "") haptic("success");
    this.#suspended = "";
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
        if (inAndroidApp()) return MESSAGES.androidStoreFailed;
        if (inIosApp()) return MESSAGES.keychainFailed;
        return canChangeServer() || inDesktopApp()
          ? MESSAGES.computerFailed
          : MESSAGES.storeFailed;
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
    if (this.#error !== null) this.#linkNeed = "held";
    this.#emit();
  }

  #pairingFailed(error: unknown): void {
    const response = error instanceof api.RequestError ? error : null;
    const status = response?.status;
    const transient =
      status === undefined
        ? !(error instanceof SyntaxError)
        : status === 429 || (status >= 500 && status < 600);
    if (
      this.#currentToken() === null ||
      status === 401 ||
      (status === 400 && this.#invitation === null)
    ) {
      this.#dropLink();
      this.#error = MESSAGES.badToken;
      this.#linkNeed = "refused";
    } else if (
      this.#invitation !== null &&
      (transient || status === 400 || status === 409)
    ) {
      let problem: Invitation["problem"] = "unavailable";
      if (status === 400) problem = "profile";
      if (status === 409) problem = "username";
      if (status === 429) problem = "limited";
      if (status === 503 && response?.code === "member_setup_unavailable") {
        problem = "setup";
      }
      this.#invitation = { ...this.#invitation, busy: false, problem };
    } else if (status === 422 && this.#invitation === null) {
      this.#askProfile();
    } else if (transient) {
      this.#offerRetry(
        status === 429
          ? MESSAGES.pairLimited
          : response === null
            ? MESSAGES.requestFailed
            : MESSAGES.pairUnavailable,
      );
    } else {
      this.#dropLink();
      this.#error = codeMessage(response?.code ?? "invalid");
      this.#linkNeed = "held";
    }
  }

  /** Drops the key here and in storage, with all engine data. */
  #forget(error: string | null): void {
    this.#epoch += 1;
    this.#dropLink();
    const previous = this.#suspended || this.#key;
    this.#close();
    this.#clearData();
    this.#suspended = "";
    this.#key = "";
    this.#error = error;
    this.#linkNeed = null;
    this.#emit();
    const clearing: Promise<void> = this.#store
      .change(previous, () => {
        disconnectNotifications(previous, error !== null);
        return clearKey();
      })
      .then(
        (cleared) => {
          // Not over a later removal, or an error that came up meanwhile.
          if (this.#clearing !== clearing || this.#linkNeed !== null) return;
          if (!cleared) {
            this.#replace();
            return;
          }
          this.#linkNeed = "required";
          this.#emit();
        },
        () => {
          this.#error = MESSAGES.clearFailed;
          this.#linkNeed = "held";
          this.#emit();
        },
      );
    this.#clearing = clearing;
  }

  /** A suspended account may be restored. Keep the key, not its contents. */
  #suspend(): void {
    cancelPushChoice();
    this.#close();
    this.#clearData();
    this.#suspended = this.#key;
    this.#key = "";
    this.#error = null;
    this.#emit();
  }

  #clearData(): void {
    this.#deviceId = 0n;
    this.#chatImages = false;
    this.#chatFiles = false;
    this.#chatReplies = false;
    this.#chatBranches = false;
    this.#bots = [];
    this.#botsRead = false;
    this.#nodes = [];
    this.#defaultBrowser = false;
    this.#devices = [];
    this.#tree = null;
    this.#moves = [];
    this.#moved = null;
    this.#sending = Promise.resolve();
    this.#unread.clear();
    this.#events = [];
    this.#open.clear();
    this.#published = [];
    this.#outbox.clear();
    this.#restart();
    this.#failures = 0;
    this.#reset = false;
  }

  /**
   * Forgets the stream position and what was seen of the log, so the next
   * replay starts from zero.
   */
  #restart(): void {
    // Replies to tree requests sent before are dropped.
    this.#requests.tree += 1;
    this.#release(this.#requests.tree, false);
    this.#unpublished = false;
    this.#unsettled = false;
    this.#alerts = [];
    this.#cursor = 0n;
    this.#start = null;
    this.#internalCause = null;
    this.#replay = [];
    this.#cut = 0n;
    this.#log += 1;
    this.#activity.clear();
    this.#messages.clear();
    this.#reads.clear();
    this.#roomReads = new Map();
  }

  readonly #onOnline = (): void => {
    if (this.#socket === null && this.#retry !== undefined) {
      this.#connect();
    }
  };

  readonly #onPageHide = (): void => {
    this.#reads.flush();
  };

  /** Reconnects where it left off once the mobile app is shown again. */
  readonly #onVisibility = (): void => {
    // Before the socket closes, after which marks wait for the next one.
    if (document.visibilityState === "hidden") this.#reads.flush();
    if (away()) {
      this.#close();
      this.#emit();
    } else if (inIosApp() || inAndroidApp()) {
      this.#connect();
    }
  };

  #connect(): void {
    if (!this.#running || this.#key === "" || this.#socket !== null || away()) {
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

  /**
   * Closes the socket without a reconnect. The caller emits, which publishes
   * the events still pending.
   */
  #close(): void {
    const socket = this.#socket;
    this.#socket = null;
    this.#ready = false;
    this.#toolTraffic = false;
    this.#accountOverride = false;
    this.#outbox.closed();
    this.#reads.closed();
    window.clearTimeout(this.#retry);
    window.clearInterval(this.#watchdog);
    window.clearInterval(this.#poll);
    window.clearTimeout(this.#trailing);
    this.#trailing = undefined;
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
        this.#chatImages = payload.value.chatImages;
        this.#chatFiles = payload.value.chatFiles;
        this.#chatReplies = payload.value.chatReplies;
        this.#chatBranches = payload.value.chatBranches;
        this.#failures = 0;
        this.#error = null;
        this.#deviceId = payload.value.deviceId;
        if (payload.value.cursor > this.#cursor) {
          this.#cursor = payload.value.cursor;
        }
        if (this.#start === null) {
          // Fewer events than the window: the replay was the whole log.
          // Otherwise the window starts no later than the last
          // `RECENT_EVENTS` replayed, even with older open-turn context
          // ahead of it and new events after it.
          this.#start =
            this.#replay.length < RECENT_EVENTS ? 0n : (this.#replay[0] ?? 0n);
          this.#replay = [];
        }
        this.#outbox.replayed(
          (session) => this.#replying(session),
          MESSAGES.unconfirmed,
        );
        this.#reads.opened();
        this.#poll = window.setInterval(() => {
          for (const resource of new Set<Resource>([
            "nodes",
            "devices",
            ...this.#unread,
          ])) {
            this.#fetch(resource);
          }
        }, POLL_MS);
        this.#unpublished = true;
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
    // A replay from zero only holds what was sent before.
    if (
      event.kind === "user" &&
      this.#start !== null &&
      event.actorId === this.#deviceId
    ) {
      this.#outbox.store(event);
    }
    if (
      this.#start === null &&
      this.#replay.push(event.cursor) > RECENT_EVENTS
    ) {
      this.#replay.shift();
    }
    // Keep only the cursor of a legacy channel event, never its content.
    if (event.kind === CHANNEL || event.kind === "assignment") {
      this.#internalCause = String(event.cursor);
      if (event.kind === CHANNEL) {
        return;
      }
    }
    const read = readMark(event);
    if (read !== null) {
      this.#reads.covered(read);
      if (
        "room" in read &&
        read.count > (this.#roomReads.get(read.room) ?? 0)
      ) {
        this.#roomReads = new Map(this.#roomReads).set(read.room, read.count);
      }
    }
    const room = Number(event.sessionId);
    const first = room > 0 && !this.#activity.has(room);
    if (room > 0 && TREE_CHANGES[event.kind] !== true) {
      this.#activity.set(room, Number(event.cursor));
    }
    const notification = this.#trackTurn(event);
    const rewrites = REWRITES[event.kind] === true;
    if (rewrites) {
      this.#rewrite(event);
    }
    if (event.kind === "assistant") {
      // Pieces stay only as the record of a stopped or failed reply, and
      // other bots' turns running alongside keep all of theirs.
      compactTurn(this.#events, event);
    }
    this.#remember(room, event);
    this.#events.push(event);
    if (this.#events.length > MAX_EVENTS) {
      this.#trim();
    }
    // The replay before Ready is published at once with Ready.
    if (this.#ready) {
      if (
        event.kind === "bot" ||
        event.kind === "session" ||
        event.kind === "bot_profile_changed"
      ) {
        this.#fetch("bots");
      }
      if (TREE_CHANGES[event.kind] === true) {
        this.#fetch("tree");
      } else if (PIECES[event.kind] !== true) {
        this.#touch(room, event.kind, first);
      }
      if (notification) {
        this.#alerts.push(event.cursor);
      }
      this.#unpublished = true;
      this.#unsettled ||= event.kind !== "ai_delta";
      if (rewrites) {
        this.#emit();
      } else {
        this.#emitEvents(event);
      }
    }
  }

  /**
   * Drops the events of the chat `event` is about, which `history` now tells
   * otherwise, and what was made of them. The engine stopped its replies
   * first. An approval asked for before the first message taken back still
   * waits for its decision, which only a live event takes.
   */
  #rewrite({ kind, sessionId, cursor, text }: Event): void {
    const first =
      kind === "chat_rewound"
        ? BigInt(FIRST_REWOUND.exec(text)?.[0] ?? 0)
        : cursor;
    const pending = new Map<bigint, Event>();
    for (const event of this.#events) {
      if (event.sessionId !== sessionId) continue;
      if (event.kind === "approval_requested" && event.cursor < first) {
        pending.set(event.approvalId, event);
      } else if (
        event.kind === "approval_approved" ||
        event.kind === "approval_denied"
      ) {
        pending.delete(event.approvalId);
      }
    }
    this.#events = this.#events.filter(
      (event) =>
        event.sessionId !== sessionId ||
        pending.get(event.approvalId) === event,
    );
    const session = `${String(sessionId)}:`;
    for (const key of this.#open.keys()) {
      if (key.startsWith(session)) this.#open.delete(key);
    }
    const room = Number(sessionId);
    this.#activity.delete(room);
    this.#messages.delete(room);
    const waiting = this.#outbox
      .rewound(sessionId, cursor)
      .map((sent) => ({ sent, sentAtMs: sent.sentAtMs }));
    if (waiting.length > 0) {
      window.setTimeout(() => {
        if (this.#outbox.expire(waiting, t("connection.takenBack"))) {
          this.#emit();
        }
      }, TAKEN_BACK_MS);
    }
  }

  /**
   * Replay can start a turn that finishes live. Remember its trigger and
   * galleries even then, but only announce an event received after Ready.
   * An approval needs a person whatever caused the turn, also in session 0,
   * where the engine puts the requests of channel chats.
   */
  #trackTurn(event: Event): boolean {
    const { kind } = event;
    if (ACTED[kind] === true) {
      this.#outbox.acted(event, event.actorId === this.#deviceId);
    }
    if (kind === "approval_requested" || kind === "ask_requested") {
      return this.#ready && event.botId !== 0n;
    }
    if (kind === "ai_started") {
      this.#open.set(turnKey(event), {
        cursor: event.cursor,
        internal: event.text === this.#internalCause,
        images: false,
      });
    } else if (kind === "assistant_images") {
      const turn = this.#open.get(turnKey(event));
      if (turn !== undefined) {
        turn.images = true;
      }
    } else if (TERMINAL[kind] === true) {
      const key = turnKey(event);
      const turn = this.#open.get(key);
      this.#open.delete(key);
      if (turn !== undefined && !this.#replying(event.sessionId)) {
        this.#outbox.answered(event.sessionId, turn.cursor);
      }
      return (
        kind === "assistant" &&
        this.#ready &&
        event.sessionId !== 0n &&
        event.botId !== 0n &&
        turn?.internal !== true &&
        (turn?.images === true || /\S/u.test(event.text))
      );
    }
    return false;
  }

  /** Whether a turn is open in session `room`. */
  #replying(room: bigint): boolean {
    const session = `${String(room)}:`;
    for (const key of this.#open.keys()) {
      if (key.startsWith(session)) return true;
    }
    return false;
  }

  /**
   * Keeps the start of `event`, about to be appended, as the newest message
   * of session `room` if it is a message or a gallery, or that of the last
   * message of the reply it ends.
   */
  #remember(room: number, event: Event): void {
    const { kind, imageCount, fileCount } = event;
    if (
      room <= 0 ||
      (kind !== "user" && kind !== "assistant" && kind !== "assistant_images")
    ) {
      return;
    }
    const text =
      kind === "assistant"
        ? replyTail(this.#events, this.#events.length, event).text
        : event.text;
    if (text.trim() === "" && imageCount === 0 && fileCount === 0) {
      return;
    }
    this.#messages.set(room, {
      cursor: event.cursor,
      kind: kind === "user" ? "user" : "assistant",
      botId: event.botId,
      actorId: event.actorId,
      createdAtMs: event.createdAtMs,
      text: api.messageHead(text.trimStart()),
      ...(imageCount === 0 ? {} : { imageCount }),
      ...(fileCount === 0 ? {} : { fileCount }),
    });
  }

  /**
   * `chat` with the activity and message seen on the stream where they are
   * newer than its own; `chat` itself when neither is.
   */
  #withSeen(chat: ChatRoom): ChatRoom {
    const activity = this.#activity.get(chat.id) ?? 0;
    const message = this.#messages.get(chat.id);
    const active = activity > chat.activity;
    const spoken =
      message !== undefined &&
      message.cursor > (chat.lastMessage?.cursor ?? 0n);
    return active || spoken
      ? {
          ...chat,
          ...(active ? { activity } : {}),
          ...(spoken ? { lastMessage: message } : {}),
        }
      : chat;
  }

  /**
   * Raises the activity and last message of chat `room` to the newest seen,
   * without a reload; reply pieces are skipped, so a streaming reply keeps
   * the tree as it is.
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
    const seen = this.#withSeen(chat);
    if (seen !== chat) {
      const chats = tree.chats.slice();
      chats[index] = seen;
      this.#tree = { ...tree, chats };
    }
  }

  /**
   * The bot and tree reads triggered by a deletion can finish in either
   * order or fail independently. Drop the deleted bots' private chats now,
   * including groups where they weren't the lead. A bot we haven't seen
   * yet might just have been created; its chats stay.
   */
  #applyBots(bots: readonly Bot[]): void {
    const tree = this.#tree;
    const previous = this.#bots;
    this.#bots = bots;
    this.#botsRead = true;
    if (tree === null || previous.length === 0) return;

    const removed = new Set(previous.map(({ id }) => id));
    for (const bot of bots) removed.delete(bot.id);
    if (removed.size === 0) return;

    const gone = new Set<number>();
    for (const chat of tree.chats) {
      if (
        removed.has(chat.botId) ||
        chat.members.some((id) => removed.has(id))
      ) {
        gone.add(chat.id);
      }
    }
    if (gone.size === 0) return;
    this.#tree = {
      ...tree,
      chats: tree.chats.filter(({ id }) => !gone.has(id)),
      ...(tree.order === undefined
        ? {}
        : {
            order: tree.order.filter(
              ({ kind, id }) => kind !== "chat" || !gone.has(id),
            ),
          }),
    };
  }

  /**
   * Applies the tree `request` loaded with what was seen since it was read.
   * Moves settled before that request are now as the engine has them.
   */
  #applyTree(tree: ChatTree, request: number): void {
    // Conversely a primary chat, even archived, only disappears with
    // its bot. Don't remove a new bot whose primary hasn't appeared yet.
    if (this.#tree !== null && this.#bots.length > 0) {
      const missing = new Set(
        this.#bots.map(({ sessionId }) => Number(sessionId)),
      );
      for (const chat of tree.chats) missing.delete(chat.id);
      if (missing.size > 0) {
        const gone = new Set<number>();
        for (const chat of this.#tree.chats) {
          if (missing.has(chat.id)) gone.add(chat.botId);
        }
        if (gone.size > 0)
          this.#bots = this.#bots.filter(({ id }) => !gone.has(id));
      }
    }
    this.#moves = this.#moves.filter(
      ({ settled }) => settled === null || settled >= request,
    );
    this.#tree = {
      ...tree,
      chats: tree.chats.map((chat) => this.#withSeen(chat)),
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
      const open = turn ? this.#open.get(key)?.cursor : undefined;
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
    if (code === "unauthorized") {
      this.#forget(MESSAGES.unauthorized);
      return;
    }
    if (code === "forbidden") {
      if (!this.#ready) {
        this.#suspend();
        return;
      }
      // After Ready a single action can also be forbidden. Ask a route
      // that every active device may read before locking the workspace.
      this.#fetch("devices");
    }
    if (!this.#ready) {
      // Refused before Ready: the engine closes the socket next.
      if (code === "conflict") {
        // Our cursor is ahead of the engine's log: drop it and replay.
        this.#reset = true;
        this.#events = [];
        this.#open.clear();
        this.#published = [];
        this.#outbox.restart();
        this.#restart();
        // The tree stays until the next read, without the old log's messages.
        if (this.#tree !== null) {
          this.#tree = {
            ...this.#tree,
            chats: this.#tree.chats.map((chat) => ({
              ...chat,
              lastMessage: undefined,
            })),
          };
        }
      }
      return;
    }
    const refusal = this.#outbox.refused(code, codeMessage(code));
    if (refusal.told) {
      // The message it is about says so itself.
      this.#emit();
      return;
    }
    this.#report(refusal.problem);
    this.#refusal = { of: refusal, errorId: this.#errorId };
  }

  /**
   * Runs an authenticated request and applies its result; resolves to
   * whether the request succeeded. A failure is reported as by `#report`,
   * a refusal in the words of `explain` if given.
   */
  async #act<T>(
    run: (key: string) => Promise<T>,
    apply: (result: T) => void,
    showFailure?: (message: string) => boolean,
    explain?: (error: api.RequestError) => string,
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
      this.#failed(key, error, showFailure, explain);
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
          if (resource === "devices" && error.status === 403) {
            this.#suspend();
            return;
          }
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
            this.#applyTree(tree, request);
            this.#emit();
            this.#release(request, true);
          }
        }, failed);
        return;
      case "bots":
        api.listBots(key).then((bots) => {
          if (fresh()) {
            succeeded();
            this.#applyBots(bots);
            this.#emit();
          }
        }, failed);
        return;
      case "nodes":
        api.listNodes(key).then(({ nodes, defaultBrowser }) => {
          if (fresh()) {
            succeeded();
            this.#nodes = nodes;
            this.#defaultBrowser = defaultBrowser;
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
    explain?: (error: api.RequestError) => string,
  ): void {
    if (key !== this.#key) {
      return;
    }
    if (!(error instanceof api.RequestError)) {
      this.#report(MESSAGES.requestFailed, showFailure);
    } else if (error.status === 401) {
      this.#forget(MESSAGES.unauthorized);
    } else {
      this.#report(explain?.(error) ?? codeMessage(error.code), showFailure);
    }
  }

  /** Puts `message` in `error`, unless `showFailure` shows it to the user. */
  #report(message: string, showFailure?: (message: string) => boolean): void {
    if (showFailure?.(message) === true) {
      return;
    }
    this.#error = message;
    this.#errorId += 1;
    this.#emit();
  }
}
