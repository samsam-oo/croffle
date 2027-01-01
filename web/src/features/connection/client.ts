/**
 * Engine connection state machine behind `useEngine`: pairing, the stored
 * device key and the multiplexed RPC log with resumable cursors.
 * Chat stays in memory only; nothing
 * here is persisted except the device key, through the storage feature.
 */
import { create } from "@bufbuild/protobuf";
import {
  DecideSchema,
  type Event,
  type Ready,
} from "../../generated/croffle/v1/envelope_pb";
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import type {
  Attachments,
  Bot,
  BotModel,
  BotReplyPage,
  BotWaitPage,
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
  ProblemKey,
  Quote,
  ReadMark,
  Rewound,
  SentFile,
  TreeChange,
} from "./types";

import { inAndroidApp } from "../../android";
import { cancelPushChoice } from "../../browserPush";
import { inDesktopApp } from "../../desktop";
import { haptic, inIosApp } from "../../ios";
import { notifyLive } from "../../liveNotifications";
import { canChangeServer } from "../../server";
import { cancelTurn } from "../ai/api";
import type { BotImport } from "../bots/botImport";
import { isQuickChatWindow } from "../quickChat/window";
import { disconnectNotifications } from "../settings/notificationPlatform";
import { clearKey, loadKey, saveKey } from "../storage";
import { PairingStore } from "../storage/pairing";
import { compactTurn } from "./compact";
import * as chatRpc from "./chatRpc";
import * as api from "./http";
import { closeRpc, RPC_RETRY_MAX, rpcFor, RpcError } from "./rpc";
import { changed } from "./changes";
import { Outbox, type Outgoing } from "./outbox";
import { MAX_NAME_CHARS, problemText } from "./problems";
import {
  areUploadIds,
  isChatText,
  isKey,
  isModelOverride,
  isShownPost,
  pairingToken,
  chatMessage,
} from "./protocol";
import { isPostChange, type PostChanges } from "./postChanges";
import { chatReaction, type ChatReactionChanges } from "./chatReactions";
import { ReadReports, readMark } from "./reads";
import {
  parseRoomSignal,
  type RoomSignal,
  type RoomSignalListener,
} from "./roomSignals";
import { replyTail } from "./replyTail";
import {
  NEW_CHAT_TITLE,
  type Placement,
  checkChange,
  keepById,
  keepTree,
  isPlacement,
  place,
  validFolderMoves,
} from "./tree";

/** Maximum time to hold a link here. The server counts from issue. */
const LINK_LIMIT_MS = 5 * 60_000;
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

type NameOf<K> = K extends `connection.${infer Name}` ? Name : never;

/** Each `connection` text by its name, in the language when it is read. */
export const MESSAGES = new Proxy(
  {} as Readonly<Record<NameOf<ProblemKey>, string>>,
  {
    get: (_, name) => problemText(`connection.${String(name)}` as ProblemKey),
  },
);

const NOTHING_ATTACHED: Attachments = {
  imageIds: [],
  images: [],
  fileIds: [],
  files: [],
};

export interface Snapshot {
  status: EngineStatus;
  /** In the language when it is read, as what failed in the others. */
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
  /** Whether friend and group chats are in the log. */
  chatRooms: boolean;
  /**
   * Attempts since the last connection that ended because this page and the
   * engine did not understand each other, as when one is newer.
   */
  mismatches: number;
  /** Null until the first tree loads after pairing. */
  tree: ChatTree | null;
  roomReads: ReadonlyMap<string, number>;
  postChanges: PostChanges;
  chatReactionChanges: ChatReactionChanges;
}

type Resource = "bots" | "nodes" | "devices" | "tree";
type Blocked = "unsupported" | "failed" | null;

/** A step of a placement, shown until the engine's tree tells its outcome. */
interface Move {
  readonly change: Placement;
  /**
   * The newest tree request when the step was answered or given up: any
   * later one tells its outcome. Null while it is not.
   */
  settled: number | null;
}

function codeProblem(code: string): ProblemKey {
  switch (code) {
    case "unauthorized":
      return "connection.unauthorized";
    case "forbidden":
      return "connection.forbidden";
    case "conflict":
      return "connection.conflict";
    case "limited":
      return "connection.limited";
    case "invalid":
      return "connection.invalid";
    default:
      return "connection.unavailable";
  }
}

/** Whether the user sees `problem` there, instead of in `error`. */
type ShowProblem = (problem: ProblemKey) => boolean;

function inWords(
  show: ((message: string) => boolean) | undefined,
): ShowProblem | undefined {
  return show && ((problem) => show(problemText(problem)));
}

/** A background socket can still answer pings, suppressing mobile push. */
function away(): boolean {
  if (document.visibilityState !== "hidden") return false;
  return inIosApp() || inAndroidApp();
}

/** What went wrong creating a bot with a chosen AI account and model. */
function botModelProblem({ status, code }: api.RequestError): ProblemKey {
  switch (status) {
    case 409:
      return "connection.botSignedOut";
    case 400:
      return "connection.botModel";
    default:
      return codeProblem(code);
  }
}

function botImportProblem(
  error: api.RequestError,
  imported: BotImport,
): ProblemKey {
  // A timed-out request or malformed success reply may have committed.
  if (error.code === "timeout" || error.status === 0 || error.status === 504) {
    return "connection.requestFailed";
  }
  switch (error.status) {
    case 400:
      return "connection.importRefused";
    case 413:
      return imported.chats !== undefined || imported.notes !== undefined
        ? "connection.importTooLarge"
        : "connection.importTextTooLarge";
    case 404:
      return "connection.importUnsupported";
    default:
      return botModelProblem(error);
  }
}

export class EngineClient {
  #snapshot: Snapshot;
  #settled: Snapshot;
  readonly #listeners = new Set<() => void>();
  readonly #roomListeners = new Set<RoomSignalListener>();

  #running = false;
  #loading: Promise<Blocked> | null = null;
  #loaded = false;
  /** Why the key store cannot be used; pairing is refused while set. */
  #blocked: Blocked = null;
  #pairing = false;
  /** Shared by the first request, explicit retries and profile corrections. */
  #link: {
    token: string;
    claimId: string;
    expiresAt: number;
    timer: number;
  } | null = null;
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
  #error: ProblemKey | null = null;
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
  /** A retry replaces the previous attempt's still-pending receipt. */
  readonly #receipts = new WeakMap<Outgoing, Promise<unknown>>();
  /** What was read here and the engine does not know yet. */
  readonly #reads = new ReadReports((mark) => this.#postRead(mark));
  /** Read marks of shared rooms the log told of; replaced on change. */
  #roomReads: ReadonlyMap<string, number> = new Map();
  /** Kept beside `#events`, which drops old ones; replaced on change. */
  #postChanges: PostChanges = new Map();
  #chatReactionChanges: ChatReactionChanges = new Map();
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

  #subscription: (() => void) | null = null;
  /** Invalidates callbacks from a removed subscription, including call receipts. */
  #connection = 0;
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
  /** Whether it announced friend and group chats in the log. */
  #chatRooms = false;
  /** The log ended for more than a lost connection; `#again` tries anew. */
  #refused = false;
  #again: number | undefined;
  /** Times in a row that page and engine did not understand each other. */
  #mismatches = 0;
  /** Connection attempts that failed since the last `Ready`. */
  #failures = 0;
  #cursor = 0n;
  readonly #requests: Record<Resource, number> = {
    bots: 0,
    nodes: 0,
    devices: 0,
    tree: 0,
  };
  /**
   * The newest read of each resource while it is under way, and whether
   * something changed since that asks for one more.
   */
  readonly #reading = new Map<
    Resource,
    { readonly request: number; again: boolean }
  >();
  /** Resources whose newest read failed; the next invalidation retries them. */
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

  readonly subscribeRooms = (listener: RoomSignalListener): (() => void) => {
    this.#roomListeners.add(listener);
    return () => {
      this.#roomListeners.delete(listener);
    };
  };

  #tellRooms(signal: RoomSignal | null): void {
    for (const listener of this.#roomListeners) listener(signal);
  }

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
    window.addEventListener("focus", this.#wake);
    window.addEventListener("pageshow", this.#wake);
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
    window.removeEventListener("focus", this.#wake);
    window.removeEventListener("pageshow", this.#wake);
    window.removeEventListener("pagehide", this.#onPageHide);
    document.removeEventListener("visibilitychange", this.#onVisibility);
    this.#close();
    closeRpc(this.#key);
    this.#emit();
  };

  readonly pair = (input: string): void => {
    if (this.#pairing || this.#link !== null || this.#replaced) {
      return;
    }
    const parsed = pairingToken(input, window.location.origin);
    if ("error" in parsed) {
      this.#error = parsed.problem;
      this.#linkNeed = "refused";
      this.#emit();
      return;
    }
    this.#link = {
      token: parsed.token,
      claimId: Array.from(crypto.getRandomValues(new Uint8Array(16)), (byte) =>
        byte.toString(16).padStart(2, "0"),
      ).join(""),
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

  /** Require the engine's revocation receipt before dropping an active key. */
  readonly logout = (): void => {
    if (this.#replaced) return;
    if (this.#key === "") {
      this.disconnect();
    } else if (this.#deviceId === 0n) {
      this.#report("connection.notConnected");
    } else {
      this.revoke(Number(this.#deviceId));
    }
  };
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
    const receipt = this.#sendChat(
      sessionId,
      text,
      modelOverride,
      imageIds,
      fileIds,
      replyTo,
    );
    if (receipt === null) return false;
    const sent = this.#outbox.add(
      sessionId,
      text,
      modelOverride,
      images,
      imageIds.length,
      files,
      replyTo,
    );
    this.#receipt(receipt, sent);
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
      this.#ready ? "connection.invalid" : "connection.notConnected",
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
  ): Promise<unknown> | null {
    const images = imageIds.length > 0;
    const files = fileIds.length > 0;
    if (
      this.#subscription === null ||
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
      return null;
    }
    return rpcFor(this.#key).call({
      case: "sendChat",
      value: chatMessage(
        sessionId,
        text,
        modelOverride,
        imageIds,
        fileIds,
        replyTo,
      ),
    });
  }

  /**
   * Receipts identify their action, unlike the old stream's untagged errors.
   * A lost reply is not proof of failure: only replay can resolve that send,
   * and neither the transport nor this client resends it automatically.
   */
  #receipt(receipt: Promise<unknown>, sent?: Outgoing): void {
    const key = this.#key;
    const connection = this.#connection;
    if (sent !== undefined) this.#receipts.set(sent, receipt);
    void receipt.catch((error: unknown) => {
      if (
        key !== this.#key ||
        connection !== this.#connection ||
        (sent !== undefined && this.#receipts.get(sent) !== receipt)
      )
        return;
      const code = error instanceof RpcError ? error.code : "unavailable";
      if (code === "unauthorized") {
        this.#forget("connection.unauthorized");
        return;
      }
      if (code === "closed" || code === "disconnected" || code === "timeout")
        return;
      if (code === "forbidden") this.#fetch("devices");
      if (sent?.cursor === null) {
        this.#outbox.fail(sent, codeProblem(code));
        this.#emit();
      } else {
        this.#report(codeProblem(code));
      }
    });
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
          this.#outbox.fail(sent, "connection.attachmentsNotSent");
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
    if (taken !== null) {
      this.#outbox.resent(sent);
      this.#receipt(taken, sent);
    } else {
      this.#outbox.fail(
        sent,
        this.#ready ? "connection.invalid" : "connection.notConnected",
      );
    }
    this.#emit();
    return taken !== null;
  };

  readonly discardSend = (id: bigint): void => {
    this.#outbox.discard(id);
    this.#emit();
  };

  readonly uploadImage = (image: Blob): Promise<string> =>
    this.#upload((key) => api.uploadImage(key, image));

  readonly uploadFile = (file: SentFile): Promise<string> =>
    this.#upload((key) => chatRpc.uploadFile(key, file));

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
        this.#forget("connection.unauthorized");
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
    // A queued flush must not reopen the shared transport behind a hidden
    // mobile app after its log subscription was suspended.
    if (away() && this.#subscription === null)
      throw new RpcError("disconnected");
    const key = this.#key;
    try {
      await chatRpc.markRead(key, mark);
    } catch (error) {
      if (
        key === this.#key &&
        error instanceof api.RequestError &&
        error.status === 401
      ) {
        this.#forget("connection.unauthorized");
      }
      throw error;
    }
  }

  readonly decide = (approvalId: bigint, approve: boolean): void => {
    if (this.#subscription === null || !this.#ready) {
      this.#report("connection.notConnected");
      return;
    }
    if (approvalId > 0n) {
      this.#receipt(
        rpcFor(this.#key).call({
          case: "decide",
          value: create(DecideSchema, { approvalId, approve }),
        }),
      );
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
      this.#report("connection.invalid", inWords(showFailure));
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
      inWords(showFailure),
    );
  };

  readonly renameNode = async (
    nodeId: number,
    name: string | null,
    showFailure?: (message: string) => boolean,
  ): Promise<boolean> => {
    if (!Number.isSafeInteger(nodeId) || nodeId <= 0) {
      this.#report("connection.invalid", inWords(showFailure));
      return false;
    }
    const checked = name === null ? null : checkedName(name);
    if (name !== null && checked === null) {
      this.#report("connection.nodeName", inWords(showFailure));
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
        // Replaces a list from before the ack that is still in flight.
        this.#fetch("devices", true);
      },
      inWords(showFailure),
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
          this.#fetch("nodes", true);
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
      if (imported !== undefined) {
        return Promise.resolve(problemText("connection.invalid"));
      }
      this.#report("connection.invalid");
      return undefined;
    }
    // A change of workspace can end the request without reporting an
    // error to the previous pairing.
    let failure: ProblemKey = "connection.notConnected";
    const showImportFailure = (problem: ProblemKey) => {
      failure =
        problem === "connection.requestFailed"
          ? "connection.importUnconfirmed"
          : problem;
      return true;
    };
    const explain = ai === undefined ? undefined : botModelProblem;
    const result = this.#act(
      (key) => api.createBot(key, checked, ai, imported),
      (sessionId) => {
        this.#fetch("bots", true);
        this.#fetch("tree", true);
        onCreated(sessionId);
      },
      imported === undefined ? undefined : showImportFailure,
      imported === undefined
        ? explain
        : (error) => botImportProblem(error, imported),
    );
    if (imported === undefined) {
      void result;
      return undefined;
    }
    return result.then((ok) => (ok ? null : problemText(failure)));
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
    const last = steps.at(-1);
    if (last?.op === "rename" || last?.op === "folder") {
      // The form that asked for it closes now, however long the read takes.
      this.#showTitle(changed, last);
      void this.#reloadTree();
      return changed;
    }
    // Only a tree read after the change holds it. A failed read is repeated
    // by the poll or after a reconnect; the change stays applied and shows
    // then, so the ID is still the answer.
    const read = await this.#reloadTree();
    if (key !== this.#key) {
      throw new api.RequestError(0, "stale");
    }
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
        this.#forget("connection.unauthorized");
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
   * Shows the name the engine just gave item `id`, or the new folder with that
   * ID, until the tree is read again.
   */
  #showTitle(
    id: number,
    asked: Extract<TreeChange, { op: "rename" | "folder" }>,
  ): void {
    const tree = this.#tree;
    if (tree === null) return;
    const { title } = asked;
    if (asked.op === "folder") {
      if (tree.folders.some((folder) => folder.id === id)) return;
      this.#tree = {
        ...tree,
        folders: [...tree.folders, { id, title, archived: false }],
        ...(tree.order === undefined
          ? {}
          : { order: [{ kind: "folder" as const, id }, ...tree.order] }),
      };
    } else if (asked.kind === "folder") {
      this.#tree = {
        ...tree,
        folders: tree.folders.map((folder) =>
          folder.id === asked.id ? { ...folder, title } : folder,
        ),
      };
    } else {
      this.#tree = {
        ...tree,
        chats: tree.chats.map((chat) =>
          chat.id === asked.id ? { ...chat, title } : chat,
        ),
      };
    }
    this.#emit();
  }

  /**
   * Reloads the tree after a change, without waiting for a read from before
   * it; resolves once this read or a newer one settled, to whether it was
   * read.
   */
  #reloadTree(): Promise<boolean> {
    this.#fetch("tree", true);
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
          this.#forget("connection.unauthorized");
        }
        throw error;
      }
      if (!fresh()) {
        throw new api.RequestError(0, "stale");
      }
      const events = result.events.filter((event) => event.kind !== CHANNEL);
      const previous = this.#chatReactionChanges;
      for (const event of events) this.#reaction(event);
      if (previous !== this.#chatReactionChanges) this.#emit();
      const edge = result.events.at("before" in next ? 0 : -1);
      if (events.length > 0 || !result.more || edge === undefined) {
        return { events, more: result.more };
      }
      // Nothing to show on this page, but more past it: go on from its end.
      next =
        "before" in next ? { before: edge.cursor } : { after: edge.cursor };
    }
  };

  readonly botWaits = (
    sessionId: bigint,
    before: string | null,
    signal: AbortSignal,
  ): Promise<BotWaitPage> =>
    this.#branch((key) => api.loadBotWaits(key, sessionId, before, signal));

  readonly botReply = (
    sessionId: bigint,
    jobId: number,
    offset: number,
    signal: AbortSignal,
  ): Promise<BotReplyPage> =>
    this.#branch((key) =>
      api.loadBotReply(key, sessionId, jobId, offset, signal),
    );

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
          this.#forget("connection.unauthorized");
        }
        throw error;
      }
    }
    throw new api.RequestError(0, "stale");
  };

  readonly posts = (
    sessionId: bigint,
    ids: readonly string[],
  ): Promise<readonly Event[]> =>
    this.#branch((key) => api.loadPosts(key, sessionId, ids));

  readonly adjacent = (
    sessionId: bigint,
    ids: readonly string[],
  ): Promise<ReadonlySet<string>> =>
    this.#branch((key) => api.loadAdjacent(key, sessionId, ids));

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

  readonly react = (
    sessionId: bigint,
    cursor: bigint,
    emoji: string,
    on: boolean,
  ): Promise<void> =>
    this.#branch((key) => api.reactChat(key, sessionId, cursor, emoji, on));

  /** A paired, log-scoped request, which rejects as `history` does. */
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
          this.#forget("connection.unauthorized");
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
        this.#forget("connection.unauthorized");
      }
      throw failure;
    }
    return page;
  };

  #build(): Snapshot {
    const status = this.#status();
    const problem = this.#error;
    return {
      status,
      get error() {
        return problem && problemText(problem);
      },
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
      chatRooms: this.#chatRooms,
      mismatches: this.#mismatches,
      roomReads: this.#roomReads,
      postChanges: this.#postChanges,
      chatReactionChanges: this.#chatReactionChanges,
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
    if (!isQuickChatWindow()) {
      for (const cursor of alerts) {
        notifyLive(cursor);
      }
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

  /** Publishes what a read brought, if anything: most find all as it was. */
  #emitRead(): void {
    const now = this.#snapshot;
    const next = this.#build();
    if (
      (Object.keys(next) as (keyof Snapshot)[]).some(
        (field) => next[field] !== now[field],
      )
    ) {
      this.#emit();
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
          if (!isQuickChatWindow()) disconnectNotifications("");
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
        this.#error = this.#blockedProblem();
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
    closeRpc(this.#suspended || this.#key);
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
    this.#error = expired ? "connection.badToken" : null;
    this.#linkNeed = expired ? "refused" : "required";
    this.#emit();
  }

  /** Also check the clock: a background tab's timer can be late. */
  #currentLink() {
    return this.#link !== null && Date.now() < this.#link.expiresAt
      ? this.#link
      : null;
  }

  #offerRetry(problem: ProblemKey): void {
    const retry: LinkRetry = {
      busy: false,
      get message() {
        return problemText(problem);
      },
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
      this.#error = this.#blockedProblem();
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
    const link = this.#currentLink();
    if (link === null) {
      this.#pairing = false;
      this.#leaveLink(true);
      return;
    }
    let paired: api.Paired;
    try {
      paired = await api.redeem(link.token, link.claimId, profile);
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
      await this.#undo(paired, "connection.saveFailed");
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
    this.#close();
    closeRpc(previous);
    this.#suspended = "";
    this.#pairing = false;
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

  #blockedProblem(): ProblemKey | null {
    switch (this.#blocked) {
      case "unsupported":
        return "connection.storeUnsupported";
      case "failed":
        if (inAndroidApp()) return "connection.androidStoreFailed";
        if (inIosApp()) return "connection.keychainFailed";
        return canChangeServer() || inDesktopApp()
          ? "connection.computerFailed"
          : "connection.storeFailed";
      case null:
        return null;
    }
  }

  /** Revokes a device this client paired but cannot keep, with its own key. */
  async #undo(paired: api.Paired, error: ProblemKey | null): Promise<void> {
    let undone = true;
    try {
      await api.revokeDevice(paired.key, paired.id);
    } catch {
      undone = false;
    }
    this.#pairing = false;
    this.#error = undone ? error : "connection.stranded";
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
      this.#currentLink() === null ||
      status === 401 ||
      (status === 400 && this.#invitation === null)
    ) {
      this.#dropLink();
      this.#error = "connection.badToken";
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
          ? "connection.pairLimited"
          : response === null
            ? "connection.requestFailed"
            : "connection.pairUnavailable",
      );
    } else {
      this.#dropLink();
      this.#error = codeProblem(response?.code ?? "invalid");
      this.#linkNeed = "held";
    }
  }

  /** Drops the key here and in storage, with all engine data. */
  #forget(error: ProblemKey | null): void {
    this.#epoch += 1;
    this.#dropLink();
    const previous = this.#suspended || this.#key;
    this.#close();
    closeRpc(previous);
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
          this.#error = "connection.clearFailed";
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
    closeRpc(this.#key);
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
    this.#chatRooms = false;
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
    this.#reading.clear();
    this.#events = [];
    this.#open.clear();
    this.#published = [];
    this.#outbox.clear();
    this.#restart();
    this.#failures = 0;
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
    this.#postChanges = new Map();
    this.#chatReactionChanges = new Map();
  }

  readonly #onOnline = (): void => {
    // An attempt made without the network has nothing to wait for.
    if (!this.#ready && this.#subscription !== null) {
      rpcFor(this.#key).reconnect();
    } else {
      this.#wake();
    }
  };

  /**
   * The page is used again, maybe after the computer or phone slept: nothing
   * waits for a timer then, and a connection that says it is open proves it.
   */
  readonly #wake = (): void => {
    if (!this.#running || this.#key === "" || away()) return;
    if (this.#subscription === null) {
      this.#connect();
      this.#emit();
    } else {
      rpcFor(this.#key).wake();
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
      // Nothing that follows, such as the release of the view, may open
      // another socket: suspended with the app, it would look alive later.
      if (this.#key !== "") rpcFor(this.#key).pause();
      this.#emit();
    } else if (document.visibilityState === "visible") {
      if (this.#key !== "") rpcFor(this.#key).resume();
      this.#wake();
    }
  };

  #connect(): void {
    if (
      !this.#running ||
      this.#key === "" ||
      this.#subscription !== null ||
      away()
    ) {
      return;
    }
    window.clearTimeout(this.#again);
    if (this.#refused) {
      this.#refused = false;
      // What ended the log may have ended the transport with it.
      closeRpc(this.#key);
    }
    const connection = ++this.#connection;
    const current = () => this.#connection === connection;
    let connected = false;
    const unsubscribe = rpcFor(this.#key).subscribe(
      this.#cursor,
      (event) => {
        if (current()) this.#append(event);
      },
      (code) => {
        if (!current()) return;
        if (code === "conflict") {
          this.#close();
          closeRpc(this.#key);
          this.#events = [];
          this.#open.clear();
          this.#published = [];
          this.#outbox.restart();
          this.#restart();
          if (this.#tree !== null) {
            this.#tree = {
              ...this.#tree,
              chats: this.#tree.chats.map((chat) => ({
                ...chat,
                lastMessage: undefined,
              })),
            };
          }
          this.#connect();
          this.#emit();
        } else if (code === "unauthorized") {
          this.#forget("connection.unauthorized");
        } else if (code === "forbidden") {
          this.#suspend();
        } else {
          this.#close();
          this.#failures += 1;
          this.#refused = true;
          // An updated engine can send what this page does not know yet.
          if (code === "invalid") this.#mismatches += 1;
          // Nothing here is the last state: there is always another attempt.
          this.#again = window.setTimeout(() => {
            this.#connect();
          }, RPC_RETRY_MAX);
          const problem = codeProblem(code);
          if (this.#error === problem) this.#emit();
          else this.#report(problem);
        }
      },
      {
        recent: true,
        rooms: true,
        onRoomSignal: (json) => {
          const signal = current() ? parseRoomSignal(json) : null;
          if (signal !== null) this.#tellRooms(signal);
        },
        onReady: (ready) => {
          if (!current()) return;
          this.#connected(ready, !connected);
          connected = true;
        },
        onLost: () => {
          if (!current()) return;
          this.#ready = false;
          this.#toolTraffic = false;
          this.#accountOverride = false;
          this.#outbox.closed();
          this.#reads.closed();
          this.#tellRooms(null);
          this.#failures += 1;
          if (this.#error === null || this.#error === "connection.unanswered") {
            this.#error = "connection.unreachable";
          }
          this.#emit();
        },
        onChanged: (methods) => {
          if (!current()) return;
          changed(this.#key, methods);
          const all = methods.length === 0;
          const resources: readonly [RpcMethod, Resource][] = [
            [RpcMethod.BOTS_LIST, "bots"],
            [RpcMethod.NODES_LIST, "nodes"],
            [RpcMethod.DEVICES_LIST, "devices"],
            [RpcMethod.CHAT_TREE_GET, "tree"],
          ];
          for (const [method, resource] of resources) {
            if (all || methods.includes(method) || this.#unread.has(resource)) {
              this.#fetch(resource);
            }
          }
        },
      },
    );
    // subscribe can synchronously refuse; never retain that dead subscription.
    if (current()) this.#subscription = unsubscribe;
    else unsubscribe();
  }

  /** Stops this log consumer; the shared transport owns reconnect and pings. */
  #close(): void {
    const unsubscribe = this.#subscription;
    this.#subscription = null;
    this.#connection += 1;
    this.#ready = false;
    this.#toolTraffic = false;
    this.#accountOverride = false;
    this.#outbox.closed();
    this.#reads.closed();
    this.#tellRooms(null);
    window.clearTimeout(this.#trailing);
    this.#trailing = undefined;
    window.clearTimeout(this.#again);
    unsubscribe?.();
  }

  #connected(ready: Ready, first: boolean): void {
    this.#ready = true;
    this.#accountOverride = ready.chatAccountOverride;
    this.#chatImages = ready.chatImages;
    this.#chatFiles = ready.chatFiles;
    this.#chatReplies = ready.chatReplies;
    this.#chatBranches = ready.chatBranches;
    this.#chatRooms = ready.rooms;
    this.#failures = 0;
    this.#mismatches = 0;
    this.#error = null;
    this.#deviceId = ready.deviceId;
    if (ready.cursor > this.#cursor) this.#cursor = ready.cursor;
    if (this.#start === null) {
      this.#start =
        this.#replay.length < RECENT_EVENTS ? 0n : (this.#replay[0] ?? 0n);
      this.#replay = [];
    }
    this.#outbox.replayed(
      (session) => this.#replying(session),
      "connection.unconfirmed",
    );
    this.#reads.opened();
    this.#unpublished = true;
    // Reconnect invalidations come from the transport after onReady.
    if (first) this.refresh();
    this.#emit();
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
    if (
      room > 0 &&
      TREE_CHANGES[event.kind] !== true &&
      event.kind !== "chat_react" &&
      (event.post === undefined || isShownPost(event))
    ) {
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
    this.#reaction(event);
    const { of = "" } = event.post ?? {};
    if (isPostChange(event)) {
      this.#postChanges = new Map(this.#postChanges).set(of, [
        ...(this.#postChanges.get(of) ?? []),
        event,
      ]);
      // The tree tells what the latest message is by now.
      if (event.kind !== "post_react") this.#messages.delete(room);
    }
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
      // A note tells of a new name.
      if (
        TREE_CHANGES[event.kind] === true ||
        event.kind === "post_note" ||
        event.kind === "post_edit" ||
        event.kind === "post_delete"
      ) {
        this.#fetch("tree");
      } else if (PIECES[event.kind] !== true && event.kind !== "chat_react") {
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

  /** Keep deltas beyond the bounded live log for history targets not loaded yet. */
  #reaction(event: Event): void {
    const delta = chatReaction(event);
    if (delta === null) return;
    const previous = this.#chatReactionChanges.get(delta.of) ?? [];
    if (previous.some(({ cursor }) => cursor === event.cursor)) return;
    const changes = [...previous, event].sort((a, b) =>
      a.cursor < b.cursor ? -1 : a.cursor > b.cursor ? 1 : 0,
    );
    this.#chatReactionChanges = new Map(this.#chatReactionChanges).set(
      delta.of,
      changes,
    );
    this.#unpublished = true;
    this.#unsettled = true;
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
        if (this.#outbox.expire(waiting, "connection.takenBack")) {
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
    // The engine knows whose post it is, and who is told of it.
    if (kind === "post") return this.#ready && isShownPost(event);
    if (kind === "post_react") return this.#ready && event.post?.on === true;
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
    const { kind, imageCount, fileCount, post } = event;
    if (post !== undefined && isShownPost(event)) {
      // One message to several bots has its images and files at its first.
      const first =
        post.batch === ""
          ? event
          : (this.#events.find(
              ({ sessionId, post: other }) =>
                sessionId === event.sessionId && other?.batch === post.batch,
            ) ?? event);
      this.#messages.set(room, {
        cursor: event.cursor,
        kind: "post",
        author: post.author,
        authorBot: Number(post.authorBot),
        botId: 0n,
        actorId: 0n,
        createdAtMs: event.createdAtMs,
        text: api.messageHead(event.text.trimStart()),
        ...(first.imageCount === 0 ? {} : { imageCount: first.imageCount }),
        ...(first.fileCount === 0 ? {} : { fileCount: first.fileCount }),
      });
      return;
    }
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
    this.#bots = keepById(previous, bots);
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
    this.#tree = keepTree(this.#tree, {
      ...tree,
      chats: tree.chats.map((chat) => this.#withSeen(chat)),
    });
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

  /**
   * Runs an authenticated request and applies its result; resolves to
   * whether the request succeeded. A failure is reported as by `#report`,
   * a refusal as `explain` has it if given.
   */
  async #act<T>(
    run: (key: string) => Promise<T>,
    apply: (result: T) => void,
    showFailure?: ShowProblem,
    explain?: (error: api.RequestError) => ProblemKey,
  ): Promise<boolean> {
    const key = this.#key;
    if (key === "") {
      this.#report("connection.notConnected", showFailure);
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
   * Reloads one resource; only the newest response is applied. While a read
   * is under way, all that changes meanwhile is read once more after it,
   * unless `now` replaces it at once. While online, a read that gets no
   * answer is told until every failed read succeeded; once the connection is
   * lost too, it is that one problem.
   */
  #fetch(resource: Resource, now = false): void {
    const key = this.#key;
    if (key === "") {
      return;
    }
    const before = this.#reading.get(resource);
    // A read that a change made here outdated says nothing more.
    if (!now && before?.request === this.#requests[resource]) {
      before.again = true;
      return;
    }
    this.#requests[resource] += 1;
    const request = this.#requests[resource];
    const read = { request, again: false };
    this.#reading.set(resource, read);
    const fresh = () =>
      key === this.#key && request === this.#requests[resource];
    const ended = () => {
      if (this.#reading.get(resource) !== read) return;
      this.#reading.delete(resource);
      if (read.again) this.#fetch(resource);
    };
    const failed = (error: unknown) => {
      // The read that follows tells whether it still fails.
      if (fresh() && !read.again) {
        this.#unread.add(resource);
        if (error instanceof api.RequestError) {
          if (resource === "devices" && error.status === 403) {
            this.#suspend();
            return;
          }
          this.#failed(key, error);
        } else {
          this.#error ??= this.#ready
            ? "connection.unanswered"
            : "connection.unreachable";
          this.#emit();
        }
        if (resource === "tree") {
          this.#release(request, false);
        }
      }
      ended();
    };
    const succeeded = () => {
      this.#unread.delete(resource);
      if (this.#unread.size === 0 && this.#error === "connection.unanswered") {
        this.#error = null;
      }
    };
    switch (resource) {
      case "tree":
        api.loadTree(key).then((tree) => {
          if (fresh()) {
            succeeded();
            this.#applyTree(tree, request);
            this.#emitRead();
            this.#release(request, true);
          }
          ended();
        }, failed);
        return;
      case "bots":
        api.listBots(key).then((bots) => {
          if (fresh()) {
            succeeded();
            this.#applyBots(bots);
            this.#emitRead();
          }
          ended();
        }, failed);
        return;
      case "nodes":
        api.listNodes(key).then(({ nodes, defaultBrowser }) => {
          if (fresh()) {
            succeeded();
            this.#nodes = keepById(this.#nodes, nodes);
            this.#defaultBrowser = defaultBrowser;
            this.#emitRead();
          }
          ended();
        }, failed);
        return;
      case "devices":
        api.listDevices(key).then((devices) => {
          if (fresh()) {
            succeeded();
            this.#devices = keepById(this.#devices, devices);
            this.#emitRead();
          }
          ended();
        }, failed);
        return;
    }
  }

  #failed(
    key: string,
    error: unknown,
    showFailure?: ShowProblem,
    explain?: (error: api.RequestError) => ProblemKey,
  ): void {
    if (key !== this.#key) {
      return;
    }
    if (!(error instanceof api.RequestError)) {
      this.#report("connection.requestFailed", showFailure);
    } else if (error.status === 401) {
      this.#forget("connection.unauthorized");
    } else {
      this.#report(explain?.(error) ?? codeProblem(error.code), showFailure);
    }
  }

  /** Puts `problem` in `error`, unless `showFailure` shows it to the user. */
  #report(problem: ProblemKey, showFailure?: ShowProblem): void {
    if (showFailure?.(problem) === true) {
      return;
    }
    this.#error = problem;
    this.#errorId += 1;
    this.#emit();
  }
}
