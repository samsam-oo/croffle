/**
 * Schedule RPC methods: every schedule of the account, and what this device may do
 * with one (ADR 0330). The engine works out all due times; nothing here does.
 */
import {
  RequestError,
  count,
  flag,
  id,
  invalid,
  list,
  record,
  request,
  text,
  type Body,
  type Json,
} from "../connection/http";
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { MAX_TIME_MS } from "../connection/protocol";

export { RequestError };

const LIMIT_MS = 15_000;
/** Up to 64 schedules in each of many chats, each with up to 2 KiB of text. */
const MAX_BYTES = 32 * 1024 * 1024;
/** The runs the engine keeps of one schedule. */
const MAX_RUNS = 20;
const LOCAL_TIME = /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d$/;
const CODE = /^[a-z][a-z0-9_]{0,63}$/;

const KINDS = ["reminder", "prompt"] as const;
const REPEATS = [
  "once",
  "daily",
  "weekdays",
  "weekly",
  "interval",
  "cron",
] as const;
const OUTCOMES = ["running", "waiting", "done", "failed", "stopped"] as const;

export interface Run {
  readonly id: number;
  /** When it started. */
  readonly at_ms: number;
  /** The chat it ran in, and its first event there. */
  readonly session_id: number;
  readonly cursor: number;
  /** `waiting` runs too, but waits for an approval. */
  readonly outcome: (typeof OUTCOMES)[number];
  /** The fault code of a failed one; it may have none. */
  readonly fault: string;
  /** Asked for with Run now. */
  readonly manual: boolean;
}

export interface Schedule {
  readonly id: number;
  readonly kind: (typeof KINDS)[number];
  readonly text: string;
  /** When it is due next, as local time in `zone`: `YYYY-MM-DDTHH:MM:SS`. */
  readonly at: string;
  readonly zone: string;
  readonly repeat: (typeof REPEATS)[number];
  /** Null unless it repeats at an interval. */
  readonly every_seconds: number | null;
  /** Null unless it repeats by a cron expression. */
  readonly cron: string | null;
  readonly new_chat: boolean;
  /** The bot that runs it. */
  readonly bot_id: number;
  /** Its home chat. */
  readonly session_id: number;
  /** Set when the home chat is one of Discord or Slack, which no list shows. */
  readonly channel: {
    readonly provider: string;
    readonly name: string;
  } | null;
  readonly due_at_ms: number;
  readonly paused: boolean;
  /** Run now was asked for and has not started yet. */
  readonly requested: boolean;
  /** Changes with every edit. */
  readonly revision: number;
  readonly last_run: Run | null;
}

/** When to run; the first run is the first match from now on. */
export type Timing =
  | { readonly repeat: "once"; readonly at: string; readonly zone: string }
  | {
      readonly repeat: "daily" | "weekdays";
      readonly time: string;
      readonly zone: string;
    }
  | {
      readonly repeat: "weekly";
      /** 1 for Monday to 7 for Sunday. */
      readonly weekday: number;
      readonly time: string;
      readonly zone: string;
    };

function oneOf<T extends string>(
  value: Json | undefined,
  known: readonly T[],
): T {
  const found = known.find((entry) => entry === value);
  if (found === undefined) throw invalid();
  return found;
}

function filled(value: Json | undefined): string {
  const found = text(value);
  if (found.trim() === "") throw invalid();
  return found;
}

function time(value: Json | undefined): number {
  const found = count(value);
  if (BigInt(found) > MAX_TIME_MS) throw invalid();
  return found;
}

function run(value: Json): Run {
  const fields = record(value);
  const outcome = oneOf(fields["outcome"], OUTCOMES);
  const fault = outcome === "failed" ? text(fields["fault"] ?? "") : "";
  if (fault !== "" && !CODE.test(fault)) throw invalid();
  return {
    id: id(fields["id"]),
    at_ms: time(fields["at_ms"]),
    session_id: id(fields["session_id"]),
    cursor: id(fields["cursor"]),
    outcome,
    fault,
    manual: flag(fields["manual"]),
  };
}

function schedule(value: Json): Schedule {
  const fields = record(value);
  const at = text(fields["at"]);
  const repeat = oneOf(fields["repeat"], REPEATS);
  const kind = oneOf(fields["kind"], KINDS);
  const newChat = flag(fields["new_chat"]);
  const channel = fields["channel"] ?? null;
  const last = fields["last_run"] ?? null;
  if (
    !LOCAL_TIME.test(at) ||
    Number.isNaN(Date.parse(`${at}Z`)) ||
    (newChat && kind === "reminder")
  ) {
    throw invalid();
  }
  const place = channel === null ? null : record(channel);
  return {
    id: id(fields["id"]),
    kind,
    text: filled(fields["text"]),
    at,
    zone: filled(fields["zone"]),
    repeat,
    every_seconds: repeat === "interval" ? id(fields["every_seconds"]) : null,
    cron: repeat === "cron" ? filled(fields["cron"]) : null,
    new_chat: newChat,
    bot_id: id(fields["bot_id"]),
    session_id: id(fields["session_id"]),
    channel: place && {
      provider: filled(place["provider"]),
      name: text(place["name"]),
    },
    due_at_ms: time(fields["due_at_ms"]),
    paused: flag(fields["paused"]),
    requested: flag(fields["requested"]),
    revision: count(fields["revision"]),
    last_run: last === null ? null : run(last),
  };
}

function distinct<T extends { readonly id: number }>(items: T[]): T[] {
  if (new Set(items.map((item) => item.id)).size !== items.length) {
    throw invalid();
  }
  return items;
}

export async function getSchedules(key: string): Promise<Schedule[]> {
  const reply = record(
    await request(RpcMethod.SCHEDULES_GET, key, undefined, MAX_BYTES, LIMIT_MS),
  );
  return distinct(list(reply["schedules"] ?? null, Infinity).map(schedule));
}

function post(
  key: string,
  body: Readonly<Record<string, Body>>,
): Promise<Json> {
  return request(RpcMethod.SCHEDULES_CHANGE, key, body, undefined, LIMIT_MS);
}

export async function createSchedule(
  key: string,
  fields: {
    readonly bot_id: number;
    /** Its home chat. */
    readonly session_id: number;
    readonly text: string;
    readonly timing: Timing;
    readonly new_chat: boolean;
  },
): Promise<Schedule> {
  return schedule(await post(key, { op: "create", ...fields }));
}

/** Sends a change of the schedule `target` and resolves to it as it is then. */
async function change(
  key: string,
  target: number,
  body: Readonly<Record<string, Body>>,
): Promise<Schedule> {
  const changed = schedule(await post(key, { ...body, id: target }));
  if (changed.id !== target) throw invalid();
  return changed;
}

/** What an edit changes; the rest stays, the rule and next run included. */
export interface Edit {
  readonly text?: string;
  readonly timing?: Timing;
  readonly new_chat?: boolean;
}

/** Refused with `conflict` when it is no longer at the revision of `from`. */
export function updateSchedule(
  key: string,
  from: Schedule,
  edit: Edit,
): Promise<Schedule> {
  return change(key, from.id, {
    op: "update",
    revision: from.revision,
    ...edit,
  });
}

export function actOnSchedule(
  key: string,
  target: number,
  op: "pause" | "resume" | "run",
): Promise<Schedule> {
  return change(key, target, { op });
}

export async function deleteSchedule(
  key: string,
  target: number,
): Promise<void> {
  const reply = record(await post(key, { op: "cancel", id: target }));
  if (id(reply["id"]) !== target || reply["cancelled"] !== true) {
    throw invalid();
  }
}

/** Newest first. */
export async function getRuns(key: string, target: number): Promise<Run[]> {
  const reply = record(await post(key, { op: "runs", id: target }));
  return distinct(list(reply["runs"] ?? null, MAX_RUNS).map(run));
}
