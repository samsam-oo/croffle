import type { Event } from "../../generated/croffle/v1/envelope_pb";
import type { Key } from "../../i18n";
import type { BotImport } from "../bots/botImport";
import type { RoomSignalListener } from "./roomSignals";

export type { Event as ChatEvent } from "../../generated/croffle/v1/envelope_pb";

/** A bot of the shared roster with its session. */
export interface Bot {
  id: number;
  name: string;
  sessionId: bigint;
}

/**
 * The newest message or finished reply of a chat: `cursor` and the time are
 * those of its last event, `text` only its first characters. `actorId` 0
 * and `createdAtMs` 0 mean unknown. A gallery the AI showed counts as an
 * `assistant` message with its caption. `text` may be empty only with
 * images or files; `imageCount` and `fileCount` are absent without any.
 * A `post` in a friend or group chat has an `author` instead, an account ID,
 * and `authorBot`, numbered by its owner, or 0 for the person.
 */
export interface LastMessage {
  readonly cursor: bigint;
  readonly kind: "user" | "assistant" | "post";
  readonly author?: string;
  readonly authorBot?: number;
  readonly botId: bigint;
  readonly actorId: bigint;
  readonly createdAtMs: bigint;
  readonly text: string;
  readonly imageCount?: number;
  readonly fileCount?: number;
}

/**
 * One chat of the explorer: a bot's direct chat (`members` empty) or a
 * chat with several bots whose `botId` is its lead and `members` every
 * participant, lead included. `activity` is the cursor of its latest event,
 * 0 when nothing happened in it since it was created. `lastMessage` stands
 * in for messages `Engine.events` no longer or never held; absent when
 * there is none or the engine does not tell.
 * A friend or group chat is one too: `room` is its ID, `botId` 0.
 */
export interface ChatRoom {
  readonly id: number;
  readonly room?: string | undefined;
  readonly botId: number;
  readonly members: readonly number[];
  readonly title: string;
  readonly folderId: number | null;
  readonly pinned: boolean;
  readonly archived: boolean;
  /**
   * Usable but not in the chat list, its unread counts or its alerts; never
   * together with `archived`. Absent when it is not, as from older engines.
   */
  readonly hidden?: boolean;
  readonly activity: number;
  readonly lastMessage?: LastMessage | undefined;
  /** Absent for a chat that is no fork. */
  readonly fork?: ChatFork | undefined;
  /**
   * The last event of a friend or group chat from before the user came, which
   * `Engine.history` alone has, as what a fork copied. Absent without any.
   */
  readonly history?: bigint | undefined;
  /**
   * The chat of a connected app, which can neither be forked nor have
   * messages taken back. Absent: it is not.
   */
  readonly connected?: true | undefined;
}

/**
 * Where a forked chat comes from. What was copied is in its `history` alone,
 * never in `Engine.events`.
 */
export interface ChatFork {
  /** `tree` may no longer have it. */
  readonly chatId: number;
  /** Names the message of chat `chatId` after which it goes its own way. */
  readonly cursor: bigint;
  /** The last copied event in the fork itself. */
  readonly end: bigint;
}

/**
 * A folder of the explorer. Root folders omit parentId. Archiving a
 * folder hides its entire subtree.
 */
export interface ChatFolder {
  readonly id: number;
  readonly parentId?: number;
  readonly title: string;
  readonly archived: boolean;
  /**
   * Whether the user closed it, on whichever device; absent from engines
   * that do not keep it.
   */
  readonly closed?: boolean;
}

/** An item in the account's order. IDs are unique within each kind. */
export interface ChatRoot {
  readonly kind: "chat" | "folder" | "room";
  readonly id: number;
}

/**
 * `order` lists every item once, chats inside folders included, as last
 * arranged with new ones first; views filter it.
 */
export interface ChatTree {
  readonly chats: readonly ChatRoom[];
  readonly folders: readonly ChatFolder[];
  /** Private placements paired with People room IDs. Loose rooms omit folderId. */
  readonly rooms?: readonly {
    readonly id: number;
    readonly roomId: string;
    readonly folderId?: number;
  }[];
  readonly order?: readonly ChatRoot[];
}

/**
 * One change of the chat tree, in the engine's request fields. A `chat`
 * with empty `members` is a direct chat of `bot_id`; otherwise one with all
 * of `members`, led by `bot_id`. Each is a new chat of its own, whoever else
 * has the same bots. `reorder` puts item `kind` `id` just before or `after`
 * item `target_kind` `target_id` and leaves its folder alone, which `move`
 * changes; `folder_id` null means outside every folder. Shared rooms
 * only participate in `move` and `reorder`. `hide` takes a private chat out
 * of the list or back; shown again, it leaves an archived folder. `organize`
 * files loose bot chats by topic, puts folders first among siblings and
 * answers the ID that `undo_organize` takes back, or 0 when it changed
 * nothing.
 */
export type TreeChange =
  | {
      readonly op: "chat";
      readonly bot_id: number;
      readonly members: readonly number[];
      readonly title: string;
      readonly folder_id: number | null;
    }
  | { readonly op: "folder"; readonly title: string }
  | {
      readonly op: "rename";
      readonly kind: "chat" | "folder";
      readonly id: number;
      readonly title: string;
    }
  | {
      readonly op: "reorder";
      readonly kind: ChatRoot["kind"];
      readonly id: number;
      readonly target_kind: ChatRoot["kind"];
      readonly target_id: number;
      readonly after: boolean;
    }
  | {
      readonly op: "move";
      readonly kind: ChatRoot["kind"];
      readonly id: number;
      readonly folder_id: number | null;
    }
  | { readonly op: "pin"; readonly id: number; readonly pinned: boolean }
  | {
      readonly op: "archive";
      readonly kind: "chat" | "folder";
      readonly id: number;
      readonly archived: boolean;
    }
  | { readonly op: "fold"; readonly id: number; readonly closed: boolean }
  | { readonly op: "hide"; readonly id: number; readonly hidden: boolean }
  | { readonly op: "organize" }
  | { readonly op: "undo_organize"; readonly id: number };

/** A paired node; `scopes` is the granted bit set, 0 while pending. */
export interface NodeInfo {
  id: number;
  scopes: number;
  /**
   * The granted bits the node offers now, 0 while offline; absent from
   * engines that do not know the Browser scope.
   */
  effective?: number;
  /**
   * The bits the engine can grant; absent from engines that do not know the
   * MCP scope, which refuse it.
   */
  supported?: number;
  /**
   * The bots that may use it: `null` for every bot, including bots created
   * later; otherwise exactly these, none when empty. It stays when the
   * scopes are withdrawn. Absent from engines that let every bot use every
   * node, which cannot change it.
   */
  bot_ids?: readonly number[] | null;
  online: boolean;
  /** The user's name for it; absent while it has none. */
  name?: string;
  /** Host name it last reported; absent before it did. */
  hostname?: string;
}

/**
 * An active paired device or node as listed by the engine, without
 * secrets; a revoked one is deleted, not listed. Field names follow the
 * engine's JSON; every time is Unix epoch milliseconds.
 */
export interface Device {
  id: number;
  kind: string;
  /** When it paired. */
  paired_at: number;
  /**
   * Address of its latest authenticated connection, otherwise of its
   * pairing; null when the engine recorded neither.
   */
  last_ip: string | null;
  /**
   * Coarse browser and system, such as "Chrome on macOS"; null for nodes
   * and unknown clients.
   */
  client: string | null;
  /** Its latest authenticated connection; null before it ever connected. */
  last_connected_at: number | null;
  /** The user's name for a node, as in `NodeInfo`. */
  name?: string;
  /** Host name a node last reported, as in `NodeInfo`. */
  hostname?: string;
  /**
   * The device whose app set this node up on its own computer, and with which
   * it is revoked. A device has one such node at most. Absent for devices and
   * for nodes paired by hand.
   */
  linked_device_id?: number;
}

/**
 * The AI model one chat message asks for instead of the bot's saved choice.
 * An empty `model` is Auto: the provider CLI's default model.
 */
export interface ModelOverride {
  readonly provider: "codex" | "claude";
  readonly model: string;
  /**
   * Absent: the saved step's effort. Empty: Auto, the CLI's own default.
   * Otherwise a level the account's CLI reports for the model, shaped as
   * `EFFORT`; the engine checks it against the CLI.
   */
  readonly effort?: string;
  /**
   * Keeps the bot's saved model and overrides only the effort or Fast mode;
   * needs an empty `model` and an `effort` or `fast`.
   */
  readonly useSavedModel?: boolean;
  /**
   * Absent: the saved step's Fast mode, while the model used has one.
   * False: off. True: on, only for a named model whose CLI reports Fast
   * mode (or the saved one, with `useSavedModel`); the engine checks it.
   */
  readonly fast?: boolean;
  /**
   * Pins the message to this AI account (a positive safe integer): it runs
   * there alone with exactly this provider, model, absent effort as Auto,
   * and absent Fast as off, never on the saved steps or their fallbacks,
   * and fails when that account cannot answer. Never with `useSavedModel`.
   * Absent: the bot's saved order, as described above.
   */
  readonly accountId?: number;
}

/**
 * The signed-in AI account and model a new bot starts with; the engine
 * takes the provider from the account. An empty `model` is Auto: the
 * account CLI's default model.
 */
export interface BotModel {
  readonly accountId: number;
  readonly model: string;
}

/**
 * Where a chat history page lies: the events just before cursor `before`,
 * or just after cursor `after`, that cursor itself excluded.
 */
export type HistoryPage =
  { readonly before: bigint } | { readonly after: bigint };

/** One page of a session's logged events, oldest first, no channel messages. */
export interface ChatHistory {
  readonly events: readonly Event[];
  /** Whether further events lie beyond the page, in its direction. */
  readonly more: boolean;
}

/** A message whose text has every word of a search. */
export interface MessageHit {
  readonly cursor: bigint;
  readonly sessionId: number;
  readonly botId: number;
  /** `post` in a friend or group chat, by `author` as in `LastMessage`. */
  readonly role: "user" | "assistant" | "post";
  readonly author?: string;
  readonly authorBot?: number;
  /** 0 when unknown. */
  readonly createdAtMs: number;
  /** Plain text around the first match, on one line. */
  readonly snippet: string;
}

/** One page of found messages, newest first. */
export interface MessagePage {
  readonly hits: readonly MessageHit[];
  /** Where the search goes on; null once every message was searched. */
  readonly next: bigint | null;
  /** The engine stopped before the page was full. */
  readonly partial: boolean;
}

/**
 * How far a chat or shared room was read: up to event `cursor` of chat
 * `chat`, or the first `count` messages of the timeline of room `room`.
 */
export type ReadMark =
  | { readonly chat: number; readonly cursor: bigint }
  | { readonly room: string; readonly count: number };

/** The start of a message, for the one that answers it. */
export interface Quote {
  /** As it was asked for: how the app names the message. */
  readonly cursor: bigint;
  readonly role: "user" | "assistant";
  readonly botId: bigint;
  /** At most 300 characters, as written; may be empty with images or files. */
  readonly text: string;
  readonly imageCount: number;
  readonly fileCount: number;
}

/** An image of a message being sent, as this page has it. */
export interface SentImage {
  readonly image: Blob;
  /** Its `data:` URL. */
  readonly url: string;
}

/** What a file in a chat is, by its content. */
export type FileType = "text" | "csv" | "xlsx" | "pdf";

/** A file of a message being sent, as this page has it. */
export interface SentFile {
  readonly name: string;
  readonly type: FileType;
  /** The original. */
  readonly data: Blob;
  /** What was read from an Excel or PDF file; text and CSV are their own. */
  readonly text?: string;
  /** `text` is only the start of what the file has. */
  readonly truncated?: boolean;
}

/** A file of a message in the log. */
export interface ChatFile {
  readonly name: string;
  readonly type: FileType;
  /** Size of the original. */
  readonly bytes: number;
  /** Only the start of its text goes to the AI. */
  readonly truncated: boolean;
}

/**
 * What goes with a message: the IDs `uploadImage` and `uploadFile` answered,
 * or `Branches.rewind` gave back, in order, each for one message only, and
 * the same images and files as this page has them, to show and to send again.
 */
export interface Attachments {
  readonly imageIds: readonly string[];
  readonly images: readonly SentImage[];
  readonly fileIds: readonly string[];
  readonly files: readonly SentFile[];
}

/**
 * What `Branches.rewind` took back. The images and files of the message at
 * its cursor wait under these IDs for a few minutes, like uploads of this
 * device, to go with one more message.
 */
export interface Rewound {
  /** The cursor of its `chat_rewound` event, for `Branches.restore`. */
  readonly id: bigint;
  readonly images: readonly { readonly id: string }[];
  readonly files: readonly (ChatFile & { readonly id: string })[];
}

/**
 * Copying chats and taking messages back. Each rejects as `history` does;
 * with code `conflict` also when a reply is in the way or another device was
 * quicker.
 */
export interface Branches {
  /**
   * Copies the chat up to the message at `cursor`, as links name it, or all
   * of it for 0; resolves to the new chat's ID once `tree` holds it, or could
   * not be read.
   */
  readonly fork: (sessionId: bigint, cursor: bigint) => Promise<bigint>;
  /**
   * Takes back the `user` message at `cursor` and all after it, stopping a
   * reply that runs, which may take seconds. Resolves once `events` tell of
   * it, unless the connection is lost or slow.
   */
  readonly rewind: (sessionId: bigint, cursor: bigint) => Promise<Rewound>;
  /**
   * Brings back what rewind `id` took, until something is said in the chat.
   * Resolves as `rewind` does.
   */
  readonly restore: (sessionId: bigint, id: bigint) => Promise<void>;
}

/**
 * A chat message this device sent that `events` do not hold yet. It is in
 * the memory of this page only and goes with the pairing.
 */
export interface PendingSend {
  /** Stands in for the cursor of its event, after every real one. */
  readonly id: bigint;
  readonly sessionId: bigint;
  readonly text: string;
  readonly images: readonly SentImage[];
  readonly imageCount: number;
  /** Absent (fixtures): none. */
  readonly files?: readonly SentFile[];
  /** The cursor of the message it answers. Absent: none. */
  readonly replyTo?: bigint;
  readonly sentAtMs: number;
  /** `failed` until the user sends it again or lets it go. */
  readonly state: "sending" | "failed";
  /** Why it failed. */
  readonly problem: string | null;
}

/** Why something failed, as the key of its text; see `problemText`. */
export type ProblemKey = Extract<Key, `connection.${string}`>;

export type EngineStatus =
  | "unpaired"
  | "pairing"
  | "connecting"
  | "online"
  | "offline"
  | "suspended"
  | "replaced";

/**
 * What an unpaired device needs next: `required` a pairing link, `refused`
 * another one, since the engine did not take the last, and `held` that the
 * user reads `error`, which a new link alone does not solve.
 */
export type LinkNeed = "required" | "refused" | "held";

export interface JoinProfile {
  readonly username: string;
  readonly name: string;
}

/** Available only when the server requests a profile for a sign-up link. */
export interface Invitation {
  readonly busy: boolean;
  readonly problem:
    "username" | "profile" | "limited" | "unavailable" | "setup" | null;
  readonly submit: (profile: JoinProfile) => void;
  readonly cancel: () => void;
}

/** A failed attempt before the engine could tell us which link this is. */
export interface LinkRetry {
  readonly busy: boolean;
  readonly message: string;
  readonly retry: () => void;
  readonly cancel: () => void;
}

/** One job delegated from a chat, as recorded by the engine. */
export interface BotWait {
  readonly handoff_id: number;
  readonly job_id: number;
  readonly source_bot_id: number;
  readonly target_bot_id: number;
  readonly target_session_id: number;
  readonly source_turn: number;
  readonly created_at_ms: number;
  readonly source_bot_name: string | null;
  readonly target_bot_name: string | null;
  readonly target_session_title: string | null;
  readonly target_hidden: boolean | null;
  readonly source_rewound: boolean;
  readonly report_turn: number | null;
  readonly ended_at_ms: number | null;
  readonly state: "waiting" | "done" | "failed" | "cancelled";
  readonly phase:
    "pending" | "running" | "waiting" | "done" | "failed" | "cancelled";
  readonly handoff_state: "open" | "done" | "cancelled";
  readonly reply_truncated: boolean;
}

export interface BotWaitPage {
  readonly session_id: number;
  readonly title: string | null;
  readonly hidden: boolean;
  readonly waits: readonly BotWait[];
  readonly next_before: string | null;
}

export interface BotReplyPage {
  readonly job_id: number;
  readonly target_bot_id: number;
  readonly target_bot_name: string | null;
  readonly text: string;
  readonly offset: number;
  readonly next: number | null;
}

/** Everything the app reads from and does with the engine. */
export interface Engine {
  status: EngineStatus;
  /**
   * What went wrong last. A refusal known to be about a message is not here
   * but in its `pending`; one that may be goes once a message sent later got
   * through or one is sent again.
   */
  error: string | null;
  /** Distinguishes consecutive request failures with identical text. */
  errorId?: number;
  /**
   * Null unless `unpaired`, and while an earlier key is still being removed.
   * Absent (fixtures): as null.
   */
  linkNeed?: LinkNeed | null;
  linkRetry?: LinkRetry | null;
  invitation?: Invitation | null;
  deviceId: bigint;
  key: string;
  bots: readonly Bot[];
  nodes: readonly NodeInfo[];
  /**
   * Whether the browser that comes with the engine is available. It is no
   * node: it needs no pairing or scope, and `nodes` never holds it. Read
   * with `nodes`; false before the first read.
   */
  defaultBrowser: boolean;
  devices: readonly Device[];
  /**
   * The newest `ai_delta` pieces may be missing, and are there with whatever
   * else comes next: `live` has them.
   *
   * A `chat_rewound` or `chat_restored` event is the first one held of its
   * chat, but for approvals still pending from before: what came earlier may
   * not show any more, or show again, and comes from `history`.
   */
  events: readonly Event[];
  /**
   * `events` with every piece of a reply, as a store of its own, so that only
   * who shows the words renders for them (`useLive`). Absent (fixtures): as
   * `events`.
   */
  live?: {
    readonly subscribe: (listener: () => void) => () => void;
    readonly events: () => readonly Event[];
  };
  /**
   * First cursor of the contiguous live tail: `events` hold every logged
   * event from this cursor on, except channel messages, which the app never
   * shows, `chat_read` marks from before the page connected, and the
   * `ai_delta` pieces of completed turns; an `ai_boundary`
   * made from them stands in at the place of the last piece before each tool
   * call of a turn its engine marked none in.
   * Older events, such as the start of a turn still open, may also be
   * held, but the rest of them come only from `history`. 0n: `events` hold
   * the whole log. Null: not known yet, before the first `Ready`. Absent
   * (fixtures): as 0n.
   */
  tail?: bigint | null;
  /**
   * Generation of the event log: changes whenever `events` restart from
   * zero (unpairing, or the engine's log turned out shorter), so cursors
   * from before no longer belong to it. Absent (fixtures): as 0.
   */
  log?: number;
  pair: (input: string) => void;
  disconnect: () => void;
  /**
   * Sends chat text; `modelOverride` applies to this message only. Without
   * an `accountId` it applies to the bot's first step only, and only while
   * that step's provider matches it; with one, to that account alone.
   * With images or files `attached`, `text` may be empty. `replyTo` is the
   * cursor of the message of that chat it answers, as links name it; 0 or
   * absent for none.
   * False when not connected, the input is invalid, or `accountId`, images,
   * files or `replyTo` are given and the connected engine's `Ready` did not
   * announce support for them. Otherwise the message is in `pending` at once.
   */
  send: (
    sessionId: bigint,
    text: string,
    modelOverride?: ModelOverride,
    attached?: Attachments,
    replyTo?: bigint,
  ) => boolean;
  /**
   * Puts a message that `send` refused in `pending` as failed, so that it is
   * not lost where its text can go nowhere else. Takes what `send` does.
   */
  holdSend?: (...message: Parameters<Engine["send"]>) => void;
  /**
   * The messages sent from this page that wait for their event, or failed,
   * oldest first. One leaves as `events` get its event, never sooner or
   * later, so it shows exactly once. Absent (fixtures): none.
   */
  pending?: readonly PendingSend[];
  /**
   * The `id` in `pending` that a message of `events` had before, by its
   * cursor, both in decimal. Absent (fixtures): none.
   */
  confirmed?: ReadonlyMap<string, string>;
  /**
   * Sends a failed message of `pending` again, as its newest one; only ever
   * at the user's word, since the engine may have it after all. Resolves to
   * false when it could not be sent, and says why in the message.
   */
  retrySend?: (id: bigint) => Promise<boolean>;
  /** Drops a failed message of `pending`. */
  discardSend?: (id: bigint) => void;
  /**
   * Uploads one JPEG or PNG, its type set, for a message sent soon after;
   * resolves to its ID. Rejects with a `RequestError` when refused, with
   * code `stale` when this device was unpaired meanwhile; a refused key
   * unpairs it. Absent while the engine, as last connected, takes no images.
   */
  uploadImage?: (image: Blob) => Promise<string>;
  /** Uploads one file as `uploadImage` does an image. */
  uploadFile?: (file: SentFile) => Promise<string>;
  /**
   * Reads the start of the messages of a chat at `cursors`, 1 to `MAX_QUOTES`
   * different ones; those that no longer show there are left out. Rejects as
   * `history` does. Absent while the engine, as last connected, takes no
   * `replyTo`, so that nothing offers to answer a message.
   */
  quotes?: (
    sessionId: bigint,
    cursors: readonly bigint[],
  ) => Promise<readonly Quote[]>;
  /**
   * The engine, as last connected, has friend and group chats in the log.
   * Absent (fixtures): it has not.
   */
  readonly chatRooms?: boolean;
  /**
   * How often in a row this page and the engine did not understand each
   * other, as when the engine was updated. Absent (fixtures): as 0.
   */
  readonly mismatches?: number;
  /**
   * Reads the posts with those IDs, 1 to `MAX_QUOTES` different ones, of the
   * friend or group chat `sessionId`, each with only the start of its text.
   * One that is not in it is left out. Rejects as `history` does.
   */
  readonly posts?: (
    sessionId: bigint,
    ids: readonly string[],
  ) => Promise<readonly Event[]>;
  /**
   * Which of those posts, answers of bots there, stand right below their
   * question. Rejects as `history` does.
   */
  readonly adjacent?: (
    sessionId: bigint,
    ids: readonly string[],
  ) => Promise<ReadonlySet<string>>;
  /** What happens in friend and group chats and is not stored. */
  readonly roomSignals?: {
    readonly subscribe: (listener: RoomSignalListener) => () => void;
  };
  /**
   * Null while the engine, as last connected, knows no forks and takes no
   * message back. Absent (fixtures): as null.
   */
  readonly branches?: Branches | null;
  /**
   * Gives the message at `cursor` of a chat with one bot of the user's own a
   * reaction, or takes it back; the log tells of it. Rejects as `history`
   * does. Absent in older fixtures: nothing offers it.
   */
  readonly react?: (
    sessionId: bigint,
    cursor: bigint,
    emoji: string,
    on: boolean,
  ) => Promise<void>;
  decide: (approvalId: bigint, approve: boolean) => void;
  /**
   * Asks the engine to stop the AI turn that `ai_started` event `turn`
   * opened; resolves to false when the request failed.
   */
  cancel: (sessionId: bigint, turn: bigint) => Promise<boolean>;
  /**
   * Sets a node's scopes, 0 to withdraw them, and with `botIds` in the same
   * step the bots that may use it, as `NodeInfo.bot_ids`; without it they
   * stay as they are. `nodes` changes only once the engine answers. Resolves
   * and tells a failure as `renameNode` does.
   */
  grant: (
    nodeId: number,
    scopes: number,
    botIds?: readonly number[] | null,
    showFailure?: (message: string) => boolean,
  ) => Promise<boolean>;
  /**
   * Names a node, or with null goes back to its host name; resolves to
   * false when the request failed. The reason goes to `showFailure`, which
   * answers whether the user sees it there; if not, or without one, it is
   * in `error`. Absent in older fixtures.
   */
  renameNode?: (
    nodeId: number,
    name: string | null,
    showFailure?: (message: string) => boolean,
  ) => Promise<boolean>;
  revoke: (id: number) => void;
  /**
   * Adds a bot and reloads `bots` and `tree`. The bot is created with `ai`
   * as its model, or not at all; without it, the bot follows the engine's
   * default. Once the engine created it, calls `onCreated` with its primary
   * session's ID, usually before `bots` holds the bot; never when the
   * request failed or this device was unpaired meanwhile. Ordinary creation
   * reports failures in `error`. An import resolves to null on success or
   * a message to show alongside the reviewed text on failure.
   */
  createBot: (
    name: string,
    onCreated: (sessionId: bigint) => void,
    ai?: BotModel,
    imported?: BotImport,
  ) => Promise<string | null> | undefined;
  refresh: () => void;
  /**
   * The chat tree, once it and `bots` loaded after `Ready`; it stays across
   * reconnects and reloads on every tree change from any device. Absent
   * before then, when no chat is shown yet, since any may be archived; older
   * fixtures, without `changeTree`, have none, and `primaryTree(bots)` stands
   * in.
   */
  tree?: ChatTree;
  /**
   * Applies a tree change, and those in `then` one after another up to the
   * first that fails; resolves to the ID of the item the last one
   * created or changed, once the reloaded tree holds them. If that reload
   * fails, a new chat is in `tree` as asked for until the next read, and any
   * other change shows with it. `organize` resolves to its undo ID, or 0
   * when it found no related chats to file, after an AI run that may take
   * over a minute.
   *
   * Changes that all only place items (`pin`, `move`, `reorder`) are in
   * `tree` at once, before this returns, and stay there until a tree read
   * after them says what the engine has. Such calls are sent in the order
   * made. One the engine refuses leaves `tree` at once, with those after it
   * in the same call; one whose outcome is unknown, once the tree was read
   * again or could not be.
   * Rejects with a `RequestError`: code `invalid` for a malformed change,
   * unsent; the engine's code when refused, such as `conflict` for an
   * outdated undo; `stale` when this device was unpaired meanwhile. A
   * refused key unpairs the device like any other request; other failures
   * leave `error` alone. Absent in older fixtures.
   */
  changeTree?: (
    change: TreeChange,
    ...then: readonly TreeChange[]
  ) => Promise<number>;
  /**
   * Loads one page of the session's logged events over HTTP; never changes
   * `events` or the stream's resume cursor. Rejects with a `RequestError`
   * when the request fails or is refused, with code `stale` when this device
   * was unpaired or the log was reloaded meanwhile. A refused key unpairs
   * the device like any other request; other failures leave `error` alone.
   */
  history?: (sessionId: bigint, page: HistoryPage) => Promise<ChatHistory>;
  /** A paired snapshot of delegated jobs; cursors are opaque server values. */
  botWaits?: (
    sessionId: bigint,
    before: string | null,
    signal: AbortSignal,
  ) => Promise<BotWaitPage>;
  /** Reads, never resends, one UTF-8 slice of a completed report's reply. */
  botReply?: (
    sessionId: bigint,
    jobId: number,
    offset: number,
    signal: AbortSignal,
  ) => Promise<BotReplyPage>;
  /**
   * Searches the messages of the open chats, from the newest one or on from
   * the `next` of the page before. Rejects as `history` does; an engine from
   * before message search answers 404. Absent in older fixtures.
   */
  searchMessages?: (
    query: string,
    before: bigint | null,
    signal: AbortSignal,
  ) => Promise<MessagePage>;
  /**
   * Tells the account's other devices, in a moment, that this one showed the
   * messages up to `mark`; again after a reconnect if it could not. Failures
   * are never told, and nothing renders for it. Absent in older fixtures.
   */
  markRead?: (mark: ReadMark) => void;
  /**
   * How many messages of each shared room any device has read, by room ID, as
   * told since this page loaded; the same object until one changes. Marks of
   * chats are `chat_read` events in `events`. Absent (fixtures): none.
   */
  roomReads?: ReadonlyMap<string, number>;
  /**
   * The edits, deletions and reactions told since this page loaded, for posts
   * it has or gets from elsewhere; see `withChanges`. Absent (fixtures): none.
   */
  postChanges?: ReadonlyMap<string, readonly Event[]>;
  /** Private reaction deltas retained for separately paged target messages. */
  chatReactionChanges?: ReadonlyMap<bigint, readonly Event[]>;
}
