/**
 * What to call each item in a list, by its ID: its name, or, where several
 * share one, the name numbered in list order, "Helper (1)" and "Helper (2)".
 * A number whose label is another item's own name is skipped, so no two
 * items are ever called the same.
 */
export function displayLabels<T extends { readonly id: number | string }>(
  items: readonly T[],
  name: (item: T) => string,
): ReadonlyMap<T["id"], string> {
  const counts = new Map<string, number>();
  for (const item of items) {
    const own = name(item);
    counts.set(own, (counts.get(own) ?? 0) + 1);
  }
  /** The last number given for each shared name. */
  const numbers = new Map<string, number>();
  return new Map<T["id"], string>(
    items.map((item) => {
      const own = name(item);
      if (counts.get(own) === 1) return [item.id, own];
      let number = numbers.get(own) ?? 0;
      let label: string;
      do {
        number += 1;
        label = `${own} (${String(number)})`;
      } while (counts.has(label));
      numbers.set(own, number);
      return [item.id, label];
    }),
  );
}

/** What each bot is called in a list; see `displayLabels`. */
export function botLabels(
  bots: readonly { readonly id: number; readonly name: string }[],
): ReadonlyMap<number, string> {
  return displayLabels(bots, (bot) => bot.name);
}
