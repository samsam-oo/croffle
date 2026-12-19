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
  /** Answers `/say` or `/react` rather than a node action. */
  readonly channel: boolean;
}

export interface Decision {
  readonly approve: boolean;
  readonly actorId: bigint;
}

export type Item =
  | {
      readonly type: "user" | "assistant" | "note";
      readonly key: string;
      readonly kind: string;
      readonly text: string;
      readonly actorId: bigint;
    }
  | ({ readonly type: "outcome"; readonly key: string } & Outcome)
  | ({ readonly type: "channel"; readonly key: string } & ChannelMessage)
  | {
      readonly type: "approval";
      readonly key: string;
      readonly approvalId: bigint;
      /** The action text exactly as requested. */
      readonly action: string;
      readonly requestedBy: bigint;
      readonly decision: Decision | null;
      readonly outcome: Outcome | null;
    };

type Approval = Extract<Item, { type: "approval" }>;

/**
 * Turns the shared event log into the conversation of one session, in log
 * order. Decisions and action outcomes that carry an approval ID are folded
 * into the approval they answer, so each approval shows who asked, who
 * decided, and what came of it.
 */
export function buildTimeline(
  events: readonly ChatEvent[],
  sessionId: bigint,
): readonly Item[] {
  const items: Item[] = [];
  const approvals = new Map<bigint, number>();
  // An outcome without an approval answers the session's latest command.
  let channelCommand = false;
  const update = (approvalId: bigint, change: Partial<Approval>): boolean => {
    const index = approvals.get(approvalId);
    const current = index === undefined ? undefined : items[index];
    if (index === undefined || current?.type !== "approval") {
      return false;
    }
    items[index] = { ...current, ...change };
    return true;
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
      case "assistant":
        items.push({ type: kind, key, kind, text, actorId });
        break;
      case "approval_requested":
        approvals.set(approvalId, items.length);
        items.push({
          type: "approval",
          key,
          approvalId,
          action: text,
          requestedBy: actorId,
          decision: null,
          outcome: null,
        });
        break;
      case "approval_approved":
      case "approval_denied":
        if (
          !update(approvalId, {
            decision: { approve: kind === "approval_approved", actorId },
          })
        ) {
          items.push({ type: "note", key, kind, text, actorId });
        }
        break;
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

/** What the session is doing now, for the header and the busy indicator. */
export type Activity = "idle" | "replying" | "waiting" | "running";

export function activityOf(items: readonly Item[]): Activity {
  if (items.some((item) => item.type === "approval" && !item.decision)) {
    return "waiting";
  }
  // Incoming channel messages arrive at any time and never end a turn.
  const last = items.findLast((item) => item.type !== "channel");
  if (last?.type === "user") {
    // Commands get a result or an error event, never a reply.
    return parseAction(last.text) || parseChannelCommand(last.text)
      ? "running"
      : "replying";
  }
  if (
    last?.type === "approval" &&
    last.decision?.approve === true &&
    !last.outcome
  ) {
    return "running";
  }
  return "idle";
}
