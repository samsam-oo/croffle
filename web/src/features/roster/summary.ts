import type { Bot, ChatEvent, Engine } from "../connection";
import { actorName } from "../chat/actors";
import {
  actionLabels,
  channelLabels,
  parseAction,
  parseChannelCommand,
} from "../chat/text";
import {
  activityOf,
  buildTimeline,
  type Activity,
  type Item,
} from "../chat/timeline";

/** Longest preview kept, in UTF-16 code units; the row truncates it visually. */
const PREVIEW_UNITS = 120;

/**
 * A bot's state for the roster dot: what it is doing now, or else whether
 * its last turn failed or its last node action completed.
 */
export type BotState =
  "idle" | "thinking" | "working" | "waiting" | "blocked" | "done";

const busyStates: Readonly<Record<Exclude<Activity, "idle">, BotState>> = {
  replying: "thinking",
  running: "working",
  waiting: "waiting",
};

/** What the roster shows about a bot's session besides its name. */
export interface BotSummary {
  readonly state: BotState;
  /** One line about the latest message, or null before there is one. */
  readonly preview: string | null;
}

/** The start of `text` on one line, without cutting a surrogate pair. */
function oneLine(text: string): string {
  let head = text.trimStart().slice(0, PREVIEW_UNITS);
  const last = head.charCodeAt(head.length - 1);
  if (last >= 0xd800 && last <= 0xdbff) {
    head = head.slice(0, -1);
  }
  return head.replace(/\s+/gu, " ").trimEnd();
}

/**
 * Labels a command instead of quoting it, so file contents or arguments
 * typed for a node never show in the roster.
 */
function commandLabel(text: string): string | null {
  const action = parseAction(text);
  if (action !== null) {
    return actionLabels[action.verb];
  }
  const command = parseChannelCommand(text);
  return command === null ? null : channelLabels[command.verb];
}

function stateOf(items: readonly Item[]): BotState {
  const activity = activityOf(items);
  if (activity !== "idle") {
    return busyStates[activity];
  }
  // The same last item activityOf looks at: channel messages never end a turn.
  const last = items.findLast((item) => item.type !== "channel");
  const outcome =
    last?.type === "outcome"
      ? last
      : last?.type === "tool" || last?.type === "approval"
        ? last.outcome
        : null;
  if (last?.type === "reply" && last.state === "failed") {
    return "blocked";
  }
  if (outcome === null) {
    return "idle";
  }
  return outcome.kind === "error" ? "blocked" : "done";
}

/**
 * The latest chat message or reply; the state tells what the bot is
 * doing. Tool calls, approvals, outcomes, notes, and incoming channel
 * messages are not previewed.
 */
function previewOf(
  items: readonly Item[],
  who: Pick<Engine, "deviceId" | "devices">,
): string | null {
  for (let index = items.length - 1; index >= 0; index -= 1) {
    const item = items[index];
    switch (item?.type) {
      case "user": {
        const text = commandLabel(item.text) ?? oneLine(item.text);
        if (text !== "") {
          const actor = actorName(item.actorId, who);
          return `${actor.charAt(0).toLocaleUpperCase()}${actor.slice(1)}: ${text}`;
        }
        break;
      }
      case "reply": {
        const text = oneLine(item.text);
        if (item.state === "failed") return "Reply failed";
        if (text !== "") return text;
        if (item.state === "stopped") return "Reply stopped";
        break;
      }
      default:
        break;
    }
  }
  return null;
}

/**
 * Summaries of every bot's session, keyed by bot ID, from one pass over the
 * shared log: events are grouped by session first, so each session's
 * timeline is built from its own events only.
 */
export function summarize(
  events: readonly ChatEvent[],
  bots: readonly Bot[],
  who: Pick<Engine, "deviceId" | "devices">,
): ReadonlyMap<number, BotSummary> {
  const sessions = new Map<bigint, ChatEvent[]>();
  for (const bot of bots) {
    sessions.set(bot.sessionId, []);
  }
  for (const event of events) {
    sessions.get(event.sessionId)?.push(event);
  }
  return new Map(
    bots.map((bot) => {
      const items = buildTimeline(
        sessions.get(bot.sessionId) ?? [],
        bot.sessionId,
      );
      return [
        bot.id,
        { state: stateOf(items), preview: previewOf(items, who) },
      ];
    }),
  );
}
