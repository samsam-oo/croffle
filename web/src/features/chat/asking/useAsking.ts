/**
 * What bots ask the user and still wait for (`/api/asking`, ADR 0116): one
 * list for the whole app, so the chat list and the open chat agree. Same
 * request rules as the rest of the app (connection/http.ts).
 */
import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { t, type PlainKey } from "../../../i18n";
import type { ChatEvent, Engine } from "../../connection";
import {
  RequestError,
  invalid,
  request,
  requestPlain,
  type Body,
} from "../../connection/http";
import { parseResolved } from "./resolved";
import { SubmitError } from "./SubmitError";
import type { AskRequest, QuestionType, Submission } from "./types";

const ROUTE = "/api/asking";
/**
 * Largest list read: prompts are the only long part, and each comes from one
 * bounded tool call.
 */
const MAX_LIST_BYTES = 8 * 1024 * 1024;

const REQUEST_ID = /^[0-9a-f]{32}$/;
/** A decimal engine ID or cursor. */
const DECIMAL = /^[1-9][0-9]{0,18}$/;
/** `0` stands for a hidden channel chat. */
const SESSION = /^(?:0|[1-9][0-9]{0,18})$/;

const TYPES: Readonly<Record<QuestionType, true>> = {
  single_select: true,
  multi_select: true,
  boolean: true,
  text: true,
  textarea: true,
  number: true,
  date: true,
  time: true,
  datetime: true,
  date_range: true,
  slider: true,
  ranking: true,
  image_select: true,
  file: true,
  color: true,
  location: true,
  entity_select: true,
};

const NONE: readonly AskRequest[] = [];
const NO_IDS: ReadonlySet<string> = new Set();
const NO_SESSIONS: ReadonlySet<bigint> = new Set();

type Fields = Readonly<Record<string, unknown>>;

function fields(value: unknown): Fields {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw invalid();
  }
  return value as Fields;
}

function items(value: unknown): readonly unknown[] {
  if (!Array.isArray(value)) {
    throw invalid();
  }
  return value;
}

function matching(value: unknown, shape: RegExp): void {
  if (typeof value !== "string" || !shape.test(value)) {
    throw invalid();
  }
}

function strings(...values: readonly unknown[]): void {
  if (values.some((value) => typeof value !== "string")) {
    throw invalid();
  }
}

/**
 * Checks what the card builds on; the engine checked the prompt's rules
 * before it stored it.
 */
function askRequest(value: unknown): AskRequest {
  const entry = fields(value);
  matching(entry["request_id"], REQUEST_ID);
  matching(entry["session_id"], SESSION);
  matching(entry["bot_id"], DECIMAL);
  matching(entry["turn"], DECIMAL);
  if (typeof entry["expires_at_ms"] !== "number") {
    throw invalid();
  }
  const prompt = fields(entry["prompt"]);
  strings(prompt["title"]);
  const questions = items(prompt["questions"]);
  if (questions.length === 0) {
    throw invalid();
  }
  for (const each of questions) {
    const question = fields(each);
    const type = question["type"];
    strings(question["id"], question["title"]);
    if (typeof type !== "string" || !Object.hasOwn(TYPES, type)) {
      throw invalid();
    }
    if (question["options"] !== undefined) {
      for (const option of items(question["options"])) {
        const { id, label } = fields(option);
        strings(id, label);
      }
    }
  }
  return value as AskRequest;
}

/** `GET /api/asking`: every question still open, of all chats. */
export async function getAsking(key: string): Promise<readonly AskRequest[]> {
  // Limits and defaults may be fractions, which exact numbers refuse.
  const reply = fields(await requestPlain("GET", ROUTE, key, MAX_LIST_BYTES));
  return items(reply["requests"]).map(askRequest);
}

/** `POST /api/asking`: answers or cancels a request; the first one counts. */
export async function sendSubmission(
  key: string,
  submission: Submission,
): Promise<void> {
  // An interface has no index signature, though every part of it is JSON.
  const body = submission as unknown as Readonly<Record<string, Body>>;
  const reply = fields(await request("POST", ROUTE, key, body));
  if (reply["ok"] !== true) {
    throw invalid();
  }
}

/** Shown for an answer to a question that no longer waits for one. */
export function closedProblem(): string {
  return t("chatAsking.send.closed");
}

function submitProblemKey(error: unknown): PlainKey {
  switch (error instanceof RequestError ? error.code : "unavailable") {
    case "conflict":
      return "chatAsking.send.closed";
    case "invalid":
      return "chatAsking.send.refused";
    case "limited":
      return "chatAsking.send.limited";
    default:
      return "chatAsking.send.failed";
  }
}

/** Why an answer was not taken, for the user. */
export function submitProblem(error: unknown): string {
  return t(submitProblemKey(error));
}

/** The IDs of the requests that `events` tell the end of. */
function resolvedIds(events: readonly ChatEvent[]): ReadonlySet<string> {
  const ids = new Set<string>();
  for (const event of events) {
    const resolved =
      event.kind === "ask_resolved" ? parseResolved(event.text) : null;
    if (resolved !== null) {
      ids.add(resolved.requestId);
    }
  }
  return ids;
}

/** The chats where `events` show a question whose end they do not. */
function openSessions(events: readonly ChatEvent[]): ReadonlySet<bigint> {
  const resolved = resolvedIds(events);
  return new Set(
    events
      .filter(
        ({ kind, text }) => kind === "ask_requested" && !resolved.has(text),
      )
      .map(({ sessionId }) => sessionId),
  );
}

export interface AskingView {
  /** The questions still open, of all chats, in the engine's order. */
  readonly requests: readonly AskRequest[];
  /** Chats the log shows a question in that could not be loaded. */
  readonly missed: ReadonlySet<bigint>;
  readonly reload: () => Promise<void>;
  /**
   * Sends an answer. Rejects with an `Error` to show in the card; a request
   * that was answered here or closed elsewhere leaves `requests`.
   */
  readonly submit: (submission: Submission) => Promise<void>;
}

/**
 * Loads the open questions once online, again after each reconnect, and on
 * every event about one. They stay while offline, so that what the user
 * entered is not lost. An engine without the route has none.
 */
export function useAsking({
  key,
  status,
  events,
}: Pick<Engine, "key" | "status" | "events">): AskingView {
  // Tagged with the key it was loaded with: another engine starts empty.
  const [loaded, setLoaded] = useState<{
    readonly key: string;
    readonly requests: readonly AskRequest[];
    readonly failed: boolean;
  } | null>(null);
  // Kept for good: a list asked for before an answer may arrive after it.
  const [closed, setClosed] = useState(NO_IDS);
  const started = useRef(0);
  /** The newest load that ended; the end of an older one is dropped. */
  const applied = useRef(0);

  const reload = useCallback(async () => {
    started.current += 1;
    const mine = started.current;
    const fresh = await getAsking(key).catch((error: unknown) =>
      error instanceof RequestError && error.status === 404 ? NONE : null,
    );
    if (mine < applied.current) {
      return;
    }
    applied.current = mine;
    setLoaded((before) => ({
      key,
      requests: fresh ?? (before?.key === key ? before.requests : NONE),
      failed: fresh === null,
    }));
  }, [key]);

  const watching = key !== "" && status === "online";
  // The newest event about a question, or 0; each changes the list.
  const revision = useMemo(
    () =>
      events.findLast(
        ({ kind }) => kind === "ask_requested" || kind === "ask_resolved",
      )?.cursor ?? 0n,
    [events],
  );
  useEffect(() => {
    if (watching) {
      void reload();
    }
  }, [watching, revision, reload]);

  const submit = useCallback(
    async (submission: Submission) => {
      const close = () => {
        setClosed((before) => new Set([...before, submission.request_id]));
      };
      try {
        await sendSubmission(key, submission);
      } catch (error) {
        if (error instanceof RequestError && error.code === "conflict") {
          close();
          void reload();
        }
        throw new SubmitError(submitProblemKey(error), { cause: error });
      }
      close();
    },
    [key, reload],
  );

  const current = loaded?.key === key ? loaded : null;
  const held = current?.requests ?? NONE;
  const requests = useMemo(() => {
    if (held.length === 0) {
      return held;
    }
    const resolved = resolvedIds(events);
    const open = held.filter(
      ({ request_id: id }) => !closed.has(id) && !resolved.has(id),
    );
    // The same list while nothing closed, however fast a reply streams.
    return open.length === held.length ? held : open;
  }, [held, closed, events]);
  const failed = current?.failed === true;
  const missed = useMemo(
    () => (failed ? openSessions(events) : NO_SESSIONS),
    [failed, events],
  );
  return useMemo(
    () => ({ requests, missed, reload, submit }),
    [requests, missed, reload, submit],
  );
}
