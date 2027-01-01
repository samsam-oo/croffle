import { t, type PlainKey } from "../../i18n";

/** An emoji that some gave a message, first those who did first. */
export interface Reaction {
  readonly emoji: string;
  /** Who did, as the chat names them. */
  readonly by: readonly string[];
}

/** How many reactions one person has on a message at most (`PER_ACTOR`). */
export const MAX_OWN_REACTIONS = 8;

const NAMED = [
  { emoji: "👍", name: "chat.react.thumbsUp" },
  { emoji: "❤️", name: "chat.react.heart" },
  { emoji: "😂", name: "chat.react.laugh" },
  { emoji: "😮", name: "chat.react.surprise" },
  { emoji: "😢", name: "chat.react.sad" },
  { emoji: "🎉", name: "chat.react.party" },
  { emoji: "👎", name: "chat.react.thumbsDown" },
  { emoji: "🙏", name: "chat.react.thanks" },
] as const satisfies readonly { emoji: string; name: PlainKey }[];

/** What a press away is, always the same and in the same place. */
export const QUICK_REACTIONS = NAMED.slice(0, 6);

/** All that a server from before the others takes. */
export const OLD_REACTIONS: readonly string[] = NAMED.map(({ emoji }) => emoji);

/** What `emoji` is called; itself where only the picker's data would tell. */
export function reactionLabel(emoji: string): string {
  const known = NAMED.find((named) => named.emoji === emoji);
  return known === undefined ? emoji : t(known.name);
}

/** Whether `actor` has given each, by the emoji. */
export type Given = ReadonlyMap<string, boolean>;

const NONE: Given = new Map();

/** `reactions` as they are once `actor` has given, or taken back, `asked`. */
export function withGiven(
  reactions: readonly Reaction[],
  asked: Given,
  actor: string,
): readonly Reaction[] {
  if (asked.size === 0) return reactions;
  const shown = reactions.flatMap((reaction) => {
    const { emoji, by } = reaction;
    const on = asked.get(emoji);
    if (on === undefined || on === by.includes(actor)) return [reaction];
    const now = on ? [...by, actor] : by.filter((other) => other !== actor);
    return now.length === 0 ? [] : [{ emoji, by: now }];
  });
  for (const [emoji, on] of asked) {
    if (on && !reactions.some((reaction) => reaction.emoji === emoji)) {
      shown.push({ emoji, by: [actor] });
    }
  }
  return shown;
}

/** The emoji that `actor` has given. */
export function givenBy(
  reactions: readonly Reaction[],
  actor: string,
): ReadonlySet<string> {
  return new Set(
    reactions.flatMap(({ emoji, by }) => (by.includes(actor) ? [emoji] : [])),
  );
}

/** How long a reaction the engine took may still wait for its event, in ms. */
const TOLD_MS = 10_000;

interface Asked {
  readonly on: boolean;
  /** The engine has yet to answer. */
  readonly sending: boolean;
}

/**
 * The reactions the user gives and takes back, shown from the press on: until
 * the log has them, or the engine refused them. Of several presses of the same
 * emoji only the last counts, and it is sent once the one before is answered.
 */
export class AskedReactions {
  readonly #asked = new Map<string, ReadonlyMap<string, Asked>>();
  /** What `of` gives: another only once it changed. */
  readonly #given = new Map<string, Given>();
  /** The user's reactions as the log has them, of the messages in sight. */
  readonly #told = new Map<string, ReadonlySet<string>>();
  readonly #listeners = new Set<() => void>();

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  /** What is asked for the message `key` and not in the log yet. */
  of(key: string): Given {
    return this.#given.get(key) ?? NONE;
  }

  /** Gives `emoji`, or takes it back, by `send`; `refused` hears why not. */
  ask(
    key: string,
    emoji: string,
    on: boolean,
    send: (on: boolean) => Promise<void>,
    refused: (error: unknown) => void,
  ): void {
    const before = this.#asked.get(key)?.get(emoji);
    this.#set(key, emoji, { on, sending: true });
    if (before?.sending !== true) {
      void this.#send(key, emoji, send, refused);
    }
  }

  async #send(
    key: string,
    emoji: string,
    send: (on: boolean) => Promise<void>,
    refused: (error: unknown) => void,
  ): Promise<void> {
    let sent: boolean | undefined;
    try {
      for (;;) {
        const on = this.#asked.get(key)?.get(emoji)?.on;
        if (on === undefined || on === sent) break;
        sent = on;
        await send(on);
      }
    } catch (error) {
      this.#set(key, emoji, null);
      refused(error);
      return;
    }
    if (sent === undefined) return;
    const done = { on: sent, sending: false };
    this.#set(key, emoji, done);
    this.#settle(key);
    window.setTimeout(() => {
      if (this.#asked.get(key)?.get(emoji) === done) {
        this.#set(key, emoji, null);
      }
    }, TOLD_MS);
  }

  /** Notes what the log has of the user's for the message `key`. */
  tell(key: string, given: ReadonlySet<string>): void {
    this.#told.set(key, given);
    this.#settle(key);
  }

  /** The message `key` is out of sight. */
  forget(key: string): void {
    this.#told.delete(key);
  }

  /** Lets go of what the log has by now. */
  #settle(key: string): void {
    const told = this.#told.get(key);
    if (told === undefined) return;
    for (const [emoji, { on, sending }] of this.#asked.get(key) ?? []) {
      if (!sending && told.has(emoji) === on) this.#set(key, emoji, null);
    }
  }

  #set(key: string, emoji: string, asked: Asked | null): void {
    const before = this.#asked.get(key);
    const next = new Map(before);
    if (asked === null) next.delete(emoji);
    else next.set(emoji, asked);
    if (next.size === 0) this.#asked.delete(key);
    else this.#asked.set(key, next);
    if (before?.get(emoji)?.on === asked?.on) return;
    if (next.size === 0) this.#given.delete(key);
    else {
      this.#given.set(
        key,
        new Map([...next].map(([each, { on }]) => [each, on])),
      );
    }
    for (const listener of this.#listeners) listener();
  }
}
