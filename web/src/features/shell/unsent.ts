/** What was written but not sent, which only this page has. */
import { attachmentsOf } from "../chat/attachments";
import type { RoomDrafts } from "../people/drafts";

/** The unsent texts by chat session, telling of each change. */
export class UnsentTexts extends Map<bigint, string> {
  readonly #listeners = new Set<() => void>();

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  override set(session: bigint, text: string): this {
    super.set(session, text);
    for (const listener of this.#listeners) listener();
    return this;
  }

  override delete(session: bigint): boolean {
    const had = super.delete(session);
    for (const listener of this.#listeners) listener();
    return had;
  }
}

/** Whether anything is unsent, as an external store. */
export interface Unsent {
  readonly subscribe: (listener: () => void) => () => void;
  readonly any: () => boolean;
}

/** Of all chats: `texts` with what is attached to them, and of `rooms`. */
export function unsentOf(texts: UnsentTexts, rooms: RoomDrafts): Unsent {
  const attachments = attachmentsOf(texts);
  return {
    subscribe: (listener) => {
      const stops = [texts, attachments, rooms].map((store) =>
        store.subscribe(listener),
      );
      return () => {
        for (const stop of stops) stop();
      };
    },
    any: () => texts.size > 0 || attachments.holdsAny() || rooms.holdsAny(),
  };
}
