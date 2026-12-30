/**
 * Widths in the desktop workspace that the user chose by dragging or with the
 * keyboard, in CSS px: of the bot list, kept like the theme (preferences.ts),
 * and of the screen beside the chat, kept in localStorage alone.
 */

import { changePreferences, currentPreferences } from "../../preferences";

/** A pane's width and the range it can be resized within, in CSS px. */
export interface PaneBox {
  readonly width: number;
  readonly min: number;
  readonly max: number;
}

/** Smallest widths in rem: the bot list and the conversation beside it. */
const ROSTER_MIN_REM = 14;
const CHAT_MIN_REM = 23;

/** The bot list's default, matching `workspace-columns` in tokens.css. */
const ROSTER_DEFAULT_REM = 17.5;

/** The Inbox in the bot list's place: messages need more room than names. */
const INBOX_MIN_REM = 22;

/** The column of the screen: its window and the 0.5rem right of that. */
const SCREEN_MIN_REM = 28.5;
/** Beside the Inbox, so that opening that never takes the place away. */
const SCREEN_MIN_INBOX_REM = 24;
/** Its default, which leaves the conversation a little more than it needs. */
const SCREEN_SHARE = 0.55;
const CHAT_BESIDE_REM = 24.5;

/** The width of the screen beside the chat, a positive integer. */
const SCREEN_ENTRY = "croffle.screen-width";

/** The saved bot list width, or undefined for the default. */
export function loadRosterWidth(): number | undefined {
  return currentPreferences().roster ?? undefined;
}

/**
 * Saves the chosen width (a positive integer, clamped by the caller), or
 * that there is none.
 */
export function saveRosterWidth(roster: number | undefined): void {
  changePreferences({ roster: roster ?? null });
}

/** The saved width of the screen's column, or undefined for the default. */
export function loadScreenWidth(): number | undefined {
  try {
    const width = Number(localStorage.getItem(SCREEN_ENTRY));
    return Number.isSafeInteger(width) && width > 0 ? width : undefined;
  } catch {
    // Storage denied: as without a choice.
    return undefined;
  }
}

/** As `saveRosterWidth`, for the screen's column. */
export function saveScreenWidth(width: number | undefined): void {
  try {
    if (width === undefined) {
      localStorage.removeItem(SCREEN_ENTRY);
    } else {
      localStorage.setItem(SCREEN_ENTRY, String(width));
    }
  } catch {
    // Storage denied or full: nothing is kept.
  }
}

/**
 * The bot list in a workspace `width` CSS px wide, with `rem` CSS px per
 * rem, in whole CSS px: its chosen width, or its default, never below
 * 14rem, leaving the conversation at least 23rem. With the Inbox (`inbox`)
 * in its place it is never below 22rem. Beside a docked screen (`docked`) it
 * also leaves that at least 28.5rem.
 */
export function rosterBox(
  preferred: number | undefined,
  width: number,
  rem: number,
  inbox = false,
  docked = false,
): PaneBox {
  const min = Math.ceil((inbox ? INBOX_MIN_REM : ROSTER_MIN_REM) * rem);
  const others = CHAT_MIN_REM + (docked ? SCREEN_MIN_REM : 0);
  const max = Math.max(min, Math.floor(width) - Math.ceil(others * rem));
  const wanted = preferred ?? ROSTER_DEFAULT_REM * rem;
  return { width: Math.max(min, Math.min(Math.round(wanted), max)), min, max };
}

/**
 * The column of the screen beside the conversation, as `rosterBox` gives the
 * bot list its own: the width chosen for it, or 55% of the workspace, as far
 * as the bot list (`roster`, its chosen width) and the conversation leave it.
 * Null without room for it: the bot list gives way to it, but only down to
 * its default. Beside the Inbox it may be narrower, as that needs more.
 */
export function screenBox(
  preferred: number | undefined,
  roster: number | undefined,
  width: number,
  rem: number,
  inbox = false,
): PaneBox | null {
  const kept = Math.min(roster ?? Infinity, ROSTER_DEFAULT_REM * rem);
  const least = rosterBox(kept, width, rem, inbox).width;
  const min = Math.ceil((inbox ? SCREEN_MIN_INBOX_REM : SCREEN_MIN_REM) * rem);
  if (Math.floor(width) - least - Math.ceil(CHAT_MIN_REM * rem) < min) {
    return null;
  }
  const free =
    Math.floor(width) - rosterBox(roster, width, rem, inbox, true).width;
  const max = Math.max(min, free - Math.ceil(CHAT_MIN_REM * rem));
  const wanted =
    preferred ?? Math.min(width * SCREEN_SHARE, free - CHAT_BESIDE_REM * rem);
  return { width: Math.max(min, Math.min(Math.round(wanted), max)), min, max };
}
