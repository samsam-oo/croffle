/**
 * The theme, Compact Mode, the bot list's width, the language, and the
 * keyboard shortcuts chosen on this device.
 * The current apps keep them in a file of their own and mark the page before
 * any script runs (native/): on Apple's systems, Windows and Linux their
 * webview forgets its own storage when the app ends, and on Android it may
 * write a choice down only a minute later. Browsers and older apps have this
 * origin's localStorage. Never sent to the engine, not tied to the pairing,
 * and kept through Disconnect.
 */

import { invoke } from "@tauri-apps/api/core";

import { inWindowsApp } from "./windows";
import { isQuickChatWindow } from "./features/quickChat/window";

/** `system` follows the browser. */
export type Language = "system" | "en" | "ko";

/** The bindings of each changed shortcut by its name; see ui/shortcuts.ts. */
export type Shortcuts = Readonly<Record<string, readonly string[]>>;

export interface Preferences {
  /** `system` until the user chooses. */
  readonly theme: "light" | "dark" | "system";
  /** Null until the user chooses, which shows previews. */
  readonly compact: boolean | null;
  /** The bot list's width in CSS px, or null for its default. */
  readonly roster: number | null;
  /** Absent until the user chooses, and in an app from before it. */
  readonly language?: Language;
  /** Those changed; absent until one is, and in an app from before them. */
  readonly shortcuts?: Shortcuts;
}

/** What the user can choose; there is no way back to an open `compact`. */
export interface PreferenceChange {
  readonly theme?: Preferences["theme"];
  readonly compact?: boolean;
  readonly roster?: number | null;
  /** Through `saveLanguage` only. */
  readonly language?: Language;
  /** Through `saveShortcuts` only. */
  readonly shortcuts?: Shortcuts;
}

const UNCHOSEN: Preferences = { theme: "system", compact: null, roster: null };

/** The entries in localStorage, each written only for a choice. */
const THEME_ENTRY = "croffle.theme";
const COMPACT_ENTRY = "croffle.compact-chats";
/** A JSON object with a positive integer `roster`. */
const WIDTHS_ENTRY = "croffle.pane-widths";
const LANGUAGE_ENTRY = "croffle.language";
/** A JSON object like `Shortcuts`. */
const SHORTCUTS_ENTRY = "croffle.shortcuts";

/** The answer of the app that this page understands; see `read`. */
const FORMAT = 2;

/** How long the first render waits for the app's answer. */
const LOAD_MS = 2000;

/** What this page goes by in an app that keeps the preferences. */
let current = UNCHOSEN;
/** What the app held when it was first asked, null until it answered. */
let stored: Preferences | null = null;
/** The choices made on this page. */
let chosen: PreferenceChange = {};
/** How many choices were made, and how many of them the app has. */
let made = 0;
let saved = 0;
let saving = false;

/** Whether the app around this page keeps its preferences. */
export function keepsPreferences(): boolean {
  return document.documentElement.dataset["crofflePreferences"] === "true";
}

/** An older Mac app keeps the preferences too, but refuses `system`. */
function keepsSystem(): boolean {
  return (
    inWindowsApp() ||
    document.documentElement.dataset["croffleSystemTheme"] === "true"
  );
}

/** An app from before the language refuses a change that names one. */
function keepsLanguage(): boolean {
  return (
    keepsPreferences() &&
    document.documentElement.dataset["croffleLanguage"] === "true"
  );
}

export function isLanguage(value: unknown): value is Language {
  return value === "system" || value === "en" || value === "ko";
}

function keepsShortcuts(): boolean {
  return (
    keepsPreferences() &&
    document.documentElement.dataset["croffleShortcuts"] === "true"
  );
}

function isShortcuts(value: unknown): value is Shortcuts {
  return (
    typeof value === "object" &&
    value !== null &&
    !Array.isArray(value) &&
    Object.values(value).every(
      (keys) =>
        Array.isArray(keys) && keys.every((key) => typeof key === "string"),
    )
  );
}

/** What the app keeps comes before localStorage, as for the language. */
export function loadShortcuts(): Shortcuts {
  if (current.shortcuts !== undefined) return current.shortcuts;
  try {
    const shortcuts: unknown = JSON.parse(
      localStorage.getItem(SHORTCUTS_ENTRY) ?? "{}",
    );
    if (isShortcuts(shortcuts)) return shortcuts;
  } catch {
    // Storage denied, or not JSON: as without a change.
  }
  return {};
}

/** An app from before them leaves them to its webview, as the language. */
export function saveShortcuts(shortcuts: Shortcuts): void {
  if (isQuickChatWindow()) return;
  try {
    localStorage.setItem(SHORTCUTS_ENTRY, JSON.stringify(shortcuts));
  } catch {
    // Storage denied or full: nothing is kept.
  }
  if (keepsShortcuts()) changePreferences({ shortcuts });
}

/** What the app keeps comes before localStorage, which has every choice. */
export function loadLanguage(): Language {
  if (current.language !== undefined) return current.language;
  try {
    const language = localStorage.getItem(LANGUAGE_ENTRY);
    if (isLanguage(language)) return language;
  } catch {
    // Storage denied: as without a choice.
  }
  return "system";
}

/**
 * An app from before the language leaves it to its webview, which may forget
 * it when the app ends.
 */
export function saveLanguage(language: Language): void {
  if (isQuickChatWindow()) return;
  try {
    localStorage.setItem(LANGUAGE_ENTRY, language);
  } catch {
    // Storage denied or full: nothing is kept.
  }
  if (keepsLanguage()) changePreferences({ language });
}

export function currentPreferences(): Preferences {
  return keepsPreferences() ? current : webPreferences();
}

function isTheme(value: unknown): value is Preferences["theme"] {
  return value === "light" || value === "dark" || value === "system";
}

/** Whether `value` can be a chosen width in CSS px. */
function isWidth(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value > 0;
}

/** Unknown values, and all of them where storage is denied, count as none. */
function webPreferences(): Preferences {
  try {
    const theme = localStorage.getItem(THEME_ENTRY);
    const compact = localStorage.getItem(COMPACT_ENTRY);
    return {
      theme: isTheme(theme) ? theme : "system",
      compact:
        compact === "true" || compact === "false" ? compact === "true" : null,
      roster: savedWidth(localStorage.getItem(WIDTHS_ENTRY)),
    };
  } catch {
    return UNCHOSEN;
  }
}

function savedWidth(text: string | null): number | null {
  if (text === null) return null;
  try {
    const widths: unknown = JSON.parse(text);
    if (typeof widths === "object" && widths !== null && "roster" in widths) {
      return isWidth(widths.roster) ? widths.roster : null;
    }
  } catch {
    // Not JSON: no width.
  }
  return null;
}

/** Without storage access a choice still applies, for this page load only. */
function saveWebPreferences({
  theme,
  compact,
  roster,
}: PreferenceChange): void {
  try {
    if (theme !== undefined) localStorage.setItem(THEME_ENTRY, theme);
    if (compact !== undefined) {
      localStorage.setItem(COMPACT_ENTRY, String(compact));
    }
    if (roster === null) {
      localStorage.removeItem(WIDTHS_ENTRY);
    } else if (roster !== undefined) {
      localStorage.setItem(WIDTHS_ENTRY, JSON.stringify({ roster }));
    }
  } catch {
    // Storage denied or full: nothing is kept.
  }
}

/**
 * Asks the app. It answers a page that names no format as it did before
 * `system` and an open `compact`; an app from then ignores the format, and
 * does not tell whether anything was `saved`.
 */
async function read(): Promise<{ held: Preferences; saved: boolean }> {
  const answer = await invoke<unknown>("load_preferences", { format: FORMAT });
  if (typeof answer === "object" && answer !== null) {
    const { theme, compact, roster, language, shortcuts, saved } =
      answer as Record<string, unknown>;
    if (
      isTheme(theme) &&
      (compact === null || typeof compact === "boolean") &&
      (roster === null || isWidth(roster))
    ) {
      const held = {
        theme,
        compact,
        roster,
        ...(isLanguage(language) && { language }),
        ...(isShortcuts(shortcuts) && { shortcuts }),
      };
      return { held, saved: saved !== false };
    }
  }
  throw new Error("The app returned unreadable preferences.");
}

/**
 * Asks the app for its preferences, once and before the first render. Never
 * rejects: without an answer in time the page keeps the window's initial
 * theme and uses the defaults for the other choices.
 */
export async function loadPreferences(): Promise<void> {
  const root = document.documentElement;
  if (keepsSystem()) {
    // The app already shows a chosen theme as the system's. The Windows app
    // also names it.
    const hint = root.dataset["croffleTheme"];
    if (hint === "dark" || hint === "light") {
      current = { ...current, theme: hint };
    }
  } else {
    const dark = root.classList.contains("dark");
    current = { ...current, theme: dark ? "dark" : "light" };
  }
  // A phone ends an app in the background without a `pagehide`.
  window.addEventListener("pagehide", saveBeforeLeaving);
  window.addEventListener("visibilitychange", () => {
    if (document.hidden) saveBeforeLeaving();
  });
  let waiting = true;
  const answered = read().then(
    (answer) => {
      stored ??= answer.held;
      // A late answer no longer changes what the user already sees.
      if (waiting) current = answer.held;
      if (!answer.saved && !isQuickChatWindow()) moveWebPreferences(waiting);
    },
    () => undefined,
  );
  const late = new Promise<void>((resolve) => {
    setTimeout(resolve, LOAD_MS);
  });
  await Promise.race([answered, late]);
  waiting = false;
}

/**
 * Hands the app what an earlier version of it left to localStorage, which
 * lasts on Android. Choices made meanwhile come first.
 */
function moveWebPreferences(show: boolean): void {
  const { theme, compact, roster } = webPreferences();
  if (theme === "system" && compact === null && roster === null) return;
  const earlier = { theme, roster, ...(compact !== null && { compact }) };
  if (show) current = { ...current, ...earlier };
  chosen = { ...earlier, ...chosen };
  made += 1;
  void save();
}

/**
 * Applies a choice to this page and has it kept. One that the app does not
 * take still applies until the page is gone.
 */
export function changePreferences(change: PreferenceChange): void {
  if (isQuickChatWindow()) return;
  if (!keepsPreferences()) {
    saveWebPreferences(change);
    return;
  }
  current = { ...current, ...change };
  chosen = { ...chosen, ...change };
  made += 1;
  void save();
}

/** Hands the app all choices, on top of what it held. */
function send(held: Preferences): Promise<unknown> {
  const preferences: Preferences = { ...held, ...chosen };
  if (preferences.theme !== "system" || keepsSystem()) {
    return invoke("save_preferences", { preferences });
  }
  // The colors of the moment come closest to System there.
  const { matches } = window.matchMedia("(prefers-color-scheme: dark)");
  return invoke("save_preferences", {
    preferences: { ...preferences, theme: matches ? "dark" : "light" },
  });
}

/**
 * Sends the choices one save at a time, since the app may finish two at once
 * in either order. They go on top of what the app holds, so nothing is saved
 * until that is known: a failed load must not reset the other values.
 */
async function save(): Promise<void> {
  if (saving) return;
  saving = true;
  let tried: number;
  do {
    tried = made;
    try {
      stored ??= (await read()).held;
      await send(stored);
      saved = tried;
    } catch {
      // Not kept yet: goes along with the next choice.
    }
  } while (tried !== made);
  saving = false;
}

/** The last chance for a choice that waits for an earlier save, or failed. */
function saveBeforeLeaving(): void {
  if (isQuickChatWindow() || saved === made || stored === null) return;
  send(stored).catch(() => undefined);
}
