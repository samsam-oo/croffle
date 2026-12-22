import type { Bot, ChatEvent, ChatRoom, Engine } from "../connection";
import { actorName } from "../chat/actors";
import {
  participantsOf,
  shownMentions,
  unmentioned,
  type Participant,
} from "../chat/mention";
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
import { botLabels } from "../labels";
import type { ChatState } from "./explorer";

/** Longest preview kept, in UTF-16 code units; the row truncates it visually. */
const PREVIEW_UNITS = 120;

const busyStates: Readonly<Record<Exclude<Activity, "idle">, ChatState>> = {
  replying: "thinking",
  running: "working",
  waiting: "waiting",
};

/** What the explorer tells about one chat besides its title. */
export interface ChatSummary {
  readonly state: ChatState;
  /** One line about the chat's latest message, or null before there is one. */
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
 * typed for a node never show in the explorer.
 */
function commandLabel(text: string): string | null {
  const action = parseAction(text);
  if (action !== null) {
    return actionLabels[action.verb];
  }
  const command = parseChannelCommand(text);
  return command === null ? null : channelLabels[command.verb];
}

function stateOf(items: readonly Item[]): ChatState {
  const activity = activityOf(items);
  if (activity !== "idle") {
    return busyStates[activity];
  }
  const last = items.at(-1);
  const outcome =
    last?.type === "outcome"
      ? last
      : last?.type === "tool" || last?.type === "approval"
        ? last.outcome
        : null;
  // Members addressed together answer at once: any of their replies to the
  // latest message failing blocks the chat, whichever ended last.
  for (let index = items.length - 1; index >= 0; index -= 1) {
    const item = items[index];
    if (item?.type === "user" || item?.type === "automation") {
      break;
    }
    if (item?.type === "reply" && item.state === "failed") {
      return "blocked";
    }
  }
  if (outcome === null) {
    return "idle";
  }
  return outcome.kind === "error" ? "blocked" : "done";
}

/**
 * The latest chat message or reply of one chat; the state tells what its
 * bot is doing. Tool calls, approvals, outcomes, and notes are not
 * previewed. A group's replies are led by `names` of the bot that spoke;
 * null for a direct chat. A group's commands are read after the leading
 * mentions of its `participants`, so a message to several members never
 * quotes a command's arguments either; a mention by ID shows the bot's name.
 */
function previewOf(
  items: readonly Item[],
  who: Pick<Engine, "deviceId">,
  names: ReadonlyMap<number, string> | null,
  participants: readonly Participant[] | undefined,
): string | null {
  for (let index = items.length - 1; index >= 0; index -= 1) {
    const item = items[index];
    switch (item?.type) {
      case "user": {
        const text =
          commandLabel(unmentioned(item.text, participants)) ??
          oneLine(shownMentions(item.text, participants));
        if (text !== "") {
          const actor = actorName(item.actorId, who);
          return `${actor.charAt(0).toLocaleUpperCase()}${actor.slice(1)}: ${text}`;
        }
        break;
      }
      case "reply": {
        const text = oneLine(item.text);
        if (item.state === "failed") return "Reply failed";
        if (text !== "") {
          const name = names?.get(Number(item.botId));
          return name === undefined ? text : `${name}: ${text}`;
        }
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
 * Summaries of every chat, keyed by chat (session) ID, from one pass over
 * the shared log: events are grouped by session first, so each chat's
 * timeline, state, and preview come from its own events only, never from
 * another chat of the same bot.
 */
export function summarize(
  events: readonly ChatEvent[],
  chats: readonly ChatRoom[],
  bots: readonly Bot[],
  who: Pick<Engine, "deviceId">,
): ReadonlyMap<number, ChatSummary> {
  const sessions = new Map<bigint, ChatEvent[]>();
  for (const chat of chats) {
    sessions.set(BigInt(chat.id), []);
  }
  for (const event of events) {
    sessions.get(event.sessionId)?.push(event);
  }
  const names = botLabels(bots);
  return new Map(
    chats.map((chat) => {
      const sessionId = BigInt(chat.id);
      const participants = participantsOf(chat.botId, chat.members, bots);
      const items = buildTimeline(
        sessions.get(sessionId) ?? [],
        sessionId,
        participants,
      );
      return [
        chat.id,
        {
          state: stateOf(items),
          // In a group several bots answer; a reply names the one that spoke.
          preview: previewOf(
            items,
            who,
            participants === undefined ? null : names,
            participants,
          ),
        },
      ];
    }),
  );
}
