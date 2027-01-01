/**
 * What friend and group chats show while it happens: who is typing, the
 * answers their bots are writing, and how far each person has read. In the
 * memory of this page only.
 */
import type { RoomSignal, WorkStatus } from "../connection";
import { bytes } from "./types";

/** How long someone who stopped still shows as typing. */
export const TYPING_MS = 5000;
/** Shortest time between two signals that the user here is typing. */
export const TYPING_PACE_MS = 3000;
/** Longest wait for the next part of an answer before what shows goes. */
export const SILENT_MS = 15_000;

/** One thing the bot did or does for an answer, without what it was about. */
export interface LiveStep {
  /** Counts from 1 within the answer. */
  readonly call: number;
  /** The kind of tool, as in "/web". */
  readonly tool: string;
  readonly status: WorkStatus;
}

/** The answer a bot of the user here is writing to the post `question`. */
export interface LiveAnswer {
  readonly question: string;
  /** Whose bot it is, and its number there. */
  readonly author: string;
  readonly bot: number;
  /** All of it so far; null while only that it answers is known. */
  readonly text: string | null;
  /** In the order they began; without those this page missed. */
  readonly steps: readonly LiveStep[];
}

/** What goes on in one room. */
export interface RoomNow {
  /** Account IDs, who began first first. */
  readonly typing: readonly string[];
  readonly answers: readonly LiveAnswer[];
  /** By account ID, the number of the last entry each person has read. */
  readonly reads: ReadonlyMap<string, number>;
}

export const QUIET: RoomNow = { typing: [], answers: [], reads: new Map() };

const sameAnswer = (
  a: Pick<LiveAnswer, "question" | "author" | "bot">,
  b: Pick<LiveAnswer, "question" | "author" | "bot">,
) => a.question === b.question && a.author === b.author && a.bot === b.bot;

/** An external store by room, which changes the object of a room it is about. */
export class LiveRooms {
  readonly #rooms = new Map<string, RoomNow>();
  /** Until when something shows without another signal, by what it is. */
  readonly #timers = new Map<string, number>();
  readonly #listeners = new Set<() => void>();

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  readonly of = (room: string): RoomNow => this.#rooms.get(room) ?? QUIET;

  /** Null: some may have been missed, so only what was read is still true. */
  readonly hear = (signal: RoomSignal | null): void => {
    if (signal === null) {
      for (const timer of this.#timers.values()) window.clearTimeout(timer);
      this.#timers.clear();
      for (const [room, { typing, answers }] of this.#rooms) {
        if (typing.length + answers.length > 0) {
          this.#change(room, { typing: [], answers: [] });
        }
      }
      return;
    }
    const { room, author } = signal;
    const now = this.of(room);
    switch (signal.kind) {
      case "typing":
        this.#expire(`typing:${room}:${author}`, TYPING_MS, () => {
          this.#stop(room, author);
        });
        if (!now.typing.includes(author)) {
          this.#change(room, { typing: [...now.typing, author] });
        }
        return;
      case "read":
        if (signal.seq > (now.reads.get(author) ?? 0)) {
          this.#change(room, {
            reads: new Map(now.reads).set(author, signal.seq),
          });
        }
        return;
      case "gone":
        this.#drop(room, signal);
        return;
      case "part": {
        const { question, bot, at, text } = signal;
        const known = now.answers.find((answer) => sameAnswer(answer, signal));
        const before = at === 0 ? "" : (known?.text ?? null);
        // A part that does not follow the last one: some of it is missing,
        // and the whole comes as a post.
        const whole =
          before !== null && bytes(before) === at && at + text.length > 0
            ? before + text
            : null;
        this.#write(room, {
          question,
          author,
          bot,
          text: whole,
          steps: known?.steps ?? [],
        });
        return;
      }
      case "work": {
        const { question, bot, call, tool, status } = signal;
        const known = now.answers.find((answer) => sameAnswer(answer, signal));
        const steps = known?.steps ?? [];
        const step = { call, tool, status };
        this.#write(room, {
          question,
          author,
          bot,
          text: known?.text ?? null,
          steps: steps.some((other) => other.call === call)
            ? steps.map((other) => (other.call === call ? step : other))
            : [...steps, step],
        });
      }
    }
  };

  /** `author`, or with `question` their bot, just posted in the room. */
  posted(room: string, author: string, question?: string): void {
    if (question === undefined) {
      this.#stop(room, author);
      return;
    }
    for (const answer of this.of(room).answers) {
      if (answer.question === question) this.#drop(room, answer);
    }
  }

  /** What is known now of an answer, which goes unless more comes of it. */
  #write(room: string, answer: LiveAnswer): void {
    this.#expire(this.#nameOf(room, answer), SILENT_MS, () => {
      this.#drop(room, answer);
    });
    const { answers } = this.of(room);
    const at = answers.findIndex((other) => sameAnswer(other, answer));
    this.#change(room, {
      answers: at === -1 ? [...answers, answer] : answers.with(at, answer),
    });
  }

  #nameOf(
    room: string,
    { question, author, bot }: Pick<LiveAnswer, "question" | "author" | "bot">,
  ): string {
    return `answer:${room}:${question}:${author}:${String(bot)}`;
  }

  #stop(room: string, author: string): void {
    this.#clear(`typing:${room}:${author}`);
    const { typing } = this.of(room);
    if (typing.includes(author)) {
      this.#change(room, { typing: typing.filter((id) => id !== author) });
    }
  }

  #drop(
    room: string,
    gone: Pick<LiveAnswer, "question" | "author" | "bot">,
  ): void {
    this.#clear(this.#nameOf(room, gone));
    const { answers } = this.of(room);
    const left = answers.filter((answer) => !sameAnswer(answer, gone));
    if (left.length < answers.length) this.#change(room, { answers: left });
  }

  #clear(name: string): void {
    window.clearTimeout(this.#timers.get(name));
    this.#timers.delete(name);
  }

  #expire(name: string, ms: number, done: () => void): void {
    this.#clear(name);
    this.#timers.set(name, window.setTimeout(done, ms));
  }

  #change(room: string, change: Partial<RoomNow>): void {
    this.#rooms.set(room, { ...this.of(room), ...change });
    for (const listener of this.#listeners) listener();
  }
}
