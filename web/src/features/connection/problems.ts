import type { ProblemKey } from "./types";

import { t } from "../../i18n";
import texts from "../../i18n/en/connection";

/** Longest name of a bot or node. */
export const MAX_NAME_CHARS = 64;

/**
 * The text of `problem` in the language of the app. State keeps the key, as
 * the language can change while the problem shows.
 */
export function problemText(problem: ProblemKey): string {
  return problem === "connection.nodeName"
    ? t(problem, { max: MAX_NAME_CHARS })
    : t(problem);
}

/**
 * The problem that `message`, just told by an action of the engine, is about:
 * what to keep of it. Null for a text from elsewhere, such as a fixture's.
 */
export function problemOf(message: string): ProblemKey | null {
  const problems = Object.keys(texts) as ProblemKey[];
  return problems.find((problem) => problemText(problem) === message) ?? null;
}
