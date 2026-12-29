/**
 * Width of the desktop workspace's bot list that the user chose by dragging
 * or with the keyboard, in CSS px. Kept like the theme (preferences.ts).
 */

import { changePreferences, currentPreferences } from "../../preferences";

/** The bot list's width and the range it can be resized within, in CSS px. */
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

/**
 * The bot list in a workspace `width` CSS px wide, with `rem` CSS px per
 * rem, in whole CSS px: its chosen width, or its default, never below
 * 14rem, leaving the conversation at least 23rem.
 */
export function rosterBox(
  preferred: number | undefined,
  width: number,
  rem: number,
): PaneBox {
  const min = Math.ceil(ROSTER_MIN_REM * rem);
  const max = Math.max(min, Math.floor(width) - Math.ceil(CHAT_MIN_REM * rem));
  const wanted = preferred ?? ROSTER_DEFAULT_REM * rem;
  return { width: Math.max(min, Math.min(Math.round(wanted), max)), min, max };
}
