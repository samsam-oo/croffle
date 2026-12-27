import { draftAddresses, type Participant } from "../chat/mention";
import { botLabels } from "../labels";
import { memberLabel, roomBots, type Member, type RoomBot } from "./types";

export interface RoomParticipant extends Participant {
  readonly key: string;
  readonly owner: string;
  readonly ownerLabel: string;
  readonly bot: RoomBot;
}

// All posts in a poll share one fixed roster, including its name numbering.
const rosters = new WeakMap<readonly Member[], readonly RoomParticipant[]>();

export function roomParticipants(
  members: readonly Member[],
): readonly RoomParticipant[] {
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
  rosters.set(members, participants);
  return participants;
}

export function roomBotLabel(
  members: readonly Member[],
  owner: string,
  botId: number | undefined,
): string {
  return (
    roomParticipants(members).find(
      (item) => item.owner === owner && item.bot.id === botId,
    )?.label ?? "Unknown bot"
  );
}

/** No lead in a shared chat: an ordinary post never asks anyone to reply. */
export function roomQuestion(
  text: string,
  participants: readonly RoomParticipant[],
  single = false,
) {
  const { tokens, end, valid } = draftAddresses(text, participants);
  const targets = new Set<RoomParticipant>();
  for (const { target, start } of tokens) {
    if (target === "all") {
      // Independent engines have no batch addressing. @all starts the
      // literal body, even after an explicit destination.
      if (single) {
        if (!targets.size) return undefined;
        return { targets: [...targets], text: text.slice(start), end: start };
      }
      for (const participant of participants) targets.add(participant);
    } else {
      const participant = participants.find((item) => item === target);
      if (participant === undefined) return null;
      targets.add(participant);
    }
  }
  if (!valid) return null;
  return { targets: [...targets], text: text.slice(end).trimStart(), end };
}
