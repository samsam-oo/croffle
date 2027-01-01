/**
 * What a bot remembers of the answers to its question cards, so that it does
 * not ask the same again: at most 64, the newest first. The engine withholds
 * what may be a secret. Forgetting one names the very save that was read, so
 * it never takes an answer given since.
 */
import { formatNumber, t } from "../../i18n";
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { invalid, request, requestPlain } from "../connection/http";
import { expectOk } from "./policyAutosave";

/** The most the engine lists at once. */
const PAGE = 32;
const MAX_BYTES = 1024 * 1024;

export interface RememberedAnswer {
  readonly id: string;
  readonly question: string;
  /** In words, as the engine kept it. */
  readonly answer: unknown;
  readonly savedAtMs: number;
}

export interface RememberedAnswers {
  readonly answers: readonly RememberedAnswer[];
  /** Also of those not read. */
  readonly total: number;
}

function fieldsOf(value: unknown): Readonly<Record<string, unknown>> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw invalid();
  }
  return value as Readonly<Record<string, unknown>>;
}

function wholeOf(value: unknown): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 0) {
    throw invalid();
  }
  return value;
}

function textOf(value: unknown): string {
  if (typeof value !== "string") throw invalid();
  return value;
}

function answerOf(value: unknown): RememberedAnswer {
  const { id, question, answer = null, saved_at_ms } = fieldsOf(value);
  return {
    id: textOf(id),
    question: textOf(question),
    answer,
    savedAtMs: wholeOf(saved_at_ms),
  };
}

/** The newest `most` answers that the bot remembers, or all of them. */
export async function listAnswers(
  key: string,
  botId: number,
  most = Number.POSITIVE_INFINITY,
): Promise<RememberedAnswers> {
  const answers: RememberedAnswer[] = [];
  let before: string | null = null;
  for (;;) {
    const fields = fieldsOf(
      // An answer may be a number with a fraction.
      await requestPlain(RpcMethod.AI_ASKING_ANSWERS_LIST, key, MAX_BYTES, {
        bot_id: botId,
        limit: Math.min(PAGE, most - answers.length),
        ...(before === null ? {} : { before }),
      }),
    );
    const items = fields["answers"];
    if (!Array.isArray(items)) throw invalid();
    answers.push(...items.map(answerOf));
    const next = fields["next"];
    if (next === null || items.length === 0 || answers.length >= most) {
      return { answers, total: wholeOf(fields["total"]) };
    }
    before = textOf(next);
  }
}

export async function forgetAnswer(
  key: string,
  botId: number,
  id: string,
): Promise<void> {
  expectOk(
    await request(RpcMethod.AI_ASKING_ANSWER_DELETE, key, {
      bot_id: botId,
      id,
    }),
  );
}

/** An answer as text: a word, a number, a yes or no, or several of them. */
export function answerText(answer: unknown): string {
  switch (typeof answer) {
    case "string":
      return answer;
    case "number":
      return formatNumber(answer);
    case "boolean":
      return t(answer ? "chatAsking.choice.yes" : "chatAsking.choice.no");
    default:
      if (answer === null || answer === undefined) return "";
      return Object.values(answer)
        .map(answerText)
        .filter((part) => part !== "")
        .join(", ");
  }
}
