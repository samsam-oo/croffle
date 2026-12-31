/** What the log tells of a friend or group chat, as its screen shows it. */
import { t, type PlainKey } from "../../i18n";
import type { ChatEvent, FileType } from "../connection";
import type { SendAction, Sent } from "./roomRows";
import {
  type Attached,
  activeMembers,
  formerBot,
  type Local,
  type Member,
  memberLabel,
  type Message,
  type PendingPost,
} from "./types";

const STEPS: Readonly<Record<string, Message["kind"]>> = {
  message: "message",
  reply: "reply",
  offer: "offer",
  confirm: "confirm",
  cancel: "cancel",
  decision: "decision",
};

/**
 * The bot numbered `bot` by its owner as the roster of a room names it in the
 * entry `seq`: one who has a single bot there has it without a number. Before
 * someone left and came back, their bots always have one.
 */
export function rosterBot(
  members: readonly Member[],
  owner: string,
  bot: number,
  seq: number | null,
): number | undefined {
  const member = members.find(({ id }) => id === owner);
  if (member === undefined) return undefined;
  if (member.bots !== undefined) return bot;
  const before =
    seq === null
      ? // Only its name is wanted, and that is the same whenever it was.
        formerBot(member, bot) !== undefined
      : member.earlier !== undefined && seq <= (member.joined_after ?? 0);
  return before ? bot : undefined;
}

/** What a server puts in place of a text that its check refused. */
const WITHHELD = "[withheld: credential-shaped text]";

/** The text of a post as it shows; for a memoized value pass the `t` of `useT`. */
export function shownText(text: string, say = t): string {
  return text === WITHHELD ? say("people.withheld") : text;
}

const FILE_TYPES: Readonly<Record<string, FileType>> = {
  text: "text",
  csv: "csv",
  xlsx: "xlsx",
  pdf: "pdf",
};

/** What a post came with, from its images and files as they are named. */
export function attachedOf(
  files: readonly {
    readonly name: string;
    readonly type: string;
    readonly size: number;
    readonly image: boolean;
  }[],
): { attached?: Attached } {
  if (files.length === 0) return {};
  const documents = files.filter(({ image }) => !image);
  return {
    attached: {
      images: files.length - documents.length,
      files: documents.map(({ name, type, size }) => ({
        name,
        type: FILE_TYPES[type] ?? "text",
        bytes: size,
        truncated: false,
      })),
    },
  };
}

/** The post that `event` is; null for an entry that is none. */
export function postOf(
  event: ChatEvent,
  members: readonly Member[],
): Message | null {
  const { kind: entry, cursor, text, post } = event;
  if (post === undefined) return null;
  const kind =
    entry === "post_note"
      ? "note"
      : entry === "post"
        ? STEPS[post.step]
        : undefined;
  if (kind === undefined) return null;
  const by = Number(post.authorBot);
  const seq = Number(post.roomSeq);
  const author =
    by === 0 ? undefined : rosterBot(members, post.author, by, seq);
  const to =
    post.to === ""
      ? undefined
      : rosterBot(members, post.to, Number(post.toBot), seq);
  return {
    id: post.id,
    seq,
    cursor,
    author: post.author,
    ...(author === undefined ? {} : { author_bot: author }),
    kind,
    target: post.to === "" ? null : post.to,
    ...(to === undefined ? {} : { target_bot: to }),
    ...(post.batch === "" ? {} : { batch: post.batch }),
    reply_to: post.answers === "" ? null : post.answers,
    text,
    via_bot: by !== 0,
    ...attachedOf(post.files),
    ...(post.edited ? { edited: true } : {}),
    ...(post.deleted ? { deleted: true } : {}),
    ...(post.reactions.length === 0 ? {} : { reactions: post.reactions }),
  };
}

/** The room `head` with the posts among `events`, those of its chat. */
export function withPosts(head: Local, events: readonly ChatEvent[]): Local {
  const { room } = head;
  const messages: Message[] = [];
  const times: number[] = [];
  const quotes = new Map<string, string>();
  for (const event of events) {
    const message = postOf(event, room.members);
    if (message === null) continue;
    messages.push(message);
    times.push(Number(event.createdAtMs));
    const quote = event.post?.quote ?? "";
    if (quote !== "") quotes.set(message.id, quote);
  }
  return {
    ...head,
    room: { ...room, messages },
    sent_at: times,
    quotes,
  };
}

/** Who is here from an older server, by name; "" when nobody is. */
export function olderNames({ room, log }: Local): string {
  return activeMembers(room.members)
    .filter(({ id }) => log?.behind.includes(id) === true)
    .map((member) => memberLabel(member, room.members))
    .join(", ");
}

/** Why the room cannot be renamed now; null when it can. */
export function renameBlocked(local: Local | undefined): string | null {
  if (local?.log === undefined || local.room.status !== "active")
    return t("people.rename.unavailable");
  if (local.log.can.has("room_log")) return null;
  const names = olderNames(local);
  return names === ""
    ? t("people.rename.unavailable")
    : t("people.rename.older", { names });
}

/**
 * Why no image or file can be sent now, null when they can; undefined where a
 * chat has none at all, as its posts are not in the log.
 */
export function filesBlocked(local: Local, say = t): string | null | undefined {
  if (local.log === undefined) return undefined;
  if (local.log.can.has("files")) return null;
  const names = olderNames(local);
  return names === ""
    ? say("people.files.unavailable")
    : say("people.files.older", { names });
}

/** The emoji a post can get; the engine takes no other. */
export const REACTIONS = [
  { emoji: "👍", name: "people.react.thumbsUp" },
  { emoji: "👎", name: "people.react.thumbsDown" },
  { emoji: "❤️", name: "people.react.heart" },
  { emoji: "😂", name: "people.react.laugh" },
  { emoji: "😮", name: "people.react.surprise" },
  { emoji: "😢", name: "people.react.sad" },
  { emoji: "🎉", name: "people.react.party" },
  { emoji: "🙏", name: "people.react.thanks" },
] as const satisfies readonly { emoji: string; name: PlainKey }[];

/**
 * Why no post can be edited, deleted or reacted to now, null when they can;
 * undefined where a chat has none of it, as its posts are not in the log.
 */
export function editsBlocked(local: Local, say = t): string | null | undefined {
  if (local.log === undefined || local.room.status !== "active")
    return undefined;
  if (local.log.can.has("edits")) return null;
  const names = olderNames(local);
  return names === ""
    ? say("people.edit.unavailable")
    : say("people.edit.older", { names });
}

/** Whether the user here can give the post another text. */
export function canEdit(
  me: string,
  { author, via_bot: viaBot, kind }: Message,
): boolean {
  return (
    author === me && !viaBot && (kind === "message" || kind === "decision")
  );
}

/** Whether they can delete it, which they also can what their bot wrote. */
export function canDelete(me: string, { author, kind }: Message): boolean {
  return (
    author === me &&
    (kind === "message" || kind === "reply" || kind === "decision")
  );
}

/** The new name a note tells of; null when it is not about one. */
export function newName({ kind, text }: Message): string | null {
  if (kind !== "note") return null;
  try {
    const value: unknown = JSON.parse(text);
    return typeof value === "object" &&
      value !== null &&
      "to" in value &&
      typeof value.to === "string"
      ? value.to
      : null;
  } catch {
    return null;
  }
}

/** Whether `attached` is as many images and files as went with `action`. */
function sameCount(
  attached: Attached | undefined,
  { image_ids: images, file_ids: files }: SendAction,
): boolean {
  return (
    (attached?.images ?? 0) === (images?.length ?? 0) &&
    (attached?.files.length ?? 0) === (files?.length ?? 0)
  );
}

/** Whether `message` is a post I wrote as `action`, not a reply or my bot's. */
export function isMine(
  message: Message,
  me: string,
  action: SendAction,
): boolean {
  return (
    message.author === me &&
    !message.via_bot &&
    message.kind === "message" &&
    message.reply_to === null &&
    message.text === action.text &&
    sameCount(message.attached, action)
  );
}

/**
 * The posts of mine that are not in the room yet, as far as is known: those
 * `sent` from this page, and those another server has yet to take, which may
 * be the same. `latest` are the newest posts in the log, whatever part of it
 * shows. One that `latest` has goes by its ID there.
 */
export function outgoing(
  { me, room, log }: Local,
  sent: readonly Sent[],
  latest: readonly Message[],
): readonly Sent[] {
  if (log === undefined) return sent;
  const posted = new Set(latest.map(({ id }) => id));
  const taken = new Set<string>();
  const waiting = log.pending.filter(
    ({ id, kind }) => kind === "message" && !posted.has(id),
  );
  const entries: Sent[] = [];
  for (const entry of sent) {
    const own =
      entry.post ??
      (entry.pending !== undefined && posted.has(entry.pending.id)
        ? entry.pending.id
        : latest.find(
            (message) =>
              (message.seq ?? 0) > entry.after &&
              !taken.has(message.id) &&
              isMine(message, me, entry.action),
          )?.id);
    if (own !== undefined) {
      taken.add(own);
      entries.push({ ...entry, post: own });
      continue;
    }
    const known = entry.pending?.id;
    const pending = waiting.find(({ id, text, attached }) =>
      known === undefined
        ? text === entry.action.text &&
          sameCount(attached, entry.action) &&
          !taken.has(id)
        : id === known,
    );
    // It waited, and does no more: someone let go of it.
    if (known !== undefined && pending === undefined) continue;
    if (pending !== undefined) taken.add(pending.id);
    entries.push(pending === undefined ? entry : { ...entry, pending });
  }
  for (const pending of waiting) {
    if (!taken.has(pending.id))
      entries.push(elsewhere(room.id, log.last, pending));
  }
  return entries;
}

/** A post that waits since before this page, or was sent from another one. */
function elsewhere(room: string, after: number, pending: PendingPost): Sent {
  return {
    key: `pending:${pending.id}`,
    action: {
      op: "send",
      room,
      target: null,
      text: pending.text,
      via_bot: false,
    },
    after,
    atMs: 0,
    pending,
  };
}

/** Who has read a post and who has not, without the user here. */
export interface Readers {
  readonly read: readonly Member[];
  readonly unread: readonly Member[];
  /** Left out, as their server does not tell. */
  readonly untold: readonly Member[];
}

/**
 * Who `message` is there to be read by: everyone in the room now who was in it
 * then, but for its author. Nobody counts in a private chat with a friend's
 * bot, whose owner has no such chat.
 */
export function readersOf(
  { me, room, log }: Local,
  reads: ReadonlyMap<string, number>,
  { seq, author, via_bot: viaBot }: Message,
): Readers | null {
  if (log === undefined || seq === undefined || room.direct === true)
    return null;
  const read: Member[] = [];
  const unread: Member[] = [];
  const untold: Member[] = [];
  for (const member of activeMembers(room.members)) {
    const { id, joined_after: joined = 0 } = member;
    if (id === me || (id === author && !viaBot) || seq <= joined) continue;
    if (log.behind.includes(id)) untold.push(member);
    else if (Math.max(reads.get(id) ?? 0, log.reads.get(id) ?? 0) >= seq)
      read.push(member);
    else unread.push(member);
  }
  return { read, unread, untold };
}
