import { t } from "../../i18n";
import { withoutChats } from "../chat/chatReferences";
import { draftReferences, type Participant } from "../chat/mention";
import { botLabels } from "../labels";
import {
  memberLabel,
  roomBots,
  type Local,
  type Member,
  type RoomBot,
} from "./types";

export interface RoomParticipant extends Participant {
  readonly key: string;
  readonly owner: string;
  readonly ownerLabel: string;
  readonly bot: RoomBot;
}

// Number names across the whole history. Leaving must not reassign an old
// mention or make a departed bot available in the composer.
interface Roster {
  all: readonly RoomParticipant[];
  active: readonly RoomParticipant[];
}
const rosters = new WeakMap<readonly Member[], Roster>();

function roster(members: readonly Member[]): Roster {
  const previous = rosters.get(members);
  if (previous !== undefined) return previous;
  const bots: Omit<RoomParticipant, "label">[] = [];
  for (const member of members) {
    const ownerLabel = memberLabel(member, members);
    for (const bot of roomBots(member)) {
      bots.push({
        // Parser-only slots are negative so a typed @#number can never
        // select a bot. Only the owner and its bot ID identify a destination.
        id: -1 - bots.length,
        key: `${member.id}:${String(bot.id ?? "")}`,
        name: bot.name,
        owner: member.id,
        ownerLabel,
        bot,
      });
    }
  }
  const labels = botLabels(bots);
  const participants = bots.map((bot) => ({
    ...bot,
    label: labels.get(bot.id) ?? bot.name,
  }));
  // Bots of someone who came back with others keep the names they had.
  const former: RoomParticipant[] = [];
  for (const member of members) {
    for (const bot of member.earlier?.flatMap((stay) => stay.bots) ?? []) {
      const key = `${member.id}:${String(bot.id)}`;
      if ([...participants, ...former].some((item) => item.key === key))
        continue;
      former.push({
        id: -1 - bots.length - former.length,
        key,
        name: bot.name,
        label: bot.name,
        owner: member.id,
        ownerLabel: memberLabel(member, members),
        bot,
      });
    }
  }
  const result = {
    all: former.length === 0 ? participants : [...participants, ...former],
    active: members.some((member) => member.left_after !== undefined)
      ? participants.filter((bot) =>
          members.some(
            (member) =>
              member.id === bot.owner && member.left_after === undefined,
          ),
        )
      : participants,
  };
  rosters.set(members, result);
  return result;
}

export function roomParticipants(
  members: readonly Member[],
): readonly RoomParticipant[] {
  return roster(members).active;
}

/** Only a Friends roster can supply workspace IDs. Invitation rooms bind
 * our single bot privately, never through the host's roster. */
export function roomBotPhotoId(
  local: Local,
  owner: string,
  id: number | undefined,
) {
  if (owner !== local.me) return undefined;
  if (!local.local && id !== undefined && id !== local.bot_id) return undefined;
  return id ?? local.bot_id ?? undefined;
}

const chats = new WeakMap<Local, readonly RoomParticipant[]>();

export function chatParticipants(local: Local): readonly RoomParticipant[] {
  const cached = chats.get(local);
  if (cached) return cached;
  const bots = roomParticipants(local.room.members);
  const participants = bots.some(({ owner }) => owner === local.me)
    ? bots.map((item) => {
        const botId = roomBotPhotoId(local, item.owner, item.bot.id);
        return botId === undefined ? item : { ...item, botId };
      })
    : bots;
  chats.set(local, participants);
  return participants;
}

/** For a memoized value pass the `t` of `useT` as `say`. */
export function roomBotLabel(
  members: readonly Member[],
  owner: string,
  botId: number | undefined,
  say = t,
): string {
  return (
    roster(members).all.find(
      (item) => item.owner === owner && item.bot.id === botId,
    )?.label ?? say("people.speaker.unknownBot")
  );
}

/** No lead in a shared chat: an ordinary post never asks anyone to reply. */
export function roomQuestion(
  text: string,
  participants: readonly RoomParticipant[],
  single = false,
) {
  const { tokens, end, valid } = draftReferences(text, participants);
  const targets = new Set<RoomParticipant>();
  for (const { target } of tokens) {
    if (target === "all") {
      // Independent engines have no batch addressing; @all is literal.
      if (single) {
        continue;
      }
      for (const participant of participants) targets.add(participant);
    } else {
      const participant = participants.find((item) => item === target);
      if (participant === undefined) return null;
      targets.add(participant);
    }
  }
  if (
    !valid &&
    !(single && /^\p{White_Space}*@all(?=\p{White_Space}|$)/u.test(text))
  ) {
    return null;
  }
  // An unknown inline reference is ignored, but may never turn a private
  // question into a broadcast. No reference at all keeps the plain default.
  if (
    targets.size === 0 &&
    !tokens.length &&
    !withoutChats(text).includes("@")
  ) {
    return undefined;
  }
  if (single && targets.size === 0 && tokens.length > 0) return undefined;
  // Names alone aren't a question. Keep the actual post unchanged, using
  // the non-address text only to decide whether Send can be used.
  let content = "";
  let from = 0;
  for (const token of tokens) {
    if (single && token.target === "all") continue;
    content += text.slice(from, token.start);
    from = token.end;
  }
  content += text.slice(from);
  return { targets: [...targets], text, end, empty: content.trim() === "" };
}
