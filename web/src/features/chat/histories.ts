import type { ChatEvent } from "../connection";

/** How many chats' latest messages are kept. */
const KEPT_CHATS = 10;

/** One session's logged events without a gap, from one log of one engine. */
export interface HeldHistory {
  readonly key: string;
  readonly log: number;
  readonly sessionId: bigint;
  /**
   * Held events, oldest first: every session event from cursor `from`
   * through cursor `through`, compacted like the live log.
   */
  readonly archive: readonly ChatEvent[];
  /** Null: nothing held, the window is the live tail alone. 0n: the start. */
  readonly from: bigint | null;
  readonly through: bigint;
  /** A page above the live tail was loaded, so none loads by itself again. */
  readonly filled: boolean;
}

/**
 * The latest messages of the chats left last, so that coming back to one
 * shows them at once instead of an empty log while they load again. Held
 * above the chats, for this page and one paired engine only. What it returns
 * may be out of date: the reader checks that it still joins the live log
 * (see `useChatHistory`).
 */
export class ChatHistories {
  readonly #chats = new Map<bigint, HeldHistory>();

  get(sessionId: bigint): HeldHistory | undefined {
    return this.#chats.get(sessionId);
  }

  /** Keeps `history` as its session's, dropping the chat left longest ago. */
  keep(history: HeldHistory): void {
    this.#chats.delete(history.sessionId);
    this.#chats.set(history.sessionId, history);
    if (this.#chats.size > KEPT_CHATS) {
      for (const oldest of this.#chats.keys()) {
        this.#chats.delete(oldest);
        break;
      }
    }
  }
}
