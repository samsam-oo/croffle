import { t } from "../../i18n";
import { MAX_TITLE_CHARS } from "../connection";
import { RequestError } from "../connection/http";

/** Control characters are refused by the engine; refuse them here first. */
const CONTROL = /\p{Cc}/u;

/** Why a trimmed title cannot be saved, or null when it can. */
export function titleProblem(title: string): string | null {
  if (title.length === 0) return "Enter a name.";
  if (Array.from(title).length > MAX_TITLE_CHARS)
    return `Use at most ${String(MAX_TITLE_CHARS)} characters.`;
  if (CONTROL.test(title)) return "Use letters, digits, and punctuation only.";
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
        return "The engine refused this. Remove any keys or passwords from the name.";
      case 401:
      case 403:
        return "This device may not change chats. Pair it again and retry.";
      case 404:
        return "This item no longer exists.";
      case 409:
        return "The list may have changed. Check it and try again.";
      case 429:
        return "Too many changes. Wait a moment and try again.";
    }
  }
  return "Could not save the change. Check the connection and try again.";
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
        return "No account connected. Check Helper model in Settings > General.";
      case 503:
        return "Could not organize chats. Check Helper model in Settings > General.";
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
    ? "This can no longer be undone."
    : changeProblem(error);
}
