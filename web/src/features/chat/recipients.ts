import type { Bot } from "../connection";
import { botLabels } from "../labels";
import type { Contact, SharedBot } from "../people/types";

/** The bots a new chat is to, by ID, the lead first. */
export type Recipients = readonly number[];

/**
 * The bots of a chat, its `lead` first and the others as in `members`, which
 * is empty for a direct chat and else lists each bot once, the lead included.
 */
export function leadFirst(
  lead: number,
  members: readonly number[],
): Recipients {
  return members[0] === lead
    ? members
    : [lead, ...members.filter((id) => id !== lead)];
}

/** Whether both are to the same bots in the same order. */
export function sameRecipients(a: Recipients, b: Recipients | null): boolean {
  return a === b || (a.length === b?.length && a.every((id, i) => id === b[i]));
}

/** `ids` by name, in order, as people tell the bots apart. */
export function namesOf(
  ids: Recipients,
  labels: ReadonlyMap<number, string>,
): string {
  return ids.map((id) => labels.get(id) ?? "Unknown bot").join(", ");
}

/** `to` without the bots that are gone; null when none is left. */
export function present(
  to: Recipients | null,
  bots: readonly Bot[],
): Recipients | null {
  const left = to?.filter((id) => bots.some((bot) => bot.id === id)) ?? [];
  if (left.length === 0) return null;
  // The same list while nobody is gone, so what follows it stays too.
  return left.length === to?.length ? to : left;
}

/** A friend's bot is only identified within that friend's account. */
export interface FriendRecipient {
  readonly key: string;
  readonly friend: Contact;
  readonly bot: SharedBot | null;
  readonly label: string;
}

/** Keep revoked recipients removable without falling back to another audience. */
export type Selection =
  FriendRecipient | { readonly key: string; readonly friend: null };

/** Keep ownership even when a contact or one of their bots disappears. */
export interface FriendPick {
  readonly key: string;
  readonly owner: string;
  readonly botId: number | null;
}

/** Picking a bot adds its person once. Only removing the person removes both. */
export function toggleFriend(
  selected: readonly FriendPick[],
  pick: FriendPick,
): readonly FriendPick[] {
  const { key, owner, botId } = pick;
  if (selected.some((item) => item.key === key)) {
    return selected.filter((item) =>
      botId === null ? item.owner !== owner : item.key !== key,
    );
  }
  if (botId !== null && !selected.some((item) => item.key === owner)) {
    return [...selected, { key: owner, owner, botId: null }, pick];
  }
  return [...selected, pick];
}

export function friendRecipients(
  contacts: readonly Contact[],
): FriendRecipient[] {
  const choices: FriendRecipient[] = [];
  for (const friend of contacts) {
    if (friend.relation !== "friend") continue;
    choices.push({ key: friend.id, friend, bot: null, label: friend.name });
    if (friend.bots.length === 0) continue;
    const labels = botLabels(friend.bots);
    for (const bot of friend.bots) {
      choices.push({
        key: `${friend.id}:${String(bot.id)}`,
        friend,
        bot,
        label: labels.get(bot.id) ?? bot.name,
      });
    }
  }
  return choices;
}

/** Eight people including the creator. Bots have a separate room limit. */
export const MAX_FRIENDS = 7;
