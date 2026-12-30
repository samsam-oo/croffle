/**
 * Background commands (`/job`, ADR 0366), which the app calls tasks: what the
 * engine tells of them in its events and its API.
 */

export type JobState =
  "running" | "stopping" | "succeeded" | "failed" | "stopped" | "lost";

export interface Job {
  readonly id: number;
  /** The chat its bot started it in. */
  readonly sessionId: bigint;
  readonly botId: bigint;
  readonly state: JobState;
  /**
   * What the bot called it or how the command starts: untrusted text. Null
   * while only an event without a name told of it.
   */
  readonly name: string | null;
  readonly startedAtMs: number;
  /** Null while it runs, or when nobody knows. */
  readonly endedAtMs: number | null;
}

/** How far each state is: a command never goes back to an earlier one. */
const PROGRESS: Readonly<Record<JobState, 0 | 1 | 2>> = {
  running: 0,
  stopping: 1,
  succeeded: 2,
  failed: 2,
  stopped: 2,
  lost: 2,
};

export function isJobState(value: unknown): value is JobState {
  return typeof value === "string" && Object.hasOwn(PROGRESS, value);
}

export function progress(state: JobState): number {
  return PROGRESS[state];
}

export function hasEnded(state: JobState): boolean {
  return PROGRESS[state] === 2;
}

/** How long an ended command took, or null when that is not known. */
export function tookMs({
  startedAtMs,
  endedAtMs,
}: Pick<Job, "startedAtMs" | "endedAtMs">): number | null {
  return endedAtMs === null ? null : Math.max(0, endedAtMs - startedAtMs);
}

/** What a `job_state` event tells; who and where is in the event itself. */
export type JobNews = Omit<Job, "sessionId" | "botId">;

function isTime(value: unknown): value is number {
  return Number.isSafeInteger(value) && Number(value) >= 0;
}

/** The text of a `job_state` event, or null if this app cannot read it. */
export function parseJobState(text: string): JobNews | null {
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch {
    return null;
  }
  if (typeof value !== "object" || value === null) return null;
  const { id, state, name, started, ended } = value as Readonly<
    Record<string, unknown>
  >;
  if (
    !Number.isSafeInteger(id) ||
    Number(id) <= 0 ||
    !isJobState(state) ||
    !isTime(started)
  ) {
    return null;
  }
  return {
    id: Number(id),
    state,
    name: typeof name === "string" && name !== "" ? name : null,
    startedAtMs: started,
    endedAtMs: hasEnded(state) && isTime(ended) ? ended : null,
  };
}

const DONE: Readonly<Record<string, JobState>> = {
  succeeded: "succeeded",
  failed: "failed",
  "was stopped": "stopped",
  "was lost": "lost",
};

/** The text of a `job_done` event, or null if this app cannot read it. */
export function parseJobDone(
  text: string,
): { readonly id: number; readonly state: JobState } | null {
  const [, digits, outcome = ""] =
    /^Background command ([1-9]\d{0,15}) (.+)$/u.exec(text) ?? [];
  const id = Number(digits);
  const state = Object.hasOwn(DONE, outcome) ? DONE[outcome] : undefined;
  return state === undefined || !Number.isSafeInteger(id)
    ? null
    : { id, state };
}
