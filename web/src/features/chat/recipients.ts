import type { Bot } from "../connection";

/** The bots a new chat is to, by ID, the lead first. */
export type Recipients = readonly number[];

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
