import type { RoomParticipant } from "./roomMentions";

/** An unsent message, and the bots its mentions were written for. */
export interface RoomDraft {
  readonly text: string;
  readonly bots: readonly RoomParticipant[] | undefined;
}

/**
 * What is typed in each room and not sent, by its ID, for as long as the page
 * is open and paired: leaving a room keeps it, and a message that failed
 * comes back also to a room left meanwhile. A private brief is never here.
 */
export class RoomDrafts {
  readonly #drafts = new Map<string, RoomDraft>();
  readonly #listeners = new Set<() => void>();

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
    if (draft.text === "") this.#drafts.delete(room);
    else this.#drafts.set(room, draft);
    for (const listener of this.#listeners) listener();
  }

  /** Whether any room has one. */
  holdsAny(): boolean {
    return this.#drafts.size > 0;
  }
}
