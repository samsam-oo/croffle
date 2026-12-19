import type { ChatEvent } from "../connection";
import { parseAction } from "./text";

/** Outcome of a node action: its output, or an engine error code. */
export interface Outcome {
  readonly kind: "result" | "error";
  readonly text: string;
  readonly actorId: bigint;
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
      case "result":
      case "error":
        if (
          approvalId === 0n ||
          !update(approvalId, { outcome: { kind, text, actorId } })
        ) {
          items.push({ type: "outcome", key, kind, text, actorId });
        }
        break;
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
  const last = items.at(-1);
  if (last?.type === "user") {
    return parseAction(last.text) ? "running" : "replying";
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
