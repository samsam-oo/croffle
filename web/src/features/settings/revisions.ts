import type { ChatEvent } from "../connection";

/** Cursors of the newest setting changes seen, or 0 when none. */
export interface Revisions {
  telemetry: bigint;
  /** The default AI and per-bot AI choices (`ai.*`, `bot.<id>.ai`). */
  ai: bigint;
  /** The per-bot approval policies (`bot.<id>.approvals`). */
  approvals: bigint;
  /** What each bot may do in croffle itself (`bot.<id>.permissions`). */
  permissions: bigint;
  /** How often each bot asks questions (`bot.<id>.asking`). */
  asking: bigint;
  /** What each bot learns by itself (`bot.<id>.learning`). */
  learning: bigint;
  /** The accounts that make each bot's pictures (`bot.<id>.images`). */
  images: bigint;
  /**
   * The newest `ai_fallback` or `ai_failed`: the engine checked an account
   * during a reply and may have changed its sign-in status.
   */
  aiRuns: bigint;
  /** The MCP servers and which bots may use them (`mcp`). */
  mcp: bigint;
  /** The provider profiles and connected accounts (`integrations`). */
  integrations: bigint;
  /** The Discord, Slack, and webhook connections (`channel_connections`). */
  channels: bigint;
}

/**
 * Every device sees a `settings_changed` event (text: the setting key) when
 * any device changes a setting; open views reload when these cursors move.
 */
export function settingsRevisions(events: readonly ChatEvent[]): Revisions {
  const found: Revisions = {
    telemetry: 0n,
    ai: 0n,
    approvals: 0n,
    permissions: 0n,
    asking: 0n,
    learning: 0n,
    images: 0n,
    aiRuns: 0n,
    mcp: 0n,
    integrations: 0n,
    channels: 0n,
  };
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
    } else if (event.text === "mcp" && found.mcp === 0n) {
      found.mcp = event.cursor;
    } else if (event.text === "integrations" && found.integrations === 0n) {
      found.integrations = event.cursor;
    } else if (event.text === "channel_connections" && found.channels === 0n) {
      found.channels = event.cursor;
    } else if (
      found.ai === 0n &&
      (event.text.startsWith("ai.") || /^bot\.\d+\.ai$/u.test(event.text))
    ) {
      found.ai = event.cursor;
    } else if (
      found.approvals === 0n &&
      /^bot\.\d+\.approvals$/u.test(event.text)
    ) {
      found.approvals = event.cursor;
    } else if (
      found.permissions === 0n &&
      /^bot\.\d+\.permissions$/u.test(event.text)
    ) {
      found.permissions = event.cursor;
    } else if (found.asking === 0n && /^bot\.\d+\.asking$/u.test(event.text)) {
      found.asking = event.cursor;
    } else if (
      found.learning === 0n &&
      /^bot\.\d+\.learning$/u.test(event.text)
    ) {
      found.learning = event.cursor;
    } else if (found.images === 0n && /^bot\.\d+\.images$/u.test(event.text)) {
      found.images = event.cursor;
    }
    if (
      found.telemetry !== 0n &&
      found.ai !== 0n &&
      found.approvals !== 0n &&
      found.permissions !== 0n &&
      found.asking !== 0n &&
      found.learning !== 0n &&
      found.images !== 0n &&
      found.aiRuns !== 0n &&
      found.mcp !== 0n &&
      found.integrations !== 0n &&
      found.channels !== 0n
    ) {
      break;
    }
  }
  return found;
}
