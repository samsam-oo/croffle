/** Typed RPC for the background commands of this account (ADR 0366). */
import {
  count,
  flag,
  id,
  invalid,
  list,
  record,
  request,
  text,
  type Json,
} from "../connection/http";
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { hasEnded, isJobState, type Job } from "./jobs";

const LIMIT_MS = 15_000;
/** Stopping waits for the node, for which the engine has its own limit. */
const STOP_LIMIT_MS = 30_000;

export interface JobList {
  /** The answer is at least as new as this event. */
  readonly cursor: bigint;
  readonly jobs: readonly Job[];
  /** The engine has coding sessions (features/work); absent from older ones. */
  readonly coding: boolean;
}

export interface JobLog {
  readonly job: Job;
  readonly command: string;
  /** Null when there is none to show; `withheld` and `online` tell why. */
  readonly output: string | null;
  /** Older output was left out. */
  readonly cut: boolean;
  /** It looks like a credential, so the engine keeps it back. */
  readonly withheld: boolean;
  /** Whether the node can be asked now. */
  readonly online: boolean;
}

function int64(value: Json | undefined): bigint {
  if (typeof value !== "bigint" || value < 0n) throw invalid();
  return value;
}

function job(value: Json | undefined): Job {
  const fields = record(value ?? null);
  const state = fields["state"];
  if (!isJobState(state)) throw invalid();
  const ended = fields["ended_at_ms"] ?? null;
  const name = text(fields["name"]);
  return {
    id: id(fields["id"]),
    sessionId: int64(fields["session_id"]),
    botId: int64(fields["bot_id"]),
    state,
    name: name === "" ? null : name,
    startedAtMs: count(fields["started_at_ms"]),
    endedAtMs: ended === null || !hasEnded(state) ? null : count(ended),
  };
}

/** What runs in all chats, or the newest commands of the chat `sessionId`. */
export async function listJobs(
  key: string,
  sessionId: bigint | null,
  signal: AbortSignal,
): Promise<JobList> {
  const query =
    sessionId === null ? undefined : { session_id: String(sessionId) };
  const fields = record(
    await request(RpcMethod.JOBS_LIST, key, query, undefined, LIMIT_MS, signal),
  );
  return {
    cursor: int64(fields["cursor"]),
    jobs: list(fields["jobs"] ?? null).map(job),
    coding: flag(fields["acp"] ?? false),
  };
}

export async function readJob(
  key: string,
  jobId: number,
  signal: AbortSignal,
): Promise<JobLog> {
  const fields = record(
    await request(
      RpcMethod.JOB_GET,
      key,
      undefined,
      undefined,
      LIMIT_MS,
      signal,
      { target: BigInt(jobId) },
    ),
  );
  const output = fields["output"] ?? null;
  return {
    job: job(fields["job"]),
    command: text(fields["command"]),
    output: output === null ? null : text(output),
    cut: flag(fields["cut"]),
    withheld: flag(fields["withheld"]),
    online: flag(fields["online"]),
  };
}

export async function stopJob(key: string, jobId: number): Promise<Job> {
  return job(
    await request(
      RpcMethod.JOB_STOP,
      key,
      {},
      undefined,
      STOP_LIMIT_MS,
      undefined,
      { target: BigInt(jobId) },
    ),
  );
}
