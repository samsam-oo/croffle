/**
 * The coding sessions this page knows (ADR 0436), kept apart from React so
 * that only what shows a changed one renders. The engine says that there is
 * news, never what: the list is then read again, not more than once a second.
 * A failed read keeps what is known.
 */
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { watch } from "../connection/changes";
import { RequestError } from "../connection/http";
import { listWork, readBody } from "./api";
import { loadSeen, saveSeen } from "./seen";
import { isOver, type Body, type Work } from "./work";

/** Shortest time between two reads of the same thing. */
export const PACE_MS = 1000;
/** First wait before what could not be read is asked for again. */
export const RETRY_MS = 5000;
const MAX_RETRY_MS = 5 * 60_000;
/** How long the end of a session that nobody looked at shows over a chat. */
const FRESH_MS = 24 * 60 * 60_000;
/** Bodies never change, and the largest has 24 KiB. */
const MAX_BODIES = 60;

/**
 * Runs `read` when asked to, one at a time and not more than once in
 * `PACE_MS`, and after a failure again by itself, ever less often. Whatever is
 * asked for meanwhile is one more run after it.
 */
export function paced(
  read: (signal: AbortSignal) => Promise<unknown>,
  signal: AbortSignal,
): () => void {
  let timer: number | undefined;
  let running = false;
  let again = false;
  let failures = 0;
  let last = Number.NEGATIVE_INFINITY;
  const run = () => {
    window.clearTimeout(timer);
    timer = undefined;
    running = true;
    again = false;
    last = Date.now();
    read(signal).then(
      () => {
        running = false;
        failures = 0;
        if (again) ask();
      },
      (error: unknown) => {
        running = false;
        const status = error instanceof RequestError ? error.status : 0;
        // Refused for good, such as for one that is gone.
        if (signal.aborted || (status >= 400 && status < 500 && status !== 429))
          return;
        wait(Math.min(RETRY_MS * 2 ** failures, MAX_RETRY_MS));
        failures += 1;
      },
    );
  };
  const wait = (ms: number) => {
    window.clearTimeout(timer);
    timer = window.setTimeout(run, ms);
  };
  const ask = () => {
    if (signal.aborted) return;
    if (running) {
      again = true;
      return;
    }
    const left = last + PACE_MS - Date.now();
    if (left <= 0) run();
    else if (timer === undefined || failures > 0) wait(left);
  };
  signal.addEventListener("abort", () => {
    window.clearTimeout(timer);
  });
  return ask;
}

const NONE: readonly Work[] = [];
const NO_COUNTS: ReadonlyMap<number, number> = new Map();
const NO_WAITING: ReadonlyMap<number, "waiting" | "asking"> = new Map();

function sameMap<Key, Value>(
  a: ReadonlyMap<Key, Value>,
  b: ReadonlyMap<Key, Value>,
): boolean {
  return a.size === b.size && [...a].every(([key, n]) => b.get(key) === n);
}

const token = ({ id, startedAtMs }: Work) =>
  `${String(id)}:${String(startedAtMs)}`;

export class WorkStore {
  readonly key: string;
  /** When the user last decided something, which may open the next request. */
  decidedAt = -Infinity;
  readonly #listeners = new Set<() => void>();
  #works = NONE;
  /** There are older ones than those held. */
  #more = false;
  /** How many of the newest are read each time. */
  #wanted = 1;
  /** What `chat` answered, until the list changes. */
  #chats = new Map<number, readonly Work[]>();
  #counts = NO_COUNTS;
  #waiting = NO_WAITING;
  #ask: (() => void) | null = null;
  /** Ended ones the user looked at on this device. */
  #seen = loadSeen();
  readonly #bodies = new Map<string, Promise<Body>>();

  constructor(key: string) {
    this.key = key;
  }

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  /** All known ones, as the engine orders them; the same until one changes. */
  readonly all = (): readonly Work[] => this.#works;
  readonly more = (): boolean => this.#more;
  /** How many are at work in each chat. */
  readonly counts = (): ReadonlyMap<number, number> => this.#counts;
  /** The chats with one that waits for the user, and for what. */
  readonly waiting = (): ReadonlyMap<number, "waiting" | "asking"> =>
    this.#waiting;

  work(id: number): Work | undefined {
    return this.#works.find((work) => work.id === id);
  }

  /**
   * What the chat `chatId` has to show: those that wait or are at work, then
   * those that ended lately and were not looked at yet.
   */
  chat(chatId: number): readonly Work[] {
    let works = this.#chats.get(chatId);
    if (works === undefined) {
      works = this.#works.filter(
        (work) =>
          work.chats.includes(chatId) &&
          (!isOver(work.state) ||
            (Date.now() - work.startedAtMs - work.elapsedMs < FRESH_MS &&
              !this.#seen.has(token(work)))),
      );
      if (works.length === 0) works = NONE;
      this.#chats.set(chatId, works);
    }
    return works;
  }

  /** Follows a connection to an engine that has them, until it ends. */
  connect(): () => void {
    const connection = new AbortController();
    const ask = paced((signal) => this.#load(signal), connection.signal);
    this.#ask = ask;
    const unwatch = watch(this.key, [RpcMethod.ACP_LIST], ask);
    ask();
    return () => {
      connection.abort();
      unwatch();
      if (this.#ask === ask) this.#ask = null;
    };
  }

  /** Reads the list again soon, as after what the user did. */
  refresh(): void {
    this.#ask?.();
  }

  /** Also reads the ones before those held. */
  loadMore(): void {
    if (!this.#more) return;
    this.#wanted += 1;
    this.#ask?.();
  }

  async #load(signal: AbortSignal): Promise<void> {
    const works = new Map<number, Work>();
    let more = true;
    for (let page = 0; more && page < this.#wanted; page += 1) {
      const answer = await listWork(this.key, works.size, signal);
      for (const work of answer.works) works.set(work.id, work);
      more = answer.more && answer.works.length > 0;
    }
    if (signal.aborted) return;
    this.#works = works.size === 0 ? NONE : [...works.values()];
    this.#more = more;
    this.#publish();
  }

  /** One session as just read by itself, which may be newer than the list. */
  told(work: Work): void {
    const held = this.work(work.id);
    if (
      held === undefined ||
      (held.state === work.state &&
        held.needsUser === work.needsUser &&
        held.canInstruct === work.canInstruct)
    ) {
      return;
    }
    this.#works = this.#works.map((one) => (one.id === work.id ? work : one));
    this.#publish();
  }

  /** What session `id` waited for is settled; the next read says the rest. */
  settled(id: number): void {
    this.decidedAt = Date.now();
    const held = this.work(id);
    if (held?.needsUser === true) {
      this.told({ ...held, state: "running", needsUser: false });
    }
  }

  /** The user looked at the end of `work`. */
  see(work: Work): void {
    if (!isOver(work.state) || this.#seen.has(token(work))) return;
    this.#seen = new Set([...this.#seen, token(work)]);
    saveSeen(this.#seen);
    this.#publish();
  }

  /** The body of a step, read once. */
  body(workId: number, stepId: number): Promise<Body> {
    const at = `${String(workId)}:${String(stepId)}`;
    let body = this.#bodies.get(at);
    if (body === undefined) {
      body = readBody(this.key, workId, stepId, new AbortController().signal);
      body.catch(() => {
        this.#bodies.delete(at);
      });
    }
    // The one used last is the last to go.
    this.#bodies.delete(at);
    this.#bodies.set(at, body);
    for (const key of this.#bodies.keys()) {
      if (this.#bodies.size <= MAX_BODIES) break;
      this.#bodies.delete(key);
    }
    return body;
  }

  #publish(): void {
    this.#chats = new Map();
    const counts = new Map<number, number>();
    const waiting = new Map<number, "waiting" | "asking">();
    for (const work of this.#works) {
      if (isOver(work.state)) continue;
      for (const chat of work.chats) {
        if (!work.needsUser) counts.set(chat, (counts.get(chat) ?? 0) + 1);
        else if (work.state === "approval") waiting.set(chat, "waiting");
        else if (!waiting.has(chat)) waiting.set(chat, "asking");
      }
    }
    if (!sameMap(counts, this.#counts)) this.#counts = counts;
    if (!sameMap(waiting, this.#waiting)) this.#waiting = waiting;
    for (const listener of this.#listeners) listener();
  }
}
