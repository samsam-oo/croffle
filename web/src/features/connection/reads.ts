/**
 * How far the account has read its chats and shared rooms: the marks the log
 * tells of, from any device, and those this page has yet to tell the engine.
 * In the memory of this page only.
 */
import type { Event } from "../../generated/croffle/v1/envelope_pb";
import type { ReadMark } from "./types";

import { RequestError } from "./http";

/** How long a mark waits for a later one to take its place. */
export const READ_DELAY_MS = 300;

/** A room's ID may hold any character, so its count is what the end holds. */
const MARK = /^(?:chat:([1-9]\d{0,15})|room:(.+)):([1-9]\d{0,15})$/su;

/** The mark a `chat_read` event tells of; null for anything else. */
export function readMark({ kind, text }: Event): ReadMark | null {
  if (kind !== "chat_read") return null;
  const [, chat, room, end] = MARK.exec(text) ?? [];
  const position = Number(end);
  if (!Number.isSafeInteger(position)) return null;
  if (room !== undefined) return { room, count: position };
  const id = Number(chat);
  return Number.isSafeInteger(id)
    ? { chat: id, cursor: BigInt(position) }
    : null;
}

function keyOf(mark: ReadMark): string {
  return "room" in mark ? `room:${mark.room}` : `chat:${String(mark.chat)}`;
}

function positionOf(mark: ReadMark): number {
  return "room" in mark ? mark.count : Number(mark.cursor);
}

/**
 * Tells the engine what was read here, one request at a time and only the
 * furthest mark of each chat or room. Nobody waits for it or hears of a
 * failure: such a mark goes out again after the next `Ready`.
 */
export class ReadReports {
  readonly #post: (mark: ReadMark) => Promise<void>;
  /** The furthest position the engine is known to have, by `keyOf`. */
  readonly #known = new Map<string, number>();
  readonly #waiting = new Map<string, ReadMark>();
  /** Marks that wait for the next connection. */
  readonly #failed = new Map<string, ReadMark>();
  #sending: ReadMark | null = null;
  #timer: number | undefined;
  /** Whether the engine is connected and, as far as known, takes marks. */
  #open = false;
  /** Whether the page is going, so what waits goes out without delay. */
  #flushing = false;
  /** Counts connections: a request may outlive the one it began on. */
  #connection = 0;

  constructor(post: (mark: ReadMark) => Promise<void>) {
    this.#post = post;
  }

  /** Tells the engine of `mark` soon, unless it knows or is being told. */
  add(mark: ReadMark): void {
    const key = keyOf(mark);
    const position = positionOf(mark);
    const sending = this.#sending;
    if (
      position <= (this.#known.get(key) ?? 0) ||
      (sending !== null &&
        keyOf(sending) === key &&
        position <= positionOf(sending))
    ) {
      return;
    }
    const waiting = this.#waiting.get(key);
    if (waiting === undefined || position > positionOf(waiting)) {
      this.#waiting.set(key, mark);
    }
    this.#failed.delete(key);
    this.#schedule();
  }

  /** The engine has `mark`, whichever device it is from. */
  covered(mark: ReadMark): void {
    const key = keyOf(mark);
    const position = positionOf(mark);
    if (position <= (this.#known.get(key) ?? 0)) return;
    this.#known.set(key, position);
    for (const marks of [this.#waiting, this.#failed]) {
      const own = marks.get(key);
      if (own !== undefined && positionOf(own) <= position) marks.delete(key);
    }
  }

  /**
   * Sends what waits right away, one by one, also once `closed`: the page
   * may stop at any moment, and it was read before.
   */
  flush(): void {
    if (!this.#open) return;
    window.clearTimeout(this.#timer);
    this.#timer = undefined;
    this.#flushing = true;
    this.#schedule();
  }

  /** The engine is ready. It may be another version than before. */
  opened(): void {
    this.#open = true;
    this.#flushing = false;
    this.#connection += 1;
    for (const [key, mark] of this.#failed) this.#waiting.set(key, mark);
    this.#failed.clear();
    this.#schedule();
  }

  closed(): void {
    this.#open = false;
    window.clearTimeout(this.#timer);
    this.#timer = undefined;
  }

  /** Forgets every mark, with the pairing or the log they belong to. */
  clear(): void {
    this.#known.clear();
    this.#waiting.clear();
    this.#failed.clear();
    this.#sending = null;
    this.#flushing = false;
    window.clearTimeout(this.#timer);
    this.#timer = undefined;
  }

  #schedule(): void {
    if (this.#sending !== null) return;
    if (this.#waiting.size === 0) {
      this.#flushing = false;
    } else if (this.#flushing) {
      void this.#send();
    } else if (this.#open) {
      this.#timer ??= window.setTimeout(() => {
        this.#timer = undefined;
        void this.#send();
      }, READ_DELAY_MS);
    }
  }

  async #send(): Promise<void> {
    const [next] = this.#waiting;
    if (next === undefined) return;
    const [key, mark] = next;
    const connection = this.#connection;
    this.#waiting.delete(key);
    this.#sending = mark;
    const error = await this.#post(mark).then(
      () => null,
      (reason: unknown) => reason,
    );
    // Cleared meanwhile: the mark is of another pairing or log.
    if (this.#sending !== mark) return;
    this.#sending = null;
    if (error === null) {
      this.covered(mark);
    } else {
      this.#refused(key, mark, error, connection === this.#connection);
    }
    this.#schedule();
  }

  /** Keeps `mark` for later, unless the engine will never take it. */
  #refused(
    key: string,
    mark: ReadMark,
    error: unknown,
    connected: boolean,
  ): void {
    const status = error instanceof RequestError ? error.status : 0;
    const missing = status === 404 || status === 405;
    if (
      !missing &&
      status >= 400 &&
      status < 500 &&
      status !== 408 &&
      status !== 429
    ) {
      // The chat or room is gone.
      return;
    }
    this.#flushing = false;
    if (missing && connected) this.closed();
    // A later mark took its place, or the engine has it after all.
    if (
      this.#waiting.has(key) ||
      positionOf(mark) <= (this.#known.get(key) ?? 0)
    ) {
      return;
    }
    // On a connection made since, its turn to go out again has come.
    (connected ? this.#failed : this.#waiting).set(key, mark);
  }
}
