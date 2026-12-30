import { t } from "../i18n";
import { NEW_CHAT_TITLE, PRIMARY_TITLE } from "./connection/tree";

/** How a chat is called where it shows: `heading` first, then `aside`, dimmed. */
export interface ChatLabel {
  readonly heading: string;
  readonly aside?: string | undefined;
}

/** The title someone or the helper gave a chat; null while it has none. */
export function ownTitle(title: string | null | undefined): string | null {
  return title === undefined || title === "" || title === PRIMARY_TITLE
    ? null
    : title;
}

/** A stored title as the app shows it: those the engine gives are English. */
export function shownTitle(title: string, say = t): string {
  switch (title) {
    case NEW_CHAT_TITLE:
      return say("common.newChat");
    case PRIMARY_TITLE:
      return say("common.general");
    default:
      return title;
  }
}

/**
 * A one-to-one chat goes by its own title, and the bot or person it is with
 * follows. Without a title of its own it goes by that name alone.
 */
export function directLabel(
  name: string,
  title: string | null | undefined,
  say = t,
): ChatLabel {
  const own = ownTitle(title);
  return own === null
    ? { heading: name }
    : { heading: shownTitle(own, say), aside: name };
}

/** A label where it has to be one plain text. */
export function labelText({ heading, aside }: ChatLabel): string {
  return aside === undefined ? heading : `${heading} · ${aside}`;
}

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
