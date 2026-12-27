/**
 * The theme, Compact Mode, and the bot list's width in the apps that keep
 * them for the page, which mark it before any script runs (native/). Their
 * webview forgets its own storage when the app ends. Everywhere else,
 * browsers and older apps included, web storage keeps these choices and
 * nothing here has an effect.
 */

import { invoke } from "@tauri-apps/api/core";

import { inWindowsApp } from "./windows";

/** All that the app keeps; its commands take and return exactly this. */
export interface Preferences {
  /** Only the Windows app offers and keeps "system". */
  readonly theme: "light" | "dark" | "system";
  readonly compact: boolean;
  /** The bot list's width in CSS px, or null for its default. */
  readonly roster: number | null;
}

/** How long the first render waits for the app's answer. */
const LOAD_MS = 2000;

/** What this page goes by. */
let current: Preferences = { theme: "light", compact: true, roster: null };
/** What the app held when it was first asked, null until it answered. */
let stored: Preferences | null = null;
/** The choices made on this page. */
let chosen: Partial<Preferences> = {};
/** How many choices were made, and how many of them the app has. */
let made = 0;
let saved = 0;
let saving = false;

/** Whether the app around this page keeps its preferences. */
export function keepsPreferences(): boolean {
  return document.documentElement.dataset["crofflePreferences"] === "true";
}

export function currentPreferences(): Preferences {
  return current;
}

/** Whether `value` can be a chosen width in CSS px. */
export function isWidth(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value > 0;
}

async function read(): Promise<Preferences> {
  const answer = await invoke<unknown>("load_preferences");
  if (typeof answer === "object" && answer !== null) {
    const { theme, compact, roster } = answer as Record<string, unknown>;
    if (
      (theme === "light" ||
        theme === "dark" ||
        (theme === "system" && inWindowsApp())) &&
      typeof compact === "boolean" &&
      (roster === null || isWidth(roster))
    ) {
      return { theme, compact, roster };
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
  // A Windows window can be dark without a saved Dark choice. Keep only
  // explicit hints; an answer in time supersedes the window's initial theme.
  const root = document.documentElement;
  if (inWindowsApp()) {
    const hint = root.dataset["croffleTheme"];
    current = {
      ...current,
      theme: hint === "dark" || hint === "light" ? hint : "system",
    };
  } else if (root.classList.contains("dark")) {
    current = { ...current, theme: "dark" };
  }
  window.addEventListener("pagehide", saveBeforeLeaving);
  let waiting = true;
  const answered = read().then(
    (answer) => {
      stored ??= answer;
      // A late answer no longer changes what the user already sees.
      if (waiting) current = answer;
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
 * Applies a choice to this page and hands it to the app. One that the app
 * does not take still applies until the page is gone.
 */
export function changePreferences(change: Partial<Preferences>): void {
  current = { ...current, ...change };
  chosen = { ...chosen, ...change };
  made += 1;
  void save();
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
      stored ??= await read();
      await invoke("save_preferences", {
        preferences: { ...stored, ...chosen },
      });
      saved = tried;
    } catch {
      // Not kept yet: goes along with the next choice.
    }
  } while (tried !== made);
  saving = false;
}

/** The last chance for a choice that waits for an earlier save, or failed. */
function saveBeforeLeaving(): void {
  if (saved === made || stored === null) return;
  invoke("save_preferences", {
    preferences: { ...stored, ...chosen },
  }).catch(() => undefined);
}
