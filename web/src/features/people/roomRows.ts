import type { Action, Message } from "./types";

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
 * The room's posts with those `sent` it does not have yet at the end. The
 * first post of mine with the same text after it was sent takes its place,
 * and its key, so it shows once and stays the same element.
 */
export function withSent(
  messages: readonly Message[],
  sent: readonly Sent[],
  me: string,
) {
  const keys = new Map<string, string>();
  const shown = [...messages];
  for (const entry of sent) {
    const post = messages.find(
      (message, index) =>
        index >= entry.after &&
        !keys.has(message.id) &&
        isMine(message, me, entry.action.text),
    );
    if (post === undefined) {
      shown.push(...provisional(entry, me));
      continue;
    }
    keys.set(post.id, entry.key);
    // The rest of a question to several is part of the same post.
    if (post.batch !== undefined)
      for (const { id, batch } of messages)
        if (batch === post.batch && id !== post.id) keys.set(id, id);
  }
  return { messages: shown, keys };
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
  /** Opens a run of posts of one author. */
  readonly start: boolean;
  readonly end: boolean;
  /** The question that it asks, answers or follows. */
  readonly question: Message | undefined;
  /** That question is right above it. */
  readonly adjacent: boolean;
  /** Which of the posts have an answer or a follow-up. */
  readonly answered: ReadonlySet<string>;
}

/** The rows `messages` show as, each by its key among `keys` or its ID. */
export function roomRows({
  messages,
  keys,
}: ReturnType<typeof withSent>): readonly RoomRow[] {
  const { questions, answered } = threads(messages);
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
    rows.push({
      id: keys.get(message.id) ?? message.id,
      posts,
      start: !sameRun(message, before),
      end: !sameRun(message, messages[index + 1]),
      question,
      adjacent: question !== undefined && question === before,
      answered,
    });
  }
  return rows;
}
