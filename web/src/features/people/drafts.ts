import { attachmentsOf } from "../chat/attachments";
import type { RoomParticipant } from "./roomMentions";

/**
 * An unsent message, the bots its mentions were written for, and the ID of
 * the post it answers, which may be there before any text.
 */
export interface RoomDraft {
  readonly text: string;
  readonly bots: readonly RoomParticipant[] | undefined;
  readonly quote?: string | undefined;
}

/**
 * What is typed in each room and not sent, by its ID, for as long as the page
 * is open and paired: leaving a room keeps it, and a message that failed
 * comes back also to a room left meanwhile. A private brief is never here.
 */
export class RoomDrafts {
  readonly #drafts = new Map<string, RoomDraft>();
  readonly #listeners = new Set<() => void>();
  /** The images and files that go with them, by the chat of the room. */
  readonly attachments = attachmentsOf(new Map());

  readonly subscribe = (onChange: () => void): (() => void) => {
    this.#listeners.add(onChange);
    return () => {
      this.#listeners.delete(onChange);
    };
  };

  get(room: string): RoomDraft | undefined {
    return this.#drafts.get(room);
  }

  set(room: string, draft: RoomDraft): void {
    if (draft.text === "" && draft.quote === undefined)
      this.#drafts.delete(room);
    else this.#drafts.set(room, draft);
    for (const listener of this.#listeners) listener();
  }

  /** Whether any room has one. */
  holdsAny(): boolean {
    return this.#drafts.size > 0 || this.attachments.holdsAny();
  }
}
