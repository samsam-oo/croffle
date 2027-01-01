import { dayStarts } from "../chat/days";
import { NO_REPLY, type Attachments } from "../connection";
import type { LiveAnswer } from "./live";
import { isMine, newName, rosterBot } from "./roomLog";
import type { Action, Local, Member, Message, PendingPost } from "./types";

/** The posts known by their ID, though they do not show; null for one gone. */
export type KnownPosts = ReadonlyMap<string, Message | null>;

const NONE_KNOWN: KnownPosts = new Map();

/** The question that the post `id`, not loaded here, is or follows. */
function knownQuestion(known: KnownPosts, id: string): Message | undefined {
  const seen = new Set<string>();
  for (let at = id; !seen.has(at);) {
    seen.add(at);
    const post = known.get(at);
    if (post === undefined || post === null) return undefined;
    if (post.reply_to === null) {
      return post.target === null ? undefined : post;
    }
    at = post.reply_to;
  }
  return undefined;
}

/** Whether `message` stands for no reply. */
export function isSilent({ kind, text, via_bot: viaBot }: Message): boolean {
  return viaBot && kind === "reply" && text === NO_REPLY;
}

/** Each chain has one question. Follow immutable reply links, not the latest offer. */
export function threads(
  messages: readonly Message[],
  known: KnownPosts = NONE_KNOWN,
) {
  const questions = new Map<string, Message>();
  const answered = new Set<string>();
  for (const message of messages) {
    if (message.reply_to !== null) {
      answered.add(message.reply_to);
      const question =
        questions.get(message.reply_to) ??
        knownQuestion(known, message.reply_to);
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
  /** What stands in for the cursor of its event. */
  readonly id?: bigint;
  /** This page's own copies of its images and files. */
  readonly uploaded?: Attachments;
  /** Names it in the list, also once it has an ID. */
  readonly key: string;
  readonly action: SendAction;
  /** How many posts the room had: its own comes after them. */
  readonly after: number;
  /** 0 when unknown. */
  readonly atMs: number;
  /** What waits for the server that orders the room. */
  readonly pending?: PendingPost;
  /** The ID it has in the room, which the posts loaded here may lack. */
  readonly post?: string;
}

/** What the room will hold for `sent`: a post, or a question to each target. */
function provisional(
  { key, action, id, uploaded, pending }: Sent,
  me: string,
): Message[] {
  const attached =
    uploaded === undefined
      ? pending?.attached
      : {
          images: uploaded.images.length,
          files: uploaded.files.map(({ name, type, data }) => ({
            name,
            type,
            bytes: data.size,
            truncated: false,
          })),
        };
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
    ...(id === undefined ? {} : { cursor: id }),
    ...(attached === undefined ? {} : { attached }),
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
    const post = messages.find((message, index) =>
      entry.post === undefined
        ? (message.seq ?? index + 1) > entry.after &&
          !keys.has(message.id) &&
          isMine(message, me, entry.action)
        : message.id === entry.post,
    );
    if (post === undefined && entry.post !== undefined) continue;
    if (post === undefined) {
      const { quote } = entry.action;
      for (const own of provisional(entry, me)) {
        shown.push(own);
        if (entry.atMs > 0) times.set(own.id, entry.atMs);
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
  readonly quoted: Message | "loading" | null | undefined;
  /** The question that it asks, answers or follows. */
  readonly question: Message | undefined;
  /**
   * That question is the message right above it, or nobody knows yet, as what
   * is there is not loaded.
   */
  readonly adjacent: boolean;
  /**
   * What the chat still waits for after it: those of the posts without an
   * answer or a follow-up, or what the asker said to it, which does not show.
   */
  readonly waits: readonly Message[];
  /** The answer a bot is writing, before there is a post of it. */
  readonly live?: LiveAnswer;
}

/** What else happened in the room, on a line of its own. */
export interface RoomLine {
  readonly id: string;
  readonly line:
    | {
        readonly kind: "joined" | "left";
        /** The user here is not among them, but on a line apart. */
        readonly members: readonly Member[];
      }
    | {
        readonly kind: "renamed";
        readonly author: string;
        readonly name: string;
        readonly seq: number;
      };
  readonly day: number | undefined;
}

export type LogRow = RoomRow | RoomLine;

export function isLine(row: LogRow | undefined): row is RoomLine {
  return row !== undefined && "line" in row;
}

/**
 * What the asker said to an offer is for the servers alone, and a change of a
 * post shows with the post.
 */
function isHidden({ seq, kind }: Message): boolean {
  return (
    kind === "change" ||
    (seq !== undefined && (kind === "confirm" || kind === "cancel"))
  );
}

/** The one answer to `question`, before and after there is a post of it. */
function answerId(question: string): string {
  return `answer:${question}`;
}

/** Who joined and left, by the number of the entry it happened after. */
function changesOf({ me, room: { id, members } }: Local) {
  const changes = new Map<number, RoomLine[]>();
  const add = (kind: "joined" | "left", after: number, member: Member) => {
    const mine = member.id === me;
    const lines = changes.get(after) ?? [];
    changes.set(after, lines);
    const at = lines.findIndex(
      ({ line }) =>
        !mine && line.kind === kind && line.members.every((m) => m.id !== me),
    );
    const other = lines[at]?.line;
    if (other !== undefined && other.kind !== "renamed") {
      // Gone and back more than once without a post between.
      if (other.members.includes(member)) return;
      lines[at] = {
        id: `${kind}:${id}:${String(after)}`,
        line: { kind, members: [...other.members, member] },
        day: undefined,
      };
    } else {
      lines.push({
        id: `${kind}:${id}:${String(after)}${mine ? ":me" : ""}`,
        line: { kind, members: [member] },
        day: undefined,
      });
    }
  };
  for (const member of members) {
    const { earlier = [] } = member;
    for (const { joined_after: joined, left_after: left } of earlier) {
      if (joined > 0) add("joined", joined, member);
      add("left", left, member);
    }
    if (member.joined_after !== undefined || earlier.length > 0)
      add("joined", member.joined_after ?? 0, member);
    if (member.left_after !== undefined) add("left", member.left_after, member);
  }
  return changes;
}

/** Which part of a room's log is loaded. */
export interface LoadedPart {
  /** Posts come before it, and after it. */
  readonly older: boolean;
  readonly newer: boolean;
  readonly known?: KnownPosts;
  /** Whether the answer with that ID stands right below its question. */
  readonly places?: ReadonlyMap<string, boolean>;
}

const NO_PLACES: ReadonlyMap<string, boolean> = new Map();

const WHOLE: LoadedPart = { older: false, newer: false };

/** Whether `message` shows as a message, and not as a line or not at all. */
function isShown(message: Message): boolean {
  return message.kind !== "note" && !isHidden(message) && !isSilent(message);
}

/**
 * The answer of a bot at the start of the loaded part of a room, whose place
 * below its question only the engine knows; null where nothing is unclear.
 */
export function unplaced(
  messages: readonly Message[],
  older: boolean,
): string | null {
  const first = older ? messages.find(isShown) : undefined;
  return first?.via_bot === true && first.reply_to !== null ? first.id : null;
}

/**
 * The rows the posts of a room show as, with those `sent` from here: each by
 * its key among them or its ID. A room in the log also tells who joined and
 * left, and its new names.
 */
export function roomRows(
  local: Local,
  sent: readonly Sent[],
  { older, newer, known = NONE_KNOWN, places = NO_PLACES }: LoadedPart = WHOLE,
): readonly LogRow[] {
  const { messages, keys, times, answers } = withSent(local, newer ? [] : sent);
  const { questions, answered } = threads(messages, known);
  /** What the asker said last to a post, by its ID. */
  const said = new Map(
    messages.flatMap((message) =>
      isHidden(message) && message.reply_to !== null
        ? [[message.reply_to, message]]
        : [],
    ),
  );
  const shown = messages.filter(
    (message) => !isHidden(message) && !isSilent(message),
  );
  const days = dayStarts(
    shown.map(({ id }) => ({ key: id, time: times.get(id) })),
    !older,
  );
  const byId = new Map(messages.map((message) => [message.id, message]));
  /** Leaving ended a question, also for someone who is back. */
  const hasEnded = (question: Message) =>
    local.room.members.some(
      (member) =>
        member.earlier !== undefined &&
        (member.id === question.author || member.id === question.target) &&
        (question.seq ?? messages.indexOf(question) + 1) <=
          (member.joined_after ?? 0),
    );
  const changes = local.log === undefined ? null : changesOf(local);
  const inOrder = [...(changes ?? [])].sort(([a], [b]) => a - b);
  const rows: LogRow[] = [];
  /** The message right above, whatever lines part them. */
  let above: RoomRow["posts"] | undefined;
  /** The latest number a change was shown for. */
  let told = (shown[0]?.seq ?? 1) - 2;
  const tell = (through: number) => {
    for (const [after, lines] of inOrder) {
      if (after > told && after <= through) rows.push(...lines);
    }
    told = Math.max(told, through);
  };
  for (let index = 0; index < shown.length; index++) {
    const message = shown[index];
    if (message === undefined) break;
    if (message.seq !== undefined) tell(message.seq - 1);
    const day = days.get(message.id);
    if (message.kind === "note") {
      const name = newName(message);
      if (name !== null) {
        const { author, id, seq = 0 } = message;
        rows.push({ id, line: { kind: "renamed", author, name, seq }, day });
      }
      continue;
    }
    // A line between two posts parts them.
    const before = isLine(rows.at(-1)) ? undefined : shown[index - 1];
    const posts: [Message, ...Message[]] = [message];
    // A batch is appended atomically: only its consecutive questions are one.
    while (message.batch !== undefined) {
      const next = shown[index + 1];
      if (next?.batch !== message.batch) break;
      posts.push(next);
      index++;
    }
    const question = questions.get(message.id);
    const quote = answers.get(message.id);
    const after = shown[index + 1];
    const last = posts.at(-1)?.seq;
    rows.push({
      id:
        keys.get(message.id) ??
        (message.seq !== undefined &&
        message.via_bot &&
        message.reply_to !== null
          ? answerId(message.reply_to)
          : message.id),
      posts,
      start: day !== undefined || !sameRun(message, before),
      end:
        after === undefined ||
        days.has(after.id) ||
        (last !== undefined && changes?.has(last) === true) ||
        !sameRun(message, after),
      at: times.get(message.id),
      day,
      quoted:
        quote === undefined
          ? undefined
          : (byId.get(quote) ??
            (local.log === undefined || known.has(quote)
              ? (known.get(quote) ?? null)
              : "loading")),
      question,
      adjacent:
        question !== undefined &&
        (above === undefined
          ? older && (places.get(message.id) ?? true)
          : above.includes(question)),
      // What answers it may be among the posts that are not loaded.
      waits:
        newer ||
        (question !== undefined &&
          (question.deleted === true || hasEnded(question)))
          ? []
          : posts.flatMap((post) => {
              const own = said.get(post.id);
              if (own !== undefined) return answered.has(own.id) ? [] : [own];
              return answered.has(post.id) ? [] : [post];
            }),
    });
    above = posts;
  }
  if (!newer && local.log !== undefined) tell(local.log.last);
  return rows;
}

/**
 * Rows for the `answers` being written that have no post yet, after `rows`.
 * Only those of the user's own bots: how a friend's bot gets to its answer is
 * not for them to see, also if an older engine still told.
 */
export function liveRows(
  local: Local,
  answers: readonly LiveAnswer[],
  rows: readonly LogRow[],
): readonly RoomRow[] {
  const { messages, members } = local.room;
  const { questions, answered } = threads(messages);
  const above = rows.findLast((row): row is RoomRow => !isLine(row));
  return answers.flatMap((live, index) => {
    const { question, author, bot, text } = live;
    if (author !== local.me || answered.has(question)) return [];
    const number = rosterBot(members, author, bot, Infinity);
    const message: Message = {
      id: answerId(question),
      author,
      ...(number === undefined ? {} : { author_bot: number }),
      kind: "reply",
      target: null,
      reply_to: question,
      text: text ?? "",
      via_bot: true,
    };
    const asked = questions.get(question);
    return [
      {
        id: message.id,
        posts: [message],
        start: true,
        end: true,
        at: undefined,
        day: undefined,
        quoted: undefined,
        question: asked,
        adjacent:
          index === 0 &&
          above?.posts.some(({ id }) => id === question) === true,
        waits: [],
        live,
      },
    ];
  });
}

/** The IDs of posts that those loaded name and that are not known. */
export function missingPosts(
  { room: { messages }, quotes }: Local,
  known: KnownPosts,
  draft: string | undefined,
): readonly string[] {
  const loaded = new Set(messages.map(({ id }) => id));
  const missing = new Set<string>();
  const want = (id: string | null | undefined) => {
    if (id === null || id === undefined || loaded.has(id)) return;
    const post = known.get(id);
    if (post === undefined) missing.add(id);
    // The question is behind what an answer follows.
    else if (post !== null) want(post.reply_to);
  };
  for (const { reply_to: before } of messages) want(before);
  for (const quote of quotes?.values() ?? []) want(quote);
  want(draft);
  return [...missing];
}
