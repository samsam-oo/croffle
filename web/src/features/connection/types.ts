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
 * group chat whose `botId` is its lead and `members` every participant,
 * lead included. `activity` is the cursor of its latest event, 0 when none.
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
 * A folder of the explorer, under bot `botId` or, when null, under the
 * group chats; `parentId` null is a top-level folder.
 */
export interface ChatFolder {
  readonly id: number;
  readonly botId: number | null;
  readonly parentId: number | null;
  readonly title: string;
  readonly archived: boolean;
}

/** Every chat and folder of the engine, shared by all devices. */
export interface ChatTree {
  readonly chats: readonly ChatRoom[];
  readonly folders: readonly ChatFolder[];
}

/**
 * One change of the chat tree, in the engine's request fields. A `chat`
 * with empty `members` is a direct chat of `bot_id`; otherwise a group led
 * by `bot_id`. `folder_id` and `parent_id` null mean the top level.
 */
export type TreeChange =
  | {
      readonly op: "chat";
      readonly bot_id: number;
      readonly members: readonly number[];
      readonly title: string;
      readonly folder_id: number | null;
    }
  | {
      readonly op: "folder";
      readonly bot_id: number | null;
      readonly title: string;
      readonly parent_id: number | null;
    }
  | {
      readonly op: "rename";
      readonly kind: "chat" | "folder";
      readonly id: number;
      readonly title: string;
    }
  | {
      readonly op: "move";
      readonly kind: "chat" | "folder";
      readonly id: number;
      readonly folder_id: number | null;
    }
  | { readonly op: "pin"; readonly id: number; readonly pinned: boolean }
  | {
      readonly op: "archive";
      readonly kind: "chat" | "folder";
      readonly id: number;
      readonly archived: boolean;
    };

/** A paired node; `scopes` is the granted bit set, 0 while pending. */
export interface NodeInfo {
  id: number;
  scopes: number;
  online: boolean;
}

/** A paired device or node as listed by the engine, without secrets. */
export interface Device {
  id: number;
  kind: string;
  revoked: boolean;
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
  pair: (input: string) => void;
  disconnect: () => void;
  send: (sessionId: bigint, text: string) => boolean;
  decide: (approvalId: bigint, approve: boolean) => void;
  /**
   * Asks the engine to stop the AI turn that `ai_started` event `turn`
   * opened; resolves to false when the request failed.
   */
  cancel: (sessionId: bigint, turn: bigint) => Promise<boolean>;
  grant: (nodeId: number, scopes: number) => void;
  revoke: (id: number) => void;
  createBot: (name: string) => void;
  refresh: () => void;
}
