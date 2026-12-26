import { displayLabels } from "../labels";

export { byteLength as bytes } from "../chat/text";

export interface Profile {
  id: string;
  name: string;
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
  profile: Profile | null;
  rooms: Local[];
  pending: Pending[];
}

export type Action =
  | { op: "profile"; name: string }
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
