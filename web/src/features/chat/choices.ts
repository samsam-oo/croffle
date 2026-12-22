/**
 * Which connected account a bot uses when several fit (ADR 0070 item 4):
 * the engine holds the bot's call until a device answers
 * (`/api/integrations/choices`). A choice lives as long as the turn that
 * asked, and its answer can change until then. Same request rules as the
 * rest of the app (connection/http.ts).
 */
import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import type { Engine } from "../connection";
import {
  RequestError,
  flag,
  invalid,
  list,
  record,
  request,
  text,
  type Json,
} from "../connection/http";
import type { Reply } from "./timeline";

const ROUTE = "/api/integrations/choices";

/** One connected account the bot may be given. */
export interface ChoiceAccount {
  readonly id: string;
  readonly label: string;
  /** Who is signed in, as the provider reports it. */
  readonly identity: string | null;
  /** Name of the provider profile it belongs to. */
  readonly profile: string;
  readonly provider: string;
}

/** One app a bot needs an account of, for one turn. */
export interface AccountChoice {
  readonly id: string;
  readonly sessionId: bigint;
  readonly botId: bigint;
  /** Cursor of the turn's `ai_started` event. */
  readonly turn: bigint;
  /** The app's slug, such as `gmail`. */
  readonly app: string;
  /** The account the bot asked for; only a suggestion. */
  readonly suggested: string;
  /** The held call only reads, so more than one account may be chosen. */
  readonly multiple: boolean;
  /** The accounts chosen; empty while unanswered or when denied. */
  readonly selected: readonly string[];
  readonly denied: boolean;
  readonly accounts: readonly ChoiceAccount[];
}

/** An engine ID or cursor, exact. */
function int64(value: Json | undefined): bigint {
  if (typeof value !== "bigint" || value <= 0n) {
    throw invalid();
  }
  return value;
}

function account(value: Json): ChoiceAccount {
  const fields = record(value);
  const identity = fields["identity"];
  return {
    id: text(fields["id"]),
    label: text(fields["label"]),
    identity: identity === null ? null : text(identity),
    profile: text(fields["profile"]),
    provider: text(fields["provider"]),
  };
}

function choice(value: Json): AccountChoice {
  const fields = record(value);
  return {
    id: text(fields["id"]),
    sessionId: int64(fields["session_id"]),
    botId: int64(fields["bot_id"]),
    turn: int64(fields["turn"]),
    app: text(fields["app"]),
    suggested: text(fields["suggested"]),
    multiple: flag(fields["multiple"]),
    selected: list(fields["selected"] ?? null).map((id) => text(id)),
    denied: flag(fields["denied"]),
    accounts: list(fields["accounts"] ?? null).map((entry) => account(entry)),
  };
}

/** `GET /api/integrations/choices`: the choices of every running turn. */
export async function getChoices(key: string): Promise<AccountChoice[]> {
  const fields = record(await request("GET", ROUTE, key));
  return list(fields["choices"] ?? null).map((entry) => choice(entry));
}

/**
 * `POST /api/integrations/choices`: answers a choice, or changes its answer
 * for the bot's later calls. No accounts denies the bot the app.
 */
export async function answerChoice(
  key: string,
  choiceId: string,
  selected: readonly string[],
): Promise<void> {
  const fields = record(
    await request("POST", ROUTE, key, { id: choiceId, selected }),
  );
  if (fields["ok"] !== true) {
    throw invalid();
  }
}

/** Why an answer was not taken, for the card. */
export function answerProblem(error: unknown): string {
  switch (error instanceof RequestError ? error.code : "unavailable") {
    case "conflict":
      return "The available accounts changed. Choose again.";
    case "invalid":
      return "The engine refused this choice.";
    case "limited":
      return "Too many requests. Try again in a moment.";
    default:
      return "Could not send your choice. Try again.";
  }
}

/** Whether the bot's call is still held for an answer. */
export function unanswered(choice: AccountChoice): boolean {
  return !choice.denied && choice.selected.length === 0;
}

export interface ChoicesView {
  /** The choices of this chat's running turns. */
  readonly choices: readonly AccountChoice[];
  /** The newest load failed; `choices` may be out of date. */
  readonly failed: boolean;
  /** Loads again; resolves once the answer shows, or failed. */
  readonly reload: () => Promise<void>;
}

/**
 * The account choices of one chat's running turns, `open`. Loads when the
 * event log reports a change of choices or accounts since the oldest of
 * them started, and when they were already running once this device came
 * online or opened the chat (`cutoff`: the newest cursor by then, null while
 * offline). An idle chat, and a turn that never asks, load nothing.
 */
export function useAccountChoices(
  engine: Pick<Engine, "key" | "events">,
  sessionId: bigint,
  open: readonly Reply[],
  cutoff: bigint | null,
): ChoicesView {
  const { key, events } = engine;
  // Tagged with the key it was loaded with: another engine starts empty.
  const [loaded, setLoaded] = useState<{
    readonly key: string;
    readonly choices: readonly AccountChoice[];
    readonly failed: boolean;
  } | null>(null);
  const started = useRef(0);
  /** The newest load that ended; the end of an older one is dropped. */
  const applied = useRef(0);

  const reload = useCallback(async () => {
    started.current += 1;
    const mine = started.current;
    const fresh = await getChoices(key).catch(() => null);
    if (mine < applied.current) {
      return;
    }
    applied.current = mine;
    setLoaded((before) => ({
      key,
      choices: fresh ?? (before?.key === key ? before.choices : []),
      failed: fresh === null,
    }));
  }, [key]);

  // Where the oldest running turn started, or null when none runs.
  const since = open.reduce<bigint | null>(
    (oldest, { turn }) => (oldest === null || turn < oldest ? turn : oldest),
    null,
  );
  const revision = useMemo(() => {
    if (since === null) {
      return 0n;
    }
    for (let index = events.length - 1; index >= 0; index -= 1) {
      const event = events[index];
      if (event === undefined || event.cursor <= since) {
        break;
      }
      if (
        event.kind === "settings_changed" &&
        (event.text === "integration_choices" || event.text === "integrations")
      ) {
        return event.cursor;
      }
    }
    return 0n;
  }, [events, since]);
  const watching =
    key !== "" &&
    since !== null &&
    cutoff !== null &&
    (revision > 0n || since <= cutoff);

  useEffect(() => {
    if (watching) {
      void reload();
    }
  }, [watching, reload, revision, sessionId]);

  const current = loaded?.key === key ? loaded : null;
  return {
    // Only while the turn that asked runs here: its card never outlives it.
    // A turn whose start is not in the log (0) goes by its bot alone.
    choices: (current?.choices ?? []).filter(
      (choice) =>
        choice.sessionId === sessionId &&
        open.some(
          (reply) =>
            reply.botId === choice.botId &&
            (reply.turn === choice.turn || reply.turn === 0n),
        ),
    ),
    failed: watching && current?.failed === true,
    reload,
  };
}
