import { displayLabels } from "../labels";

export { byteLength as bytes } from "../chat/text";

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
  allow_bots: boolean;
}

/** Instructions belong to the person sharing the bot, never its recipient. */
export interface Grant {
  bot_id: number;
  allow_bots: boolean;
  rules: string;
}

export interface Contact extends Identity {
  relation: "friend" | "incoming" | "outgoing" | "blocked";
  bots: SharedBot[];
  sharing: Grant[];
}

export type AccountAction =
  | {
      op: "update";
      username: string;
      name: string;
      status: string;
      avatar: string;
    }
  | { op: "invite" | "pair" }
  | { op: "role"; user: string; role: "admin" | "member" }
  | { op: "transfer"; user: string }
  | { op: "suspend"; user: string; suspended: boolean };

export interface ChatMember {
  user: string;
  bot_id: number | null;
}

export type SocialAction =
  | { op: "request"; username: string }
  | { op: "accept" | "reject" | "remove" | "block" | "unblock"; user: string }
  | { op: "share"; user: string; sharing: readonly Readonly<Grant>[] }
  | {
      op: "chat";
      members: readonly Readonly<ChatMember>[];
      bot_id: number | null;
      title: string;
      share?: { users: readonly string[]; rules: string };
    };

export interface PeopleApi {
  accounts: Accounts;
  contacts: Contact[];
  busy: boolean;
  account: (action: AccountAction) => Promise<{ token?: string }>;
  social: (action: SocialAction) => Promise<void>;
}

export interface Member extends Profile {
  bot: string | null;
  allow_bots: boolean;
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
  author: string;
  kind: "message" | "reply" | "offer" | "confirm" | "cancel" | "decision";
  target: string | null;
  reply_to: string | null;
  text: string;
  via_bot: boolean;
}

export interface Timeline {
  id: string;
  title: string;
  host: string;
  status: "open" | "active" | "closed";
  members: Member[];
  messages: Message[];
}

export interface Local {
  /** Only same-engine chats can be matched to local contacts by user ID. */
  local?: boolean;
  me: string;
  bot_id: number | null;
  rules: string;
  revision: number;
  room: Timeline;
}

export interface Pending {
  room: string;
  request: string;
  question: string;
  requester: string;
  via_bot: boolean;
  draft: string;
  rule: string;
}

export interface People {
  profile: Profile;
  rooms: Local[];
  pending: Pending[];
}

export type Action =
  | { op: "create"; title: string; bot_id: number | null; allow_bots: boolean }
  | { op: "join"; code: string; bot_id: number | null; allow_bots: boolean }
  | { op: "invite" | "start" | "close"; room: string }
  | { op: "rules"; room: string; rules: string; revision: number }
  | {
      op: "send";
      room: string;
      target: string | null;
      text: string;
      via_bot: boolean;
    }
  | { op: "confirm" | "cancel"; room: string; offer: string }
  | { op: "preview"; room: string; request: string; text: string }
  | {
      op: "resolve";
      room: string;
      request: string;
      action: "once" | "always" | "decline" | "direct";
      text: string;
      rule: string;
    };

export interface Result {
  room?: string;
  code?: string;
  text?: string;
}

/** Simple forms stay in place when the shell reports a refusal. */
export type Submit = (action: Action, done?: (result: Result) => void) => void;

export interface RoomProps {
  readonly local: Local;
  readonly pending: Pending[];
  readonly run: (action: Action) => Promise<{ text?: string }>;
  readonly busy: boolean;
}
