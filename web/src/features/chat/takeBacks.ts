import type { RefObject } from "react";

import type { PlainKey } from "../../i18n";
import type { ComposerHandle, Returned } from "./Composer";

/** The user's message at `cursor`, about to be taken back. */
export interface TakeBack {
  /** To send it again as `text`, or to have it back in the message field. */
  readonly kind: "edit" | "rewind";
  readonly cursor: bigint;
  /** The message as it is, mentions named. */
  readonly original: string;
  /** What an edit makes of it. */
  readonly text: string;
  /** The engine is at it, which may first have to stop a reply. */
  readonly busy: boolean;
  /** Why it did not work. */
  readonly problem: PlainKey | null;
}

/** What a rewind put in the message field. */
export interface Given {
  /** The rewind, by the cursor of its event. */
  readonly rewind: bigint;
  readonly message: Returned;
  /** What the draft answered before. */
  readonly replyTo: bigint;
}

type Field = RefObject<ComposerHandle | null>;

/**
 * The message being edited or taken back in each chat, in the memory of this
 * page only. It goes on while the user looks at another chat.
 */
class TakeBacks {
  readonly #chats = new Map<bigint, TakeBack>();
  readonly #given = new Map<bigint, Given>();
  readonly #fields = new Map<bigint, Field>();
  readonly #listeners = new Set<() => void>();

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  get(chat: bigint): TakeBack | null {
    return this.#chats.get(chat) ?? null;
  }

  open(chat: bigint, kind: TakeBack["kind"], cursor: bigint, text: string) {
    const original = text;
    this.#chats.set(chat, {
      kind,
      cursor,
      original,
      text,
      busy: false,
      problem: null,
    });
    this.#tell();
  }

  change(
    chat: bigint,
    patch: Partial<Pick<TakeBack, "text" | "busy" | "problem">>,
  ): void {
    const open = this.#chats.get(chat);
    if (open !== undefined) {
      this.#chats.set(chat, { ...open, ...patch });
      this.#tell();
    }
  }

  close(chat: bigint): void {
    if (this.#chats.delete(chat)) this.#tell();
  }

  /** The message field of `chat`, while it shows. */
  field(chat: bigint): ComposerHandle | null {
    return this.#fields.get(chat)?.current ?? null;
  }

  show(chat: bigint, field: Field): () => void {
    this.#fields.set(chat, field);
    return () => {
      if (this.#fields.get(chat) === field) this.#fields.delete(chat);
    };
  }

  give(chat: bigint, given: Given): void {
    this.#given.set(chat, given);
  }

  /** What rewind `id` put in the field of `chat`; told once. */
  take(chat: bigint, id: bigint): Given | null {
    const given = this.#given.get(chat);
    this.#given.delete(chat);
    return given?.rewind === id ? given : null;
  }

  #tell(): void {
    for (const listener of this.#listeners) {
      listener();
    }
  }
}

const stores = new WeakMap<Map<bigint, string>, TakeBacks>();

/** Those of the chats with the unsent `texts`; they last as long as that map. */
export function takeBacksOf(texts: Map<bigint, string>): TakeBacks {
  let store = stores.get(texts);
  if (store === undefined) {
    store = new TakeBacks();
    stores.set(texts, store);
  }
  return store;
}

export type { TakeBacks };
