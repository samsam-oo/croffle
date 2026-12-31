/** What the log tells of a friend or group chat, as its screen shows it. */
import { t } from "../../i18n";
import type { ChatEvent, FileType } from "../connection";
import type { SendAction, Sent } from "./roomRows";
import {
  type Attached,
  activeMembers,
  type Local,
  type Member,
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
 * The bot numbered `bot` by its owner as the roster of a room names it: one
 * who has a single bot there has it without a number.
 */
export function rosterBot(
  members: readonly Member[],
  owner: string,
  bot: number,
): number | undefined {
  return members.find(({ id }) => id === owner)?.bots === undefined
    ? undefined
    : bot;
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

/** The post that `event` is; null for a later kind of entry. */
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
  const author = by === 0 ? undefined : rosterBot(members, post.author, by);
  const to =
    post.to === ""
      ? undefined
      : rosterBot(members, post.to, Number(post.toBot));
  return {
    id: post.id,
    seq: Number(post.roomSeq),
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

/** Why the room cannot be renamed now; null when it can. */
export function renameBlocked(local: Local | undefined): string | null {
  if (local?.log === undefined || local.room.status !== "active")
    return t("people.rename.unavailable");
  const { can, behind } = local.log;
  if (can.has("room_log")) return null;
  return behind.length === 0
    ? t("people.rename.unavailable")
    : t("people.rename.older", { names: behind.join(", ") });
}

/**
 * Why no image or file can be sent now, null when they can; undefined where a
 * chat has none at all, as its posts are not in the log.
 */
export function filesBlocked(
  { log }: Local,
  say = t,
): string | null | undefined {
  if (log === undefined) return undefined;
  if (log.can.has("files")) return null;
  return log.behind.length === 0
    ? say("people.files.unavailable")
    : say("people.files.older", { names: log.behind.join(", ") });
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
  const waiting = log.pending.filter(({ id }) => !posted.has(id));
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
    const { id, name, joined_after: joined = 0 } = member;
    if (id === me || (id === author && !viaBot) || seq <= joined) continue;
    if (log.behind.includes(name)) untold.push(member);
    else if (Math.max(reads.get(id) ?? 0, log.reads.get(id) ?? 0) >= seq)
      read.push(member);
    else unread.push(member);
  }
  return { read, unread, untold };
}
