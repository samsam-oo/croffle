import type { ChatEvent } from "../connection";

/** Cursors of the newest setting changes seen, or 0 when none. */
export interface Revisions {
  telemetry: bigint;
  /** The default AI and per-bot AI choices (`ai.*`, `bot.<id>.ai`). */
  ai: bigint;
  /**
   * The newest `ai_fallback` or `ai_failed`: the engine checked an account
   * during a reply and may have changed its sign-in status.
   */
  aiRuns: bigint;
}

/**
 * Every device sees a `settings_changed` event (text: the setting key) when
 * any device changes a setting; open views reload when these cursors move.
 */
export function settingsRevisions(events: readonly ChatEvent[]): Revisions {
  const found: Revisions = { telemetry: 0n, ai: 0n, aiRuns: 0n };
  for (let index = events.length - 1; index >= 0; index -= 1) {
    const event = events[index];
    if (event === undefined) {
      continue;
    }
    if (
      found.aiRuns === 0n &&
      (event.kind === "ai_fallback" || event.kind === "ai_failed")
    ) {
      found.aiRuns = event.cursor;
    }
    if (event.kind !== "settings_changed") {
      continue;
    }
    if (event.text === "telemetry" && found.telemetry === 0n) {
      found.telemetry = event.cursor;
    } else if (
      found.ai === 0n &&
      (event.text.startsWith("ai.") || /^bot\.\d+\.ai$/u.test(event.text))
    ) {
      found.ai = event.cursor;
    }
    if (found.telemetry !== 0n && found.ai !== 0n && found.aiRuns !== 0n) {
      break;
    }
  }
  return found;
}
