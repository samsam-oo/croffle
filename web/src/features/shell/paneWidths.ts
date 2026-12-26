/**
 * Width of the desktop workspace's bot list that the user chose by dragging
 * or with the keyboard, in CSS px. Kept like the theme, by the app or in this
 * origin's localStorage: a preference of this browser or device, never sent
 * to the engine.
 */

import {
  changePreferences,
  currentPreferences,
  isWidth,
  keepsPreferences,
} from "../../preferences";

/** The bot list's width and the range it can be resized within, in CSS px. */
export interface PaneBox {
  readonly width: number;
  readonly min: number;
  readonly max: number;
}

/**
 * JSON object with a positive integer `roster` in CSS px. Written only when
 * the user resizes the bot list; removed when it is back to its default.
 */
const PANE_WIDTHS_ENTRY = "croffle.pane-widths";

/** Smallest widths in rem: the bot list and the conversation beside it. */
const ROSTER_MIN_REM = 14;
const CHAT_MIN_REM = 23;

/**
 * The bot list's responsive default, matching `workspace-columns` in
 * tokens.css: clamp(16rem, 21vw, 19rem).
 */
const ROSTER_DEFAULT = { min: 16, vw: 0.21, max: 19 };

/**
 * The saved bot list width, or undefined for the default: when none is
 * saved, it is not a positive integer, or the browser denies storage access.
 */
export function loadRosterWidth(): number | undefined {
  if (keepsPreferences()) return currentPreferences().roster ?? undefined;
  try {
    const saved: unknown = JSON.parse(
      localStorage.getItem(PANE_WIDTHS_ENTRY) ?? "{}",
    );
    if (typeof saved === "object" && saved !== null) {
      const { roster } = saved as Record<string, unknown>;
      if (isWidth(roster)) return roster;
    }
  } catch {
    // Not JSON, or storage denied: the default.
  }
  return undefined;
}

/**
 * Saves the chosen width (a positive integer, clamped by the caller);
 * without one the entry is removed. Without storage access the width still
 * applies, for this page load only.
 */
export function saveRosterWidth(roster: number | undefined): void {
  if (keepsPreferences()) {
    changePreferences({ roster: roster ?? null });
    return;
  }
  try {
    if (roster === undefined) {
      localStorage.removeItem(PANE_WIDTHS_ENTRY);
    } else {
      localStorage.setItem(PANE_WIDTHS_ENTRY, JSON.stringify({ roster }));
    }
  } catch {
    // Storage denied or full: nothing is kept.
  }
}

/**
 * The bot list in a workspace `width` CSS px wide, with `rem` CSS px per
 * rem, in whole CSS px: its chosen width, or its responsive default, never
 * below 14rem, leaving the conversation at least 23rem.
 */
export function rosterBox(
  preferred: number | undefined,
  width: number,
  rem: number,
): PaneBox {
  const min = Math.ceil(ROSTER_MIN_REM * rem);
  const max = Math.max(min, Math.floor(width) - Math.ceil(CHAT_MIN_REM * rem));
  const wanted =
    preferred ??
    Math.min(
      Math.max(ROSTER_DEFAULT.min * rem, ROSTER_DEFAULT.vw * width),
      ROSTER_DEFAULT.max * rem,
    );
  return { width: Math.max(min, Math.min(Math.round(wanted), max)), min, max };
}
