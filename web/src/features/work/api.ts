/** Typed RPC for the coding sessions of this account (ADR 0423). */
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import {
  count,
  flag,
  id,
  invalid,
  list,
  record,
  request,
  text,
  type Body as Fields,
  type Json,
} from "../connection/http";
import {
  isWorkState,
  type Body,
  type ChangedFile,
  type Pending,
  type Step,
  type Work,
  type WorkDetail,
} from "./work";

const LIMIT_MS = 15_000;

function optional<T>(
  value: Json | undefined,
  read: (value: Json | undefined) => T,
): T | null {
  return value === undefined || value === null ? null : read(value);
}

function work(value: Json): Work {
  const fields = record(value);
  const state = fields["state"];
  if (!isWorkState(state)) throw invalid();
  return {
    id: id(fields["id"]),
    title: text(fields["title"]),
    agent: text(fields["agent"]),
    botId: id(fields["bot_id"]),
    node: optional(fields["node_name"], text),
    state,
    needsUser: flag(fields["needs_user"]),
    startedAtMs: count(fields["created_at_ms"]),
    elapsedMs: count(fields["elapsed_ms"]),
    canInstruct: optional(fields["can_instruct"], flag) ?? false,
    queued: count(fields["queued"]),
    chatId: id(fields["chat_id"]),
    chats: list(fields["chats"] ?? null).map(id),
  };
}

function step(value: Json): Step {
  const fields = record(value);
  return {
    id: id(fields["id"]),
    kind: text(fields["kind"]),
    summary: text(fields["summary"]),
    file: optional(fields["file"], text),
    added: optional(fields["added"], count),
    removed: optional(fields["removed"], count),
    size: count(fields["size"]),
    lines: optional(fields["lines"], count),
    cut: flag(fields["cut"]),
    reason: optional(fields["reason"], text),
  };
}

function file(value: Json): ChangedFile {
  const fields = record(value);
  return {
    file: text(fields["file"]),
    added: count(fields["added"]),
    removed: count(fields["removed"]),
    edits: count(fields["edits"]),
    steps: list(fields["steps"] ?? null).map(id),
  };
}

function pending(value: Json | undefined): Pending {
  const fields = record(value ?? null);
  const kind = fields["kind"];
  if (kind !== "start" && kind !== "approval" && kind !== "question") {
    throw invalid();
  }
  return { id: id(fields["id"]), kind, text: text(fields["text"]) };
}

const call = async (
  key: string,
  method: RpcMethod,
  body: Readonly<Record<string, Fields>>,
  signal?: AbortSignal,
) => record(await request(method, key, body, undefined, LIMIT_MS, signal));

/** Those that wait for the user first, then those at work, the newest first. */
export async function listWork(
  key: string,
  offset: number,
  signal: AbortSignal,
): Promise<{ readonly works: readonly Work[]; readonly more: boolean }> {
  const fields = await call(key, RpcMethod.ACP_LIST, { offset }, signal);
  return {
    works: list(fields["sessions"] ?? null).map(work),
    more: flag(fields["more"]),
  };
}

export async function readWork(
  key: string,
  workId: number,
  signal: AbortSignal,
): Promise<WorkDetail> {
  const fields = await call(key, RpcMethod.ACP_DETAIL, { id: workId }, signal);
  const session = record(fields["session"] ?? null);
  const changed = record(fields["changed"] ?? null);
  return {
    work: work(session),
    folder: text(session["folder"]),
    task: text(session["task"]),
    result: optional(session["result"], text),
    pending: optional(session["pending"], pending),
    links: list(session["linked_chats"] ?? null).map((value) => {
      const chat = record(value);
      return { id: id(chat["id"]), title: text(chat["title"]) };
    }),
    steps: list(fields["steps"] ?? null).map(step),
    more: flag(fields["more"]),
    changed: {
      files: count(changed["files"]),
      added: count(changed["added"]),
      removed: count(changed["removed"]),
    },
    files: list(fields["files"] ?? null).map(file),
  };
}

/** The steps before the step `before`. */
export async function readOlder(
  key: string,
  workId: number,
  before: number,
  signal: AbortSignal,
): Promise<{ readonly steps: readonly Step[]; readonly more: boolean }> {
  const fields = await call(
    key,
    RpcMethod.ACP_DETAIL,
    { id: workId, before },
    signal,
  );
  return {
    steps: list(fields["steps"] ?? null).map(step),
    more: flag(fields["more"]),
  };
}

/** The changed files from `offset` on, the latest first. */
export async function readFiles(
  key: string,
  workId: number,
  offset: number,
  signal: AbortSignal,
): Promise<{ readonly files: readonly ChangedFile[]; readonly more: boolean }> {
  const fields = await call(
    key,
    RpcMethod.ACP_DETAIL,
    { id: workId, files: offset },
    signal,
  );
  return {
    files: list(fields["files"] ?? null).map(file),
    more: flag(fields["more"]),
  };
}

export async function readBody(
  key: string,
  workId: number,
  stepId: number,
  signal: AbortSignal,
): Promise<Body> {
  const fields = await call(
    key,
    RpcMethod.ACP_BODY,
    { id: workId, step: stepId },
    signal,
  );
  return {
    text: text(fields["text"]),
    size: count(fields["size"]),
    cut: flag(fields["cut"]),
  };
}

/** What the user does with a session; each rejects as `request` does. */
export const act = {
  decide: (key: string, workId: number, requestId: number, allow: boolean) =>
    call(key, RpcMethod.ACP_DECIDE, {
      id: workId,
      request_id: requestId,
      allow,
    }),
  answer: (key: string, workId: number, requestId: number, answer: string) =>
    call(key, RpcMethod.ACP_ANSWER, {
      id: workId,
      request_id: requestId,
      text: answer,
    }),
  /** Leaves one question to the bot. */
  delegate: (key: string, workId: number, requestId: number) =>
    call(key, RpcMethod.ACP_ANSWER, {
      id: workId,
      request_id: requestId,
      delegate: true,
    }),
  instruct: (key: string, workId: number, instruction: string) =>
    call(key, RpcMethod.ACP_INSTRUCT, { id: workId, text: instruction }),
  stop: (key: string, workId: number) =>
    call(key, RpcMethod.ACP_STOP, { id: workId }),
};
