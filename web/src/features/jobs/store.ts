/**
 * The background commands this page knows (ADR 0366), kept apart from React
 * so that only what shows a changed one renders. The engine is asked once per
 * connection for what runs and once for each chat that is opened; events keep
 * both up to date. Failed reads keep the last known commands.
 */
import type { ChatEvent } from "../connection";
import { RequestError } from "../connection/http";
import { listJobs, readJob, stopJob, type JobList, type JobLog } from "./api";
import { hasEnded, parseJobState, progress, type Job } from "./jobs";

/** First wait before a list that could not be loaded is asked for again. */
export const RETRY_MS = 5000;
const MAX_RETRY_MS = 5 * 60_000;

interface Held {
  readonly job: Job;
  /** The newest event or answer that told of it. */
  readonly seen: bigint;
}

interface Load {
  readonly failures: number;
  /** While it waits to be asked for again. */
  readonly timer: number | undefined;
}

const NONE: readonly Job[] = [];
export const NO_COUNTS: ReadonlyMap<bigint, number> = new Map();

function sameCounts(
  a: ReadonlyMap<bigint, number>,
  b: ReadonlyMap<bigint, number>,
): boolean {
  return a.size === b.size && [...a].every(([key, n]) => b.get(key) === n);
}

export class JobStore {
  readonly #key: string;
  readonly #listeners = new Set<() => void>();
  readonly #jobs = new Map<number, Held>();
  /** What `chat` answered, until one of its commands changes. */
  readonly #chats = new Map<bigint, readonly Job[]>();
  #counts = NO_COUNTS;
  #coding = false;
  #running = NONE;
  /** Generation of the event log that the cursors here belong to. */
  #log = 0;
  /** Newest event taken. */
  #taken = 0n;
  /** Newest answer about what runs in all chats. */
  #listed = -1n;
  /**
   * When a chat last lost its older events (`chat_rewound`). What they told of
   * commands, which go on, may never have come here: only an answer from
   * later does.
   */
  #rewritten = -1n;
  /** Ends with the connection. */
  #connection: AbortController | null = null;
  /** Whether that connection answered what runs. */
  #ready = false;
  /** Lists being loaded: of a chat, or null for what runs everywhere. */
  readonly #loads = new Map<bigint | null, Load>();
  /** Chats on the page, by how often. */
  readonly #open = new Map<bigint, number>();
  /** Chats whose list this connection loaded. */
  readonly #loaded = new Set<bigint>();
  /** Commands without a name that a list was asked for already. */
  readonly #sought = new Set<number>();
  /** Commands being asked to stop. */
  readonly #stopping = new Set<number>();

  constructor(key: string) {
    this.#key = key;
  }

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  /** Running commands by chat; the same map until a number changes. */
  readonly counts = (): ReadonlyMap<bigint, number> => this.#counts;

  /** Whether the engine last connected to has coding sessions. */
  readonly coding = (): boolean => this.#coding;

  /** Known commands of a chat, oldest first; the same until one changes. */
  chat(sessionId: bigint): readonly Job[] {
    let jobs = this.#chats.get(sessionId);
    if (jobs === undefined) {
      jobs = [...this.#jobs.values()]
        .map(({ job }) => job)
        .filter((job) => job.sessionId === sessionId)
        .sort((a, b) => a.startedAtMs - b.startedAtMs || a.id - b.id);
      if (jobs.length === 0) jobs = NONE;
      this.#chats.set(sessionId, jobs);
    }
    return jobs;
  }

  /** What runs in any chat, newest first; the same until one changes. */
  readonly running = (): readonly Job[] => this.#running;

  job(id: number): Job | undefined {
    return this.#jobs.get(id)?.job;
  }

  /** Whether `id` was asked to stop here and that is not answered yet. */
  isStopping(id: number): boolean {
    return this.#stopping.has(id);
  }

  /** Takes what is new in the `events` of the log's generation `log`. */
  take(events: readonly ChatEvent[], log: number): void {
    if (log !== this.#log) {
      this.#log = log;
      this.#taken = 0n;
      this.#listed = -1n;
      this.#rewritten = -1n;
      this.#jobs.clear();
      this.#chats.clear();
      this.#sought.clear();
    }
    const from =
      events.findLastIndex(({ cursor }) => cursor <= this.#taken) + 1;
    for (const event of events.slice(from)) {
      if (event.kind === "job_state") {
        this.#hear(event);
      } else if (
        (event.kind === "chat_rewound" || event.kind === "chat_restored") &&
        event.cursor > this.#listed
      ) {
        this.#rewritten = event.cursor;
        this.#load(null);
      }
    }
    this.#taken = events.at(-1)?.cursor ?? this.#taken;
    this.#seekNames();
    this.#publish();
  }

  #hear({ cursor, sessionId, botId, text }: ChatEvent): void {
    const news = parseJobState(text);
    if (news === null) return;
    // An old event replayed: what still ran is in the newer answer.
    if (
      cursor <= this.#listed &&
      !hasEnded(news.state) &&
      !this.#jobs.has(news.id)
    ) {
      return;
    }
    this.#merge({ ...news, sessionId, botId }, cursor);
  }

  /** Adds what `job` tells, as of `seen`, to what is known of it. */
  #merge(job: Job, seen: bigint): void {
    const held = this.#jobs.get(job.id);
    if (held === undefined) {
      this.#jobs.set(job.id, { job, seen });
      this.#chats.delete(job.sessionId);
      return;
    }
    const known = held.job;
    const newer =
      progress(job.state) > progress(known.state) ||
      (job.state !== known.state &&
        progress(job.state) === progress(known.state) &&
        seen > held.seen);
    const next: Job = {
      ...known,
      state: newer ? job.state : known.state,
      endedAtMs: newer ? job.endedAtMs : known.endedAtMs,
      name: known.name ?? job.name,
    };
    const changed =
      next.state !== known.state ||
      next.endedAtMs !== known.endedAtMs ||
      next.name !== known.name;
    this.#jobs.set(job.id, {
      job: changed ? next : known,
      seen: seen > held.seen ? seen : held.seen,
    });
    if (changed) this.#chats.delete(known.sessionId);
  }

  /** Follows a new connection until the returned function ends it. */
  connect(): () => void {
    const connection = new AbortController();
    this.#connection = connection;
    this.#ready = false;
    this.#loaded.clear();
    this.#sought.clear();
    this.#load(null);
    this.#publish();
    return () => {
      connection.abort();
      for (const { timer } of this.#loads.values()) clearTimeout(timer);
      this.#loads.clear();
      if (this.#connection === connection) this.#connection = null;
    };
  }

  /** Keeps the list of a chat on the page until the returned function. */
  open(sessionId: bigint): () => void {
    this.#open.set(sessionId, (this.#open.get(sessionId) ?? 0) + 1);
    this.#loadOpen();
    return () => {
      const left = (this.#open.get(sessionId) ?? 1) - 1;
      if (left === 0) this.#open.delete(sessionId);
      else this.#open.set(sessionId, left);
    };
  }

  #loadOpen(): void {
    if (!this.#ready) return;
    for (const sessionId of this.#open.keys()) {
      if (!this.#loaded.has(sessionId)) this.#load(sessionId);
    }
    this.#seekNames();
  }

  /** Loads a list again for commands that only an event without a name told of. */
  #seekNames(): void {
    if (!this.#ready) return;
    for (const { job } of this.#jobs.values()) {
      if (job.name !== null || this.#sought.has(job.id)) continue;
      const list = hasEnded(job.state) ? job.sessionId : null;
      if (list !== null && !this.#open.has(list)) continue;
      // One being loaded may be from before this one; what it lacks is
      // looked for again after it.
      if (this.#loads.has(list)) continue;
      this.#sought.add(job.id);
      this.#load(list);
    }
  }

  #load(list: bigint | null): void {
    const connection = this.#connection;
    if (connection === null) return;
    const load = this.#loads.get(list);
    if (load !== undefined && load.timer === undefined) return;
    clearTimeout(load?.timer);
    const failures = load?.failures ?? 0;
    this.#loads.set(list, { failures, timer: undefined });
    const { signal } = connection;
    listJobs(this.#key, list, signal).then(
      (answer) => {
        if (signal.aborted) return;
        this.#loads.delete(list);
        this.#answer(list, answer);
      },
      (error: unknown) => {
        if (signal.aborted) return;
        this.#loads.delete(list);
        this.#fail(list, failures, error);
      },
    );
  }

  #answer(list: bigint | null, { cursor, jobs, coding }: JobList): void {
    if (list === null) {
      this.#coding = coding;
      const running = new Set(jobs.map(({ id }) => id));
      for (const [id, { job, seen }] of this.#jobs) {
        // It ended while no event could tell so here.
        if (!hasEnded(job.state) && !running.has(id) && seen <= cursor) {
          this.#jobs.delete(id);
          this.#chats.delete(job.sessionId);
        }
      }
      this.#listed = cursor;
      this.#ready = true;
      if (cursor < this.#rewritten) this.#load(null);
    } else {
      this.#loaded.add(list);
    }
    for (const job of jobs) {
      // An answer from before the newest one about what runs.
      if (
        !this.#jobs.has(job.id) &&
        !hasEnded(job.state) &&
        cursor < this.#listed
      ) {
        continue;
      }
      this.#merge(job, cursor);
    }
    this.#loadOpen();
    this.#publish();
  }

  #fail(list: bigint | null, failures: number, error: unknown): void {
    const status = error instanceof RequestError ? error.status : 0;
    // Refused for good, such as for a chat that is gone.
    if (status >= 400 && status < 500 && status !== 429) return;
    this.#loads.set(list, {
      failures: failures + 1,
      timer: window.setTimeout(
        () => {
          this.#load(list);
        },
        Math.min(RETRY_MS * 2 ** failures, MAX_RETRY_MS),
      ),
    });
  }

  /** The command with its latest output. Rejects as `request` does. */
  async read(id: number, signal: AbortSignal): Promise<JobLog> {
    const log = await readJob(this.#key, id, signal);
    this.#told(log.job);
    return log;
  }

  /** Rejects as `request` does. One already asked for is not asked again. */
  async stop(id: number): Promise<void> {
    if (this.#stopping.has(id)) return;
    this.#stopping.add(id);
    this.#publish();
    try {
      this.#told(await stopJob(this.#key, id));
    } finally {
      this.#stopping.delete(id);
      this.#publish();
    }
  }

  /** An answer about one command, which has no cursor of its own. */
  #told(job: Job): void {
    const held = this.#jobs.get(job.id);
    // One that is not known to run ended meanwhile, or a list will tell.
    if (held === undefined && !hasEnded(job.state)) return;
    this.#merge(job, held?.seen ?? 0n);
    this.#publish();
  }

  #publish(): void {
    const counts = new Map<bigint, number>();
    for (const { job } of this.#jobs.values()) {
      if (!hasEnded(job.state)) {
        counts.set(job.sessionId, (counts.get(job.sessionId) ?? 0) + 1);
      }
    }
    if (!sameCounts(counts, this.#counts)) this.#counts = counts;
    const running = [...this.#jobs.values()]
      .map(({ job }) => job)
      .filter(({ state }) => !hasEnded(state))
      .sort((a, b) => b.startedAtMs - a.startedAtMs || b.id - a.id);
    if (
      running.length !== this.#running.length ||
      running.some((job, index) => job !== this.#running[index])
    ) {
      this.#running = running;
    }
    for (const listener of this.#listeners) listener();
  }
}
