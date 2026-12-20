import type { ChatEvent } from "../connection";
import {
  parseAction,
  parseChannelCommand,
  parseChannelEvent,
  type ChannelMessage,
} from "./text";

/** Outcome of a node action or a channel command: its output, or an engine error code. */
export interface Outcome {
  readonly kind: "result" | "error";
  readonly text: string;
  readonly actorId: bigint;
  /** Answers a channel action (`/say`, `/react`, `/recent`), not a node action. */
  readonly channel: boolean;
}

export interface Decision {
  readonly approve: boolean;
  readonly actorId: bigint;
  /** Closed by the engine because the AI turn that asked has ended. */
  readonly expired: boolean;
}

/** An account the turn moved on to, from an `ai_fallback` event. */
export interface Fallback {
  readonly provider: "codex" | "claude";
  /** The account's ID, as decimal text. */
  readonly account: string;
}

const FALLBACK = /^(codex|claude):([1-9][0-9]{0,18})$/;

/**
 * One AI reply. While `streaming` it shows the turn's `ai_delta` pieces;
 * once `done`, the complete stored text; once `stopped` or `failed`, the
 * pieces that arrived before.
 */
export interface Reply {
  readonly type: "reply";
  readonly key: string;
  /** Cursor of the turn's `ai_started` event, or 0 when not in the log. */
  readonly turn: bigint;
  readonly state: "streaming" | "done" | "stopped" | "failed";
  readonly text: string;
  /** Who stopped the turn, when `stopped`. */
  readonly actorId: bigint;
  /** The engine's fault code, when `failed`; may be empty. */
  readonly code: string;
  /** Accounts the turn moved on to, in order, before any text. */
  readonly fallbacks: readonly Fallback[];
}

export type Item =
  | {
      readonly type: "user" | "note";
      readonly key: string;
      readonly kind: string;
      readonly text: string;
      readonly actorId: bigint;
    }
  | Reply
  | ({ readonly type: "outcome"; readonly key: string } & Outcome)
  | {
      readonly type: "automation";
      readonly key: string;
      readonly kind:
        | "reminder"
        | "check_back"
        | "scheduled"
        | "assignment"
        | "bot_message"
        | "report";
      readonly text: string;
      /** Reveal the trigger when its automatic reply failed. */
      readonly replyFailed: boolean;
    }
  | {
      /** A node action the AI ran without needing approval. */
      readonly type: "tool";
      readonly key: string;
      readonly action: string;
      readonly outcome: Outcome | null;
    }
  | ({ readonly type: "channel"; readonly key: string } & ChannelMessage)
  | {
      readonly type: "approval";
      readonly key: string;
      readonly approvalId: bigint;
      /** The action text exactly as requested. */
      readonly action: string;
      readonly requestedBy: bigint;
      /** Asked for by the AI during a turn, not typed by a device. */
      readonly byBot: boolean;
      readonly decision: Decision | null;
      readonly outcome: Outcome | null;
    };

type Approval = Extract<Item, { type: "approval" }>;

/**
 * Turns the shared event log into the conversation of one session, in log
 * order. Decisions and action outcomes that carry an approval ID are folded
 * into the approval they answer, so each approval shows who asked, who
 * decided, and what came of it. An AI turn becomes one reply at the place it
 * started: its streamed pieces while open, then its complete text.
 */
export function buildTimeline(
  events: readonly ChatEvent[],
  sessionId: bigint,
): readonly Item[] {
  const items: Item[] = [];
  const approvals = new Map<bigint, number>();
  let trigger = -1;
  // An outcome without an approval or tool call answers the session's latest
  // command. Before M6 a device could type `/say` and `/react` itself; such
  // logged commands still word their outcomes for the room. Today they are
  // plain chat, and only the AI's tool calls act on a room.
  let channelCommand = false;
  // The open turn's reply, its overflow parts so far, and its latest tool
  // call still waiting for an outcome; -1 when there is none.
  let reply = -1;
  let parts = "";
  let tool = -1;
  const update = (approvalId: bigint, change: Partial<Approval>): boolean => {
    const index = approvals.get(approvalId);
    const current = index === undefined ? undefined : items[index];
    if (index === undefined || current?.type !== "approval") {
      return false;
    }
    items[index] = { ...current, ...change };
    return true;
  };
  const open = (key: string, turn: bigint): number => {
    items.push({
      type: "reply",
      key,
      turn,
      state: "streaming",
      text: "",
      actorId: 0n,
      code: "",
      fallbacks: [],
    });
    return items.length - 1;
  };
  // Without its `ai_started` (dropped from memory), a turn still shows.
  const streaming = (key: string): Reply => {
    if (reply === -1) {
      reply = open(key, 0n);
    }
    return items[reply] as Reply;
  };
  const end = (key: string, change: Partial<Reply>) => {
    const current = streaming(key);
    items[reply] = { ...current, ...change };
    reply = -1;
    parts = "";
    tool = -1;
  };

  for (const event of events) {
    // "bot" and "session" events are roster bookkeeping, not conversation.
    if (
      event.sessionId !== sessionId ||
      event.kind === "bot" ||
      event.kind === "session"
    ) {
      continue;
    }
    const key = event.cursor.toString();
    const { kind, text, actorId, approvalId } = event;
    switch (kind) {
      case "user":
        channelCommand = parseChannelCommand(text) !== null;
        items.push({ type: kind, key, kind, text, actorId });
        break;
      case "reminder":
      case "check_back":
      case "scheduled":
      case "assignment":
      case "bot_message":
      case "report":
        items.push({ type: "automation", key, kind, text, replyFailed: false });
        break;
      case "ai_started":
        // A wake and its start are committed together. A turn can split
        // into several replies around tool calls before it fails.
        trigger =
          text !== "" && items.at(-1)?.key === text ? items.length - 1 : -1;
        // The engine ends every turn; one left open was cut off.
        if (reply !== -1) {
          end(key, { state: "failed", code: "" });
        }
        reply = open(key, event.cursor);
        break;
      case "ai_delta": {
        const current = streaming(key);
        items[reply] = { ...current, text: current.text + text };
        break;
      }
      case "ai_fallback": {
        const match = FALLBACK.exec(text);
        if (match === null) {
          items.push({ type: "note", key, kind, text, actorId });
          break;
        }
        const current = streaming(key);
        const fallback: Fallback = {
          provider: match[1] === "codex" ? "codex" : "claude",
          account: match[2] ?? "",
        };
        items[reply] = {
          ...current,
          fallbacks: [...current.fallbacks, fallback],
        };
        break;
      }
      case "assistant_part":
        parts += text;
        break;
      case "assistant":
        end(key, { state: "done", text: parts + text });
        break;
      case "ai_cancelled":
        end(key, { state: "stopped", actorId });
        break;
      case "ai_failed":
        if (trigger !== -1) {
          const note = items[trigger];
          if (note?.type === "automation") {
            items[trigger] = { ...note, replyFailed: true };
          }
        }
        end(key, { state: "failed", code: text });
        break;
      case "ai_tool":
        tool = items.length;
        items.push({ type: "tool", key, action: text, outcome: null });
        break;
      case "approval_requested":
        approvals.set(approvalId, items.length);
        items.push({
          type: "approval",
          key,
          approvalId,
          action: text,
          requestedBy: actorId,
          byBot: reply !== -1,
          decision: null,
          outcome: null,
        });
        break;
      case "approval_approved":
      case "approval_denied": {
        const approve = kind === "approval_approved";
        const expired = !approve && text === "expired";
        if (!update(approvalId, { decision: { approve, actorId, expired } })) {
          items.push({ type: "note", key, kind, text, actorId });
        }
        break;
      }
      case "channel": {
        // Malformed channel events stay visible as plain notes.
        const message = parseChannelEvent(text);
        items.push(
          message === null
            ? { type: "note", key, kind, text, actorId }
            : { type: "channel", key, ...message },
        );
        break;
      }
      case "result":
      case "error": {
        const call = approvalId === 0n && tool !== -1 ? items[tool] : undefined;
        if (call?.type === "tool") {
          const channel = parseChannelCommand(call.action) !== null;
          items[tool] = { ...call, outcome: { kind, text, actorId, channel } };
          tool = -1;
          break;
        }
        const index = approvalId === 0n ? undefined : approvals.get(approvalId);
        const approval = index === undefined ? undefined : items[index];
        const channel =
          approval?.type === "approval"
            ? parseChannelCommand(approval.action) !== null
            : channelCommand;
        const outcome = { kind, text, actorId, channel };
        if (approvalId === 0n || !update(approvalId, { outcome })) {
          items.push({ type: "outcome", key, ...outcome });
        }
        break;
      }
      default:
        items.push({ type: "note", key, kind, text, actorId });
    }
  }
  return items;
}

/** The reply of the session's open AI turn, or null when none is open. */
export function openReply(items: readonly Item[]): Reply | null {
  const reply = items.findLast((item) => item.type === "reply");
  return reply?.type === "reply" && reply.state === "streaming" ? reply : null;
}

/** What the session is doing now, for the header and the busy indicator. */
export type Activity = "idle" | "replying" | "waiting" | "running";

export function activityOf(items: readonly Item[]): Activity {
  if (items.some((item) => item.type === "approval" && !item.decision)) {
    return "waiting";
  }
  // Incoming channel messages arrive at any time and never end a turn.
  const last = items.findLast((item) => item.type !== "channel");
  if (
    (last?.type === "approval" &&
      last.decision?.approve === true &&
      !last.outcome) ||
    (last?.type === "tool" && !last.outcome)
  ) {
    return "running";
  }
  if (openReply(items) !== null) {
    return "replying";
  }
  if (last?.type === "user") {
    // Node commands get a result or an error event, never a reply.
    return parseAction(last.text) ? "running" : "replying";
  }
  return "idle";
}
