/**
 * What bots ask the user and still wait for (QuestionsGet, ADR 0116): one
 * list for the whole app, so the chat list and the open chat agree. Same
 * request rules as the rest of the app (connection/http.ts).
 */
import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { RpcMethod } from "../../../generated/croffle/v1/rpc_pb";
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
import type { AskRequest, FriendAsk, QuestionType, Submission } from "./types";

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
  photo: true,
};

const STATES: Readonly<Record<FriendAsk["state"], true>> = {
  open: true,
  waiting: true,
  answered: true,
  not_asked: true,
  closed: true,
};

const NONE: readonly AskRequest[] = [];
const NO_CARDS: readonly FriendAsk[] = [];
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

/** A picture the card names; `image` is missing on an option without one. */
function pictureRef({ image, image_cursor: cursor }: Fields): void {
  if (
    image !== undefined &&
    !(Number.isSafeInteger(image) && Number(image) >= 0)
  ) {
    throw invalid();
  }
  if (cursor !== undefined) matching(cursor, DECIMAL);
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
  const expires = entry["expires_at_ms"];
  if (expires !== null && typeof expires !== "number") {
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
        pictureRef(fields(option));
      }
    }
    // The cursor of older cards, for all their options.
    pictureRef({ image_cursor: question["image_cursor"] });
    for (const image of items(question["images"] ?? [])) {
      pictureRef(fields(image));
    }
  }
  return value as AskRequest;
}

function friendAsk(value: unknown): FriendAsk {
  const entry = fields(value);
  for (const id of ["request_id", "room", "offer"]) {
    matching(entry[id], REQUEST_ID);
  }
  matching(entry["session_id"], DECIMAL);
  strings(entry["name"], entry["bot"], entry["question"]);
  const { shared, state } = entry;
  if (
    typeof shared !== "boolean" ||
    typeof state !== "string" ||
    !Object.hasOwn(STATES, state)
  ) {
    throw invalid();
  }
  return value as FriendAsk;
}

/**
 * `QuestionsGet`: every question still open, of all chats, and the cards about
 * friends' bots, of which an engine from before them has none.
 */
export async function getAsking(key: string): Promise<{
  readonly requests: readonly AskRequest[];
  readonly cards: readonly FriendAsk[];
}> {
  // Limits and defaults may be fractions, which exact numbers refuse.
  const reply = fields(
    await requestPlain(RpcMethod.QUESTIONS_GET, key, MAX_LIST_BYTES),
  );
  const requests = items(reply["requests"]).map(askRequest);
  // Apart, as older pages do not know their questions.
  const photos = items(reply["photo_requests"] ?? []).map(askRequest);
  return {
    requests:
      photos.length === 0
        ? requests
        : [...requests, ...photos].sort(
            (a, b) => Number(a.turn) - Number(b.turn),
          ),
    cards: items(reply["cards"] ?? []).map(friendAsk),
  };
}

/** `QuestionAnswer`: answers or cancels a request; the first one counts. */
export async function sendSubmission(
  key: string,
  submission: Submission,
): Promise<void> {
  // An interface has no index signature, though every part of it is JSON.
  const body = submission as unknown as Readonly<Record<string, Body>>;
  const reply = fields(await request(RpcMethod.QUESTION_ANSWER, key, body));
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
    case "invalid_upload":
      return "chatAsking.send.photosGone";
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
  /** What became of the latest offers of friends' bots, open ones included. */
  readonly cards: readonly FriendAsk[];
  /** Whether `cards` tell of all that the log does. */
  readonly settled: boolean;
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
 * entered is not lost. A failed read keeps the last known questions.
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
    readonly cards: readonly FriendAsk[];
    readonly failed: boolean;
    readonly revision: bigint;
  } | null>(null);
  // Kept for good: a list asked for before an answer may arrive after it.
  const [closed, setClosed] = useState(NO_IDS);
  const started = useRef(0);
  /** The newest load that ended; the end of an older one is dropped. */
  const applied = useRef(0);

  const watching = key !== "" && status === "online";
  // The newest event about a question, or 0; each changes the list.
  const revision = useMemo(
    () =>
      events.findLast(
        ({ kind }) => kind === "ask_requested" || kind === "ask_resolved",
      )?.cursor ?? 0n,
    [events],
  );
  const reload = useCallback(async () => {
    started.current += 1;
    const mine = started.current;
    const fresh = await getAsking(key).catch(() => null);
    if (mine < applied.current) {
      return;
    }
    applied.current = mine;
    setLoaded((before) => ({
      key,
      requests:
        fresh?.requests ?? (before?.key === key ? before.requests : NONE),
      cards: fresh?.cards ?? (before?.key === key ? before.cards : NO_CARDS),
      failed: fresh === null,
      revision,
    }));
  }, [key, revision]);

  useEffect(() => {
    if (watching) {
      void reload();
    }
  }, [watching, reload]);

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
  const cards = current?.cards ?? NO_CARDS;
  const settled = current?.revision === revision && !failed;
  const missed = useMemo(
    () => (failed ? openSessions(events) : NO_SESSIONS),
    [failed, events],
  );
  return useMemo(
    () => ({ requests, cards, settled, missed, reload, submit }),
    [requests, cards, settled, missed, reload, submit],
  );
}
