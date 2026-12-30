import { t } from "../../i18n";
import { MAX_TITLE_CHARS } from "../connection";
import { RequestError } from "../connection/http";

/** Control characters are refused by the engine; refuse them here first. */
const CONTROL = /\p{Cc}/u;

/** Why a trimmed title cannot be saved, or null when it can. */
export function titleProblem(title: string): string | null {
  if (title.length === 0) return t("roster.name.empty");
  if (Array.from(title).length > MAX_TITLE_CHARS)
    return t("roster.name.long", { max: MAX_TITLE_CHARS });
  if (CONTROL.test(title)) return t("roster.name.characters");
  return null;
}

/**
 * Text as a search compares it: trimmed, composed (so Hangul typed or
 * stored as separate jamo still meets), and lowercase.
 */
export function searchKey(text: string): string {
  return text.normalize("NFC").trim().toLocaleLowerCase();
}

/** A short reason for a refused or failed tree change. */
export function changeProblem(error: unknown): string {
  if (error instanceof RequestError) {
    switch (error.status) {
      case 400:
        return t("roster.change.refused");
      case 401:
      case 403:
        return t("roster.change.denied");
      case 404:
        return t("roster.change.gone");
      case 409:
        return t("roster.change.outdated");
      case 429:
        return t("roster.change.limited");
    }
  }
  return t("roster.change.failed");
}

/**
 * A short reason why Organize filed nothing. The engine also groups clearly
 * related titles without the helper model, so 409 (it has no connected
 * account) means that this found none either; 503 may have other causes.
 */
export function organizeProblem(error: unknown): string {
  if (error instanceof RequestError) {
    switch (error.status) {
      case 409:
        return t("roster.organize.noAccount");
      case 503:
        return t("roster.organize.failed");
    }
  }
  return changeProblem(error);
}

/** A short reason why a chat was not forked. */
export function forkProblem(error: unknown): string {
  if (error instanceof RequestError) {
    switch (error.status) {
      case 400:
      case 404:
        return t("roster.fork.refused");
      case 401:
      case 403:
        return t("roster.fork.denied");
      case 409:
        return t("roster.fork.busy");
      case 429:
        return t("roster.fork.limited");
    }
  }
  return t("roster.fork.failed");
}

/** A short reason why an Organize was not undone. */
export function undoProblem(error: unknown): string {
  return error instanceof RequestError && error.status === 409
    ? t("roster.organize.notUndone")
    : changeProblem(error);
}
