import type { Event } from "../../generated/croffle/v1/envelope_pb";

export type { Event as ChatEvent } from "../../generated/croffle/v1/envelope_pb";

/** A bot of the shared roster with its session. */
export interface Bot {
  id: number;
  name: string;
  sessionId: bigint;
}

/**
 * One chat of the explorer: a bot's direct chat (`members` empty) or a
 * chat with several bots whose `botId` is its lead and `members` every
 * participant, lead included. `activity` is the cursor of its latest event,
 * 0 when nothing happened in it since it was created.
 */
export interface ChatRoom {
  readonly id: number;
  readonly botId: number;
  readonly members: readonly number[];
  readonly title: string;
  readonly folderId: number | null;
  readonly pinned: boolean;
  readonly archived: boolean;
  readonly activity: number;
}

/**
 * A folder of the explorer: one level, for chats with any bots. An
 * archived folder hides its chats with it.
 */
export interface ChatFolder {
  readonly id: number;
  readonly title: string;
  readonly archived: boolean;
}

/** An item of the explorer that the shared order places. */
export interface ChatRoot {
  readonly kind: "chat" | "folder";
  readonly id: number;
}

/**
 * Every chat and folder of the engine, shared by all devices. `order` lists
 * them all once, chats inside folders included, as last arranged with new
 * ones first; views filter it.
 */
export interface ChatTree {
  readonly chats: readonly ChatRoom[];
  readonly folders: readonly ChatFolder[];
  readonly order?: readonly ChatRoot[];
}

/**
 * One change of the chat tree, in the engine's request fields. A `chat`
 * with empty `members` is a direct chat of `bot_id`; otherwise one with all
 * of `members`, led by `bot_id`. Each is a new chat of its own, whoever else
 * has the same bots. `reorder` puts item `kind` `id` just before or `after`
 * item `target_kind` `target_id` and leaves its folder alone, which `move`
 * changes; `folder_id` null means outside every folder. `organize` files
 * loose chats into folders by their titles and answers the ID that
 * `undo_organize` takes back, or 0 when it changed nothing.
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
      readonly kind: "chat";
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

export type EngineStatus =
  "unpaired" | "pairing" | "connecting" | "online" | "offline";

/** Everything the app reads from and does with the engine. */
export interface Engine {
  status: EngineStatus;
  error: string | null;
  deviceId: bigint;
  key: string;
  bots: readonly Bot[];
  nodes: readonly NodeInfo[];
  devices: readonly Device[];
  events: readonly Event[];
  /**
   * First cursor of the contiguous live tail: `events` hold every logged
   * event from this cursor on, except channel messages, which the app never
   * shows, and the `ai_delta` pieces of completed turns; an `ai_boundary`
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
   * False when not connected, the input is invalid, or `accountId` is given
   * and the connected engine's `Ready` did not announce support for it.
   */
  send: (
    sessionId: bigint,
    text: string,
    modelOverride?: ModelOverride,
  ) => boolean;
  decide: (approvalId: bigint, approve: boolean) => void;
  /**
   * Asks the engine to stop the AI turn that `ai_started` event `turn`
   * opened; resolves to false when the request failed.
   */
  cancel: (sessionId: bigint, turn: bigint) => Promise<boolean>;
  grant: (nodeId: number, scopes: number) => void;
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
   * Adds a bot and reloads `bots` and `tree`. Once the engine created it,
   * calls `onCreated` with its primary session's ID, usually before `bots`
   * holds the bot; never when the request failed or this device was
   * unpaired meanwhile. A failure is in `error`.
   */
  createBot: (name: string, onCreated: (sessionId: bigint) => void) => void;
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
   * Applies one tree change and resolves to the ID of the chat or folder it
   * created or changed, once the reloaded tree holds the change. If that
   * reload fails, a new chat is in `tree` as asked for until the next read,
   * and any other change shows with it. `organize` resolves to its undo ID,
   * or 0 when it found no related chats to file, after an AI run that may take
   * over a minute.
   * Rejects with a `RequestError`: code `invalid` for a malformed change,
   * unsent; the engine's code when refused, such as `conflict` for an
   * outdated undo; `stale` when this device was unpaired meanwhile. A
   * refused key unpairs the device like any other request; other failures
   * leave `error` alone. Absent in older fixtures.
   */
  changeTree?: (change: TreeChange) => Promise<number>;
  /**
   * Loads one page of the session's logged events over HTTP; never changes
   * `events` or the stream's resume cursor. Rejects with a `RequestError`
   * when the request fails or is refused, with code `stale` when this device
   * was unpaired or the log was reloaded meanwhile. A refused key unpairs
   * the device like any other request; other failures leave `error` alone.
   */
  history?: (sessionId: bigint, page: HistoryPage) => Promise<ChatHistory>;
}
