import { t } from "../../i18n";
import type { Bot, ChatEvent, ChatRoom, Engine } from "../connection";
import { replyTail } from "../connection/replyTail";
import { Kept, sameElements } from "../chat/kept";
import { startWithChatTitles } from "../chat/chatReferences";
import {
  oneToOne,
  participantsOf,
  readersOf,
  shownMentions,
  unmentioned,
  type Participant,
} from "../chat/mention";
import {
  actionLabels,
  channelLabels,
  attachmentsLabel,
  parseAction,
  parseChannelCommand,
  reveal,
} from "../chat/text";
import {
  activityOf,
  openReplies,
  Timeline,
  type Activity,
  type Item,
} from "../chat/timeline";
import { postPreview, type SharedThread } from "../people/threads";
import type { Mood } from "../bots/mood";
import { moodsIn } from "../chat/moods";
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
  /**
   * What the log says of each of its bots, by ID; see `moodsIn`. The same map
   * while it reads the same, whatever else here changes.
   */
  readonly moods: ReadonlyMap<number, Mood>;
  /** One line about the chat's latest message, or null before there is one. */
  readonly preview: string | null;
  /**
   * When the previewed message was logged, a finished reply when it ended, in
   * Unix milliseconds; 0 unknown.
   */
  readonly createdAtMs: number;
}

export type Latest = Pick<ChatSummary, "preview" | "createdAtMs">;

const NOTHING: Latest = { preview: null, createdAtMs: 0 };
const NO_EVENTS: readonly ChatEvent[] = [];

/** At most `units` of the start of `text`, without cutting a surrogate pair. */
function startOf(text: string, units: number): string {
  const head = text.slice(0, units);
  const last = head.charCodeAt(head.length - 1);
  return last >= 0xd800 && last <= 0xdbff ? head.slice(0, -1) : head;
}

/**
 * The start of `text` on one line. Hidden characters are spelled out as in
 * the chat, such as `U+200B`, never cut in the middle; U+FEFF is one of them,
 * though `\s` matches it.
 */
export function oneLine(text: string): string {
  const head = startOf(text.replace(/^[^\S\uFEFF]+/u, ""), PREVIEW_UNITS);
  let line = "";
  for (const segment of reveal(head.replace(/[^\S\uFEFF]+/gu, " "))) {
    const left = PREVIEW_UNITS - line.length;
    if (segment.hidden && segment.code.length > left) {
      break;
    }
    line += segment.hidden ? segment.code : startOf(segment.text, left);
  }
  return line.trimEnd();
}

/** A node command's verb, whatever follows it. */
const COMMAND = /(?:^|\s)\/(run|read|write|computer)(?:@[0-9]+)?(?=\s|$)/u;

const verbLabels: Readonly<Record<string, string>> = actionLabels;

/**
 * The start of a reply without the marks of its Markdown, which a row shows
 * no other way. What stands in code is kept as it is.
 */
export function plainPreview(text: string): string {
  return startWithChatTitles(startOf(text.trimStart(), 4 * PREVIEW_UNITS))
    .replace(/^[^\S\n]*(?:`{3}|~{3}).*$/gmu, "")
    .replace(/^[ \t|:]*-{3,}[ \t|:-]*$/gmu, "")
    .replace(
      /^[^\S\n]*(?:(?:#{1,6}|[-*+](?: \[[ xX]\])?)[^\S\n]+|>[^\S\n]*|\|[^\S\n]*)+/gmu,
      "",
    )
    .replace(/[^\S\n]*\|[^\S\n]*$/gmu, "")
    .replace(
      /(`+)([^`]+)\1|[^`]+|`+/gu,
      (part: string, _ticks, code?: string) => code ?? withoutMarks(part),
    );
}

/** `text`, outside code, without the marks of links and emphasis. */
function withoutMarks(text: string): string {
  if (text.startsWith("`")) return "";
  return text
    .replace(/!?\[([^\]]*)\]\([^)]*\)/gu, "$1")
    .replace(/(?:\*\*|~~)(?=\S)|(?<=\S)(?:\*\*|~~)/gu, "")
    .replace(/(?<![\w*])([*_]{1,2})(?=\S)([^*_\n]+)(?<=\S)\1(?![\w*])/gu, "$2");
}

/**
 * Labels a command instead of quoting it, so file contents or arguments
 * typed for a node never show in the explorer. A command is read after the
 * leading mentions of `readers`. Where the whole command cannot be read, its
 * verb is enough: in a `partial` text, which may end before what makes it a
 * command, and, where a leading `@` is a `mention`, after one that names no
 * participant any more, such as a bot renamed since.
 */
function commandLabel(
  text: string,
  readers: readonly Participant[] | undefined,
  mention: boolean,
  partial: boolean,
): string | null {
  const body = unmentioned(text, readers).trimStart();
  const action = parseAction(body);
  if (action !== null) {
    return actionLabels[action.verb];
  }
  const command = parseChannelCommand(body);
  if (command !== null) {
    return channelLabels[command.verb];
  }
  const unread = mention && body.startsWith("@");
  if (!partial && !unread) {
    return null;
  }
  const match = COMMAND.exec(body);
  return match !== null && (unread || match.index === 0)
    ? (verbLabels[match[1] ?? ""] ?? null)
    : null;
}

/** What the avatar of a chat's row shows, as `ChatAvatar` takes it. */
export interface RowFaces {
  /** Of a bot that `moods` says nothing of. */
  readonly mood: Mood;
  readonly moods: ReadonlyMap<number, Mood>;
  /** The bots whose picture moves. */
  readonly alive: ReadonlySet<number>;
}

export const NO_MOODS: ReadonlyMap<number, Mood> = new Map();
const NO_BOTS: ReadonlySet<number> = new Set();
const RESTING: RowFaces = { mood: "idle", moods: NO_MOODS, alive: NO_BOTS };
const OFFLINE: RowFaces = { ...RESTING, mood: "offline" };

/**
 * Each bot of a chat by its own mood. Only one at work moves, and for a moment
 * one that just finished (`settled`). What waits for a person can wait for
 * days, so it holds still, as does how a reply failed or was stopped.
 */
export function rowFaces(
  /** What the log says of them; see `moodsIn`. */
  log: ReadonlyMap<number, Mood>,
  /** The bots with an open question, which the log may no longer show. */
  asking: ReadonlySet<number> | undefined,
  settled: ReadonlySet<number>,
  offline: boolean,
): RowFaces {
  if (offline) {
    return OFFLINE;
  }
  if (log.size === 0 && asking === undefined) {
    return RESTING;
  }
  const moods = new Map(log);
  // As the state beside it, which names the approval first.
  for (const id of asking ?? NO_BOTS) {
    if (moods.get(id) !== "waiting") {
      moods.set(id, "asking");
    }
  }
  const alive = new Set<number>();
  for (const [id, mood] of moods) {
    if (
      mood === "thinking" ||
      mood === "working" ||
      (mood === "done" && settled.has(id))
    ) {
      alive.add(id);
    } else if (mood === "done") {
      moods.delete(id);
    }
  }
  return { mood: "idle", moods, alive };
}

function stateOf(items: readonly Item[]): ChatState {
  const activity = activityOf(items);
  if (activity !== "idle") {
    return busyStates[activity];
  }
  // A notice from another chat or the end of a background command changes
  // nothing about how this one stands.
  const last = items.findLast(
    (item) =>
      item.type !== "notice" && item.type !== "job" && item.type !== "picture",
  );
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
    if (
      item?.type === "user" ||
      item?.type === "automation" ||
      ((item?.type === "notice" || item?.type === "job") && item.woke)
    ) {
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

/** Who can speak in one chat. */
interface Speakers {
  readonly who: Pick<Engine, "deviceId">;
  /** The chat's bots and its possible guests; see `participantsOf`. */
  readonly participants: readonly Participant[];
  /** `t` in the language of the summaries. */
  readonly say: typeof t;
}

/**
 * A device's message to `botId` on one line, led by who sent it, or what it
 * has `attached` where it has no words, or null when nothing of it shows; a
 * mention by ID shows the bot's name. `partial` when `text` may be only the
 * start of the message.
 */
function messageLine(
  text: string,
  attached: string,
  actorId: bigint,
  botId: bigint,
  { who, participants, say }: Speakers,
  partial: boolean,
): string | null {
  const readers = readersOf(text, botId, participants);
  // In a one-to-one chat only what went to a guest surely starts with one.
  const mention =
    !oneToOne(participants) || participants[0]?.id !== Number(botId);
  // The recorded respondent governs commands, not which references have names.
  const words =
    commandLabel(text, readers, mention, partial) ??
    oneLine(startWithChatTitles(shownMentions(text, participants)));
  const line = words === "" ? attached : words;
  if (line === "") {
    return null;
  }
  return say(
    actorId === who.deviceId
      ? "roster.preview.you"
      : "roster.preview.otherDevice",
    { text: line },
  );
}

/**
 * A bot's words, or the `images` it sent without any, on one line, led by
 * its name in a group or as a guest; null without either.
 */
function replyLine(
  text: string,
  images: number,
  botId: bigint,
  { participants, say }: Speakers,
): string | null {
  const words = oneLine(plainPreview(text));
  const line = words === "" ? attachmentsLabel(images, 0, say) : words;
  if (line === "") {
    return null;
  }
  const by = participants.find(({ id }) => id === Number(botId));
  // One that is gone has no name.
  return by === undefined || by.part === "own" || by.name === ""
    ? line
    : `${oneLine(by.label)}: ${line}`;
}

/** When the entry `key` was logged: the time of the event it is named by. */
function timeOf(events: readonly ChatEvent[], key: string): number {
  const cursor = BigInt(key);
  return Number(
    events.findLast((event) => event.cursor === cursor)?.createdAtMs ?? 0n,
  );
}

/** What the engine's chat list tells of a chat's latest message. */
function listed(message: ChatRoom["lastMessage"], speakers: Speakers): Latest {
  if (message === undefined) {
    return NOTHING;
  }
  const images = message.imageCount ?? 0;
  const preview =
    message.kind === "user"
      ? messageLine(
          message.text,
          attachmentsLabel(images, message.fileCount ?? 0, speakers.say),
          message.actorId,
          message.botId,
          speakers,
          true,
        )
      : replyLine(message.text, images, message.botId, speakers);
  return preview === null
    ? NOTHING
    : { preview, createdAtMs: Number(message.createdAtMs) };
}

/**
 * The reply that finished last in `events`, one chat's log, or null when none
 * with words did after cursor `after`. As in the engine's list, only the last
 * of the messages it shows as is previewed, dated by its `assistant` event.
 * Where the log may begin inside the reply, the engine's `message` for that
 * same event knows it.
 */
function finishedReply(
  events: readonly ChatEvent[],
  after: bigint,
  message: ChatRoom["lastMessage"],
  speakers: Speakers,
): Latest | null {
  for (let index = events.length - 1; index >= 0; index -= 1) {
    const event = events[index];
    if (event === undefined || event.cursor <= after) {
      break;
    }
    if (event.kind !== "assistant") {
      continue;
    }
    const { text, whole } = replyTail(events, index, event);
    if (!whole && message?.cursor === event.cursor) {
      return listed(message, speakers);
    }
    const preview = replyLine(text, 0, event.botId, speakers);
    if (preview !== null) {
      return { preview, createdAtMs: Number(event.createdAtMs) };
    }
  }
  return null;
}

/**
 * The latest chat message or reply of a chat, from its `events` and the
 * `items` they make, or null without one; the state tells what the chat's bot
 * is doing. Tool calls, approvals, outcomes, and notes are not previewed.
 *
 * Finished replies count from when they ended, so one that ended after the
 * latest user message or after a reply begun later comes first. A reply still
 * being written, stopped, or failed keeps its place in the timeline.
 */
function latestOf(
  events: readonly ChatEvent[],
  items: readonly Item[],
  message: ChatRoom["lastMessage"],
  speakers: Speakers,
): Latest | null {
  const open = openReplies(items);
  for (let index = items.length - 1; index >= 0; index -= 1) {
    const item = items[index];
    switch (item?.type) {
      case "import_user":
      case "import_assistant":
        // The live tail may start inside the import. Prefer the tree's
        // complete message head over a suffix from the same event.
        if (message?.cursor === BigInt(item.key)) {
          return listed(message, speakers);
        }
        return {
          preview:
            item.type === "import_user"
              ? messageLine(
                  item.text,
                  attachmentsLabel(item.images, 0, speakers.say),
                  item.actorId,
                  item.botId,
                  speakers,
                  false,
                )
              : replyLine(item.text, item.images, item.botId, speakers),
          createdAtMs: item.createdAtMs,
        };
      case "user": {
        const preview = messageLine(
          item.text,
          attachmentsLabel(item.images, item.files, speakers.say),
          item.actorId,
          item.botId,
          speakers,
          false,
        );
        if (preview !== null) {
          return (
            finishedReply(events, BigInt(item.key), message, speakers) ?? {
              preview,
              createdAtMs: timeOf(events, item.key),
            }
          );
        }
        break;
      }
      case "images":
        return (
          finishedReply(events, BigInt(item.key), message, speakers) ?? {
            preview: replyLine(item.text, item.images, item.botId, speakers),
            createdAtMs: timeOf(events, item.key),
          }
        );
      case "reply": {
        // Words before a tool call are `done` while their turn still runs.
        const finished =
          item.state === "done" &&
          !open.some(
            ({ botId, turn }) => botId === item.botId && turn === item.turn,
          );
        if (finished) {
          const latest =
            item.text.trim() === ""
              ? null
              : finishedReply(events, 0n, message, speakers);
          if (latest !== null) return latest;
          break;
        }
        const preview =
          item.state === "failed"
            ? speakers.say("roster.preview.failed")
            : (replyLine(item.text, 0, item.botId, speakers) ??
              (item.state === "stopped"
                ? speakers.say("roster.preview.stopped")
                : null));
        if (preview !== null) {
          return { preview, createdAtMs: timeOf(events, item.key) };
        }
        break;
      }
      default:
        break;
    }
  }
  return null;
}

/** All that the summary of one chat is made from. */
interface Source {
  readonly events: readonly ChatEvent[];
  readonly botId: number;
  readonly members: readonly number[];
  readonly lastMessage: ChatRoom["lastMessage"];
  /** The ID of a chat with friends, and who is in it. */
  readonly room: string | undefined;
  readonly thread: SharedThread | undefined;
  readonly bots: readonly Bot[];
  readonly deviceId: bigint;
  /** Another function in another language. */
  readonly say: typeof t;
}

function sameSource(a: Source, b: Source): boolean {
  return (
    a.botId === b.botId &&
    a.members === b.members &&
    a.lastMessage === b.lastMessage &&
    a.room === b.room &&
    a.thread === b.thread &&
    a.bots === b.bots &&
    a.deviceId === b.deviceId &&
    a.say === b.say &&
    sameElements(a.events, b.events)
  );
}

/** What stays with a chat from one of its summaries to the next. */
interface Memory {
  readonly timeline: Timeline;
  readonly moods: Kept<ReadonlyMap<number, Mood>>;
  readonly kept: Kept<ChatSummary>;
}

interface Made extends Memory {
  readonly source: Source;
  readonly summary: ChatSummary;
}

/**
 * The summaries last made. An event makes only its own chat's again, and
 * while none reads otherwise, as when a long reply goes on past its preview,
 * all of them stay the same map.
 */
export class Summaries {
  #made: ReadonlyMap<number, Made> = new Map();
  #shown: ReadonlyMap<number, ChatSummary> = new Map();

  of(
    sources: ReadonlyMap<number, Source>,
    make: (id: number, source: Source, memory: Memory) => ChatSummary,
  ): ReadonlyMap<number, ChatSummary> {
    const made = new Map<number, Made>();
    const shown = new Map<number, ChatSummary>();
    let changed = sources.size !== this.#shown.size;
    for (const [id, source] of sources) {
      const last = this.#made.get(id);
      let next = last;
      if (next === undefined || !sameSource(next.source, source)) {
        const { timeline, moods, kept }: Memory = last ?? {
          timeline: new Timeline(),
          moods: new Kept(),
          kept: new Kept(),
        };
        const summary = kept.of(make(id, source, { timeline, moods, kept }));
        next = { source, timeline, moods, summary, kept };
      }
      made.set(id, next);
      shown.set(id, next.summary);
      changed ||= next.summary !== last?.summary;
    }
    this.#made = made;
    if (changed) {
      this.#shown = shown;
    }
    return this.#shown;
  }
}

/**
 * Summaries of every chat, keyed by chat (session) ID, from one pass over
 * the shared log: events are grouped by session first, so each chat's
 * timeline, state, and preview come from its own events only, never from
 * another chat of the same bot. A chat whose messages are not in the log
 * previews the one the engine lists with it. With the `last` summaries, only
 * those whose chat changed are made again. What keeps them gives its own
 * `say`, from `useT`. A chat with friends has its latest post from the list
 * alone, and in `threads` who wrote it.
 */
export function summarize(
  events: readonly ChatEvent[],
  chats: readonly ChatRoom[],
  bots: readonly Bot[],
  who: Pick<Engine, "deviceId">,
  last = new Summaries(),
  say = t,
  threads: readonly SharedThread[] = [],
): ReadonlyMap<number, ChatSummary> {
  const byRoom = new Map(threads.map((thread) => [thread.id, thread]));
  const sessions = new Map<bigint, ChatEvent[]>();
  for (const { id, room } of chats) {
    if (room === undefined) sessions.set(BigInt(id), []);
  }
  for (const event of events) {
    sessions.get(event.sessionId)?.push(event);
  }
  const { deviceId } = who;
  const sources = new Map(
    chats.map(({ id, botId, members, lastMessage, room }) => [
      id,
      {
        events: sessions.get(BigInt(id)) ?? NO_EVENTS,
        botId,
        members,
        lastMessage,
        room,
        thread: room === undefined ? undefined : byRoom.get(room),
        bots,
        deviceId,
        say,
      },
    ]),
  );
  return last.of(
    sources,
    (
      id,
      { events: own, botId, members, lastMessage, room, thread },
      { timeline, moods },
    ) => {
      if (room !== undefined) {
        return {
          state: thread?.pending === true ? "asking" : "idle",
          moods: NO_MOODS,
          preview:
            lastMessage === undefined
              ? null
              : postPreview(thread, lastMessage, say),
          createdAtMs: Number(lastMessage?.createdAtMs ?? 0n),
        };
      }
      const participants = participantsOf(botId, members, bots, say);
      const items = timeline.of(own, BigInt(id), participants);
      const speakers: Speakers = { who, participants, say };
      const { preview, createdAtMs } =
        latestOf(own, items, lastMessage, speakers) ??
        listed(lastMessage, speakers);
      return {
        state: stateOf(items),
        moods: moods.of(moodsIn(items, own, members.length > 0 ? null : botId)),
        preview,
        createdAtMs,
      };
    },
  );
}
