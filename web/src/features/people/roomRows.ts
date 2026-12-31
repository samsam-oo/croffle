import { dayStarts } from "../chat/days";
import type { Action, Local, Message } from "./types";

/**
 * What a bot that chose to say nothing replies with, as between engines, where
 * it ends the question (`people::NO_REPLY` in the engine). It never shows.
 */
const NO_REPLY = "(no reply)";

/** Whether `message` stands for no reply. */
export function isSilent({ kind, text, via_bot: viaBot }: Message): boolean {
  return viaBot && kind === "reply" && text === NO_REPLY;
}

/** Each chain has one question. Follow immutable reply links, not the latest offer. */
export function threads(messages: readonly Message[]) {
  const questions = new Map<string, Message>();
  const answered = new Set<string>();
  for (const message of messages) {
    if (message.reply_to !== null) {
      answered.add(message.reply_to);
      const question = questions.get(message.reply_to);
      if (question !== undefined) questions.set(message.id, question);
    } else if (message.target !== null) {
      questions.set(message.id, message);
    }
  }
  return { questions, answered };
}

/** A question, follow-up or decision always stands on its own. */
function sameRun(message: Message, other: Message | undefined) {
  return (
    message.kind === "message" &&
    message.target === null &&
    message.reply_to === null &&
    other?.kind === "message" &&
    other.target === null &&
    other.reply_to === null &&
    other.author === message.author &&
    other.via_bot === message.via_bot &&
    other.author_bot === message.author_bot
  );
}

export type SendAction = Extract<Action, { op: "send" }>;

/** A post of mine shown before the room has it. */
export interface Sent {
  /** Names it in the list, also once it has an ID. */
  readonly key: string;
  readonly action: SendAction;
  /** How many posts the room had: its own comes after them. */
  readonly after: number;
  readonly atMs: number;
}

/** Whether `message` is a post I wrote as `text`, not a reply or my bot's. */
function isMine(message: Message, me: string, text: string) {
  return (
    message.author === me &&
    !message.via_bot &&
    message.kind === "message" &&
    message.reply_to === null &&
    message.text === text
  );
}

/** What the room will hold for `sent`: a post, or a question to each target. */
function provisional({ key, action }: Sent, me: string): Message[] {
  const post = {
    id: key,
    author: me,
    kind: "message" as const,
    target: action.target,
    ...(action.target_bot === undefined
      ? {}
      : { target_bot: action.target_bot }),
    reply_to: null,
    text: action.text,
    via_bot: false,
  };
  return (
    action.targets?.map(({ user, bot_id: bot }, index) => ({
      ...post,
      id: index === 0 ? key : `${key}:${String(index)}`,
      batch: key,
      target: user,
      ...(bot === undefined ? {} : { target_bot: bot }),
    })) ?? [post]
  );
}

/**
 * The room's posts with those `sent` it does not have yet at the end, and
 * when each came, as far as is known, and which it answers. The first post of
 * mine with the same text after it was sent takes its place, and its key, so
 * it shows once and stays the same element.
 */
function withSent(
  { me, room: { messages }, sent_at, quotes }: Local,
  sent: readonly Sent[],
) {
  const keys = new Map<string, string>();
  const shown = [...messages];
  const times = new Map<string, number>();
  sent_at?.forEach((time, index) => {
    const message = messages[index];
    if (message !== undefined && time > 0) times.set(message.id, time);
  });
  const answers = new Map(quotes);
  for (const entry of sent) {
    const post = messages.find(
      (message, index) =>
        index >= entry.after &&
        !keys.has(message.id) &&
        isMine(message, me, entry.action.text),
    );
    if (post === undefined) {
      const { quote } = entry.action;
      for (const own of provisional(entry, me)) {
        shown.push(own);
        times.set(own.id, entry.atMs);
        if (quote !== undefined) answers.set(own.id, quote);
      }
      continue;
    }
    keys.set(post.id, entry.key);
    // An engine that tells no times leaves it the one it was sent at.
    if (!times.has(post.id)) times.set(post.id, entry.atMs);
    // The rest of a question to several is part of the same post.
    if (post.batch !== undefined)
      for (const { id, batch } of messages)
        if (batch === post.batch && id !== post.id) keys.set(id, id);
  }
  return { messages: shown, keys, times, answers };
}

/** One entry of the room's log. */
export interface RoomRow {
  /** Stays the same once a post sent from here is the room's. */
  readonly id: string;
  /**
   * A post, or the questions of one post to several bots. Their IDs still
   * anchor separate replies and Inbox links.
   */
  readonly posts: readonly [Message, ...Message[]];
  /** Opens a run of posts of one author on one day. */
  readonly start: boolean;
  readonly end: boolean;
  /** When it came, in ms; undefined where that is not known. */
  readonly at: number | undefined;
  /** That time where a new day starts with it, whose date shows above it. */
  readonly day: number | undefined;
  /** The post it answers by name; null for one that is gone. */
  readonly quoted: Message | null | undefined;
  /** The question that it asks, answers or follows. */
  readonly question: Message | undefined;
  /** When that came, likewise. */
  readonly askedAt: number | undefined;
  /** That question is right above it. */
  readonly adjacent: boolean;
  /** Which of the posts have an answer or a follow-up. */
  readonly answered: ReadonlySet<string>;
}

/**
 * The rows the posts of a room show as, with those `sent` from here: each by
 * its key among them or its ID.
 */
export function roomRows(
  local: Local,
  sent: readonly Sent[],
): readonly RoomRow[] {
  const { messages: all, keys, times, answers } = withSent(local, sent);
  const { questions, answered } = threads(all);
  const messages = all.filter((message) => !isSilent(message));
  // A room is always there from its start.
  const days = dayStarts(
    messages.map(({ id }) => ({ key: id, time: times.get(id) })),
    true,
  );
  const byId = new Map(
    answers.size === 0 ? [] : messages.map((message) => [message.id, message]),
  );
  const rows: RoomRow[] = [];
  for (let index = 0; index < messages.length; index++) {
    const message = messages[index];
    if (message === undefined) break;
    const before = messages[index - 1];
    const posts: [Message, ...Message[]] = [message];
    // A batch is appended atomically: only its consecutive questions are one.
    while (message.batch !== undefined) {
      const next = messages[index + 1];
      if (next?.batch !== message.batch) break;
      posts.push(next);
      index++;
    }
    const question = questions.get(message.id);
    const quote = answers.get(message.id);
    const day = days.get(message.id);
    const after = messages[index + 1];
    rows.push({
      id: keys.get(message.id) ?? message.id,
      posts,
      start: day !== undefined || !sameRun(message, before),
      end:
        after === undefined || days.has(after.id) || !sameRun(message, after),
      at: times.get(message.id),
      day,
      quoted: quote === undefined ? undefined : (byId.get(quote) ?? null),
      question,
      askedAt: question && times.get(question.id),
      adjacent: question !== undefined && question === before,
      answered,
    });
  }
  return rows;
}
