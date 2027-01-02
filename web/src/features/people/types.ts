import type { PlainKey } from "../../i18n";
import type { Reaction } from "../chat/reactionState";
import type { ChatFile } from "../connection";
import { displayLabels } from "../labels";
import type { AccountLink, LinkKind, LinkOptions } from "./links";

export { byteLength as bytes } from "../chat/text";

/** Largest text of a post, a brief or a reply, in bytes of UTF-8. */
export const MAX_POST_BYTES = 4096;

export interface Profile {
  id: string;
  name: string;
}

interface Identity extends Profile {
  username: string;
  avatar: string;
  status: string;
}

export interface User extends Identity {
  role: "owner" | "admin" | "member";
  suspended: boolean;
}

export interface Accounts {
  me: User;
  members: User[];
  can_invite: boolean;
}

export interface SharedBot {
  id: number;
  name: string;
}

export interface Grant {
  bot_id: number;
}

export interface Contact extends Identity {
  relation: "friend" | "incoming" | "outgoing" | "blocked";
  bots: SharedBot[];
  sharing: Grant[];
}

/** Show the account address when a display name alone could select a namesake. */
export function repeatedNames(contacts: readonly Contact[]) {
  const seen = new Set<string>();
  const repeated = new Set<string>();
  for (const { name, relation } of contacts) {
    if (relation !== "friend") continue;
    if (seen.has(name)) repeated.add(name);
    else seen.add(name);
  }
  return repeated;
}

export type AccountAction =
  | {
      op: "update";
      username: string;
      name: string;
      status: string;
      avatar: string;
    }
  | ({ op: "invite" | "pair" } & LinkOptions)
  | { op: "cancel_link"; kind: LinkKind; id: string }
  | { op: "role"; user: string; role: "admin" | "member" }
  | { op: "transfer"; user: string }
  | { op: "suspend"; user: string; suspended: boolean };

export interface ChatMember {
  user: string;
  bot_id: number | null;
  bot_ids?: readonly number[];
}

/** The exact bots for one participant, including a lone bot's ID. */
export interface Seat {
  user: string;
  bot_ids: readonly number[];
}

export type SocialAction =
  | { op: "request"; username: string }
  | { op: "accept" | "reject" | "remove" | "block" | "unblock"; user: string }
  | { op: "grant"; user: string; bot_ids: readonly number[] }
  | { op: "revoke"; user: string; bot_id: number }
  | {
      op: "expand";
      room: string;
      known: readonly Readonly<Seat>[];
      members: readonly Readonly<Seat>[];
      history: true;
    }
  | {
      op: "chat";
      /** Ask one friend's bot as yourself, without opening a group chat. */
      direct?: true;
      /** Start a separate room. Selecting my bots authorizes them here only. */
      fresh?: true;
      members: readonly Readonly<ChatMember>[];
      bot_id: number | null;
      bot_ids?: readonly number[];
      title: string;
    };

function botSelection(ids: readonly number[]) {
  return ids.length > 1
    ? { bot_id: null, bot_ids: ids }
    : { bot_id: ids[0] ?? null };
}

export function freshChat(
  others: readonly Seat[],
  own: readonly number[],
  title: string,
): Extract<SocialAction, { op: "chat" }> {
  return {
    op: "chat",
    fresh: true,
    title,
    members: others.map(({ user, bot_ids }) => ({
      user,
      ...botSelection(bot_ids),
    })),
    ...botSelection(own),
  };
}

/** What only the reply to making a link has: its secret. */
export interface IssuedLink {
  token: string;
  link: AccountLink;
}

export interface PeopleApi {
  accounts: Accounts;
  contacts: Contact[];
  busy: boolean;
  account: (action: AccountAction) => Promise<Partial<IssuedLink>>;
  roster: (room: string) => Promise<Seat[]>;
  social: (
    action: SocialAction,
    /** The message now, and its key, to keep: the language can change. */
    reportError?: (message: string, key?: PlainKey) => void,
  ) => Promise<void>;
}

export const MAX_ROOM_BOTS = 8;
/** Most people in a friends chat, if all their servers take so many. */
export const MAX_ROOM_PEOPLE = 16;

interface MemberBot extends SharedBot {
  allow_bots: boolean;
}

export interface Member extends Profile {
  bot: string | null;
  allow_bots: boolean;
  bots?: MemberBot[];
  /** Number of posts already in this local chat when this person joined. */
  joined_after?: number;
  /** A departed seat stays available for attributing earlier messages. */
  left_after?: number;
  /** When they were here before, if they left and came back. */
  earlier?: readonly Stay[];
}

/** A time in a chat that ended. Its posts always number the bots. */
export interface Stay {
  joined_after: number;
  left_after: number;
  bots: readonly MemberBot[];
}

export function activeMembers(members: readonly Member[]): readonly Member[] {
  return members.some((member) => member.left_after !== undefined)
    ? members.filter((member) => member.left_after === undefined)
    : members;
}

/** A single bot is addressed by the owner's ID alone, even in local rooms. */
export interface RoomBot {
  id: number | undefined;
  name: string;
  allow_bots: boolean;
}

export function roomBot(
  member: Member,
  id: number | undefined,
): RoomBot | undefined {
  if (member.bots !== undefined)
    return member.bots.find((bot) => bot.id === id);
  if (id !== undefined || member.bot === null) return undefined;
  return { id, name: member.bot, allow_bots: member.allow_bots };
}

/** A bot that took part only while its owner was in the chat before. */
export function formerBot(
  member: Member,
  id: number | undefined,
): RoomBot | undefined {
  if (id === undefined) return undefined;
  for (const { bots } of member.earlier ?? []) {
    const bot = bots.find((item) => item.id === id);
    if (bot !== undefined) return bot;
  }
  return undefined;
}

const NO_BOTS: readonly RoomBot[] = [];

export function roomBots(member: Member): readonly RoomBot[] {
  if (member.bots !== undefined) return member.bots;
  const bot = roomBot(member, undefined);
  return bot === undefined ? NO_BOTS : [bot];
}

/** Names are chosen by members. Give equal names different labels in roster order. */
export function memberLabel(
  member: Member,
  members: readonly Member[],
): string {
  if (
    !members.some(({ name, id }) => name === member.name && id !== member.id)
  ) {
    return member.name;
  }
  return (
    displayLabels(members, ({ name }) => name).get(member.id) ?? member.name
  );
}

export interface Message {
  id: string;
  /** Its number in the room and its event, where the room is in the log. */
  seq?: number;
  cursor?: bigint;
  author: string;
  author_bot?: number;
  /**
   * A `note` tells of a new name of the room. A `change` only keeps the place
   * of an edit, deletion or reaction, which the post it is about has.
   */
  kind:
    | "message"
    | "reply"
    | "offer"
    | "confirm"
    | "cancel"
    | "decision"
    | "note"
    | "change";
  target: string | null;
  target_bot?: number;
  batch?: string;
  reply_to: string | null;
  /** Empty only beside what is attached. */
  text: string;
  via_bot: boolean;
  /** Absent without any. */
  attached?: Attached;
  /** The text is not the first one. */
  edited?: true;
  /** Only its place is left: it has no text and nothing attached. */
  deleted?: true;
  /** By account, and by `<account>:<bot>` for a bot. Absent without any. */
  reactions?: readonly Reaction[];
}

/** The images and files of a post. */
export interface Attached {
  readonly images: number;
  readonly files: readonly ChatFile[];
}

export interface Timeline {
  id: string;
  direct?: boolean;
  title: string;
  host: string;
  status: "open" | "active" | "closed";
  members: Member[];
  messages: Message[];
}

/** What every server in a room supports, as far as the app shows it. */
export type RoomAbility =
  | "room_log"
  | "live"
  | "files"
  | "edits"
  /** Any emoji, and reactions of bots. */
  | "reactions";

/**
 * A post of mine, or an edit or deletion of one, that another server has yet to
 * put in the room.
 */
export interface PendingPost {
  readonly id: string;
  readonly kind: "message" | "edit" | "delete";
  /** The post that an edit or deletion is about. */
  readonly of?: string;
  readonly text: string;
  readonly attached?: Attached;
  readonly state: "sending" | "not_sent";
}

/** What a room whose posts are in the log comes with instead of them. */
export interface RoomHead {
  /** The chat that has them. */
  readonly session: number;
  /** Number of its latest entry. */
  readonly last: number;
  /** By account ID, the number of the last entry each person has read. */
  readonly reads: ReadonlyMap<string, number>;
  readonly can: ReadonlySet<RoomAbility>;
  /** Account IDs of the people whose server is older. */
  readonly behind: readonly string[];
  readonly pending: readonly PendingPost[];
}

export interface Local {
  /** Friends chats use verified contact IDs. Legacy invitation rooms do not. */
  local?: boolean;
  me: string;
  bot_id: number | null;
  revision: number;
  room: Timeline;
  /** When each of the messages came, in ms; 0, or none here, is unknown. */
  sent_at?: readonly number[];
  /** By the ID of a message, that of the one it answers by name. */
  quotes?: ReadonlyMap<string, string>;
  /** Whether a post may name another one now. */
  replies?: boolean;
  /** Absent for a room whose posts are here, in `room.messages`. */
  log?: RoomHead;
  /** For a row of the log, which has none of the above: the chat it is in. */
  chat?: number;
}

/** The bot owner gets a pending review, never the requester's chat. */
export function isDirectReview(local: Local): boolean {
  return local.room.direct === true && local.bot_id !== null;
}

export function ownRoomBot(
  local: Local,
  id: number | undefined,
): RoomBot | undefined {
  const owner = local.room.members.find((member) => member.id === local.me);
  return owner === undefined ? undefined : roomBot(owner, id);
}

export interface Pending {
  room: string;
  request: string;
  question: string;
  requester: string;
  via_bot: boolean;
  author_bot?: number;
  target_bot?: number;
  /** What the question came with, which only its bot gets. */
  attached?: Attached;
  draft: string;
}

export interface People {
  profile: Profile;
  rooms: Local[];
  pending: Pending[];
}

export type Action =
  | { op: "start" | "close"; room: string }
  | {
      op: "send";
      room: string;
      target: string | null;
      target_bot?: number;
      author_bot?: number;
      targets?: readonly { user: string; bot_id?: number }[];
      /** The ID of the post it answers, never with `via_bot`. */
      quote?: string;
      /** Uploads of this device, never with `via_bot`. */
      image_ids?: readonly string[];
      file_ids?: readonly string[];
      text: string;
      via_bot: boolean;
    }
  | { op: "confirm" | "cancel"; room: string; offer: string }
  | { op: "rename"; room: string; title: string }
  | { op: "edit"; room: string; post: string; text: string }
  | { op: "delete"; room: string; post: string }
  | { op: "react"; room: string; post: string; emoji: string; on: boolean }
  | { op: "typing" | "fetch"; room: string }
  | { op: "resend" | "discard"; room: string; id: string }
  | {
      op: "resolve";
      room: string;
      request: string;
      action: "once" | "decline" | "direct";
      text: string;
    };

/** The shell reports a refusal. */
export type Submit = (action: Action) => void;

export interface RoomProps {
  readonly local: Local;
  readonly pending: Pending[];
  readonly run: (action: Action) => Promise<void>;
  readonly busy: boolean;
}
