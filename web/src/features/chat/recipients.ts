import { t } from "../../i18n";
import type { Bot } from "../connection";
import { botLabels } from "../labels";
import { MAX_ROOM_PEOPLE, type Contact, type SharedBot } from "../people/types";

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
  return ids.map((id) => labels.get(id) ?? t("composer.unknownBot")).join(", ");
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

/** Keep ownership even when a contact or one of their bots disappears. */
export interface FriendPick {
  readonly key: string;
  readonly owner: string;
  readonly botId: number | null;
}

/** Only my own bots have a bare numeric ID. */
export type RecipientPick = number | FriendPick;

export interface Selection {
  readonly inherited: Recipients;
  readonly explicit: readonly RecipientPick[];
}

/** Keep one pick order across lists. Picking a friend's bot adds its person
 * first; removing that person also removes their bots. */
export function toggleRecipient(
  { inherited, explicit }: Selection,
  pick: RecipientPick,
): Selection {
  if (typeof pick === "number") {
    if (inherited.includes(pick)) {
      return { inherited: inherited.filter((id) => id !== pick), explicit };
    }
    return {
      inherited,
      explicit: explicit.includes(pick)
        ? explicit.filter((item) => item !== pick)
        : [...explicit, pick],
    };
  }

  const { key, owner, botId } = pick;
  let hasOwner = false;
  for (const current of explicit) {
    if (typeof current === "number") continue;
    if (current.key === owner) hasOwner = true;
    if (current.key !== key) continue;
    return {
      inherited,
      explicit: explicit.filter(
        (item) =>
          typeof item === "number" ||
          (botId === null ? item.owner !== owner : item.key !== key),
      ),
    };
  }
  // A private draft never supplies bots to a shared chat.
  return {
    inherited: [],
    explicit:
      botId !== null && !hasOwner
        ? [...explicit, { key: owner, owner, botId: null }, pick]
        : [...explicit, pick],
  };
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

/** Without the creator. Bots have a separate room limit. */
export const MAX_FRIENDS = MAX_ROOM_PEOPLE - 1;
