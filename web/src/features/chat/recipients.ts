import type { Bot } from "../connection";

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
