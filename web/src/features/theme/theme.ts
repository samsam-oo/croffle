import { syncTheme } from "../../ios";
import {
  changePreferences,
  currentPreferences,
  keepsPreferences,
  loadPreferences,
  type Preferences,
} from "../../preferences";

export type ThemeChoice = Preferences["theme"];
export type Theme = Exclude<ThemeChoice, "system">;

/** Reuse the same live query for first paint and subsequent changes. */
let scheme: MediaQueryList | undefined;

function darkScheme(): MediaQueryList {
  return (scheme ??= window.matchMedia("(prefers-color-scheme: dark)"));
}

export function resolveTheme(choice: ThemeChoice): Theme {
  if (choice !== "system") return choice;
  return darkScheme().matches ? "dark" : "light";
}

export function subscribeSystemTheme(onChange: () => void): () => void {
  const query = darkScheme();
  query.addEventListener("change", onChange);
  return () => {
    query.removeEventListener("change", onChange);
  };
}

/**
 * The theme chosen on this device, kept by the app where it keeps the
 * preferences (preferences.ts), otherwise in this origin's localStorage: not
 * sent to the engine, not tied to the pairing, and kept through Disconnect.
 * Only the literal values `light` and `dark` are written to localStorage.
 */
const THEME_ENTRY = "croffle.theme";

/**
 * The saved choice, or light (the main theme) when none is saved, the value
 * is not one of ours, or the browser denies storage access.
 */
export function loadTheme(): ThemeChoice {
  if (keepsPreferences()) return currentPreferences().theme;
  try {
    return localStorage.getItem(THEME_ENTRY) === "dark" ? "dark" : "light";
  } catch {
    return "light";
  }
}

/** Without storage access the choice still applies, for this page load only. */
export function saveTheme(theme: ThemeChoice): void {
  if (keepsPreferences()) {
    changePreferences({ theme });
    return;
  }
  try {
    localStorage.setItem(THEME_ENTRY, theme);
  } catch {
    // Storage denied or full: nothing is kept.
  }
}

/**
 * Dark is a token swap through the `.dark` class on <html>; the iOS app
 * follows with its own surfaces.
 */
export function applyTheme(theme: Theme): void {
  const dark = theme === "dark";
  document.documentElement.classList.toggle("dark", dark);
  syncTheme(dark);
}

export function restoreTheme(): void {
  applyTheme(resolveTheme(loadTheme()));
}

async function initialize(): Promise<void> {
  if (keepsPreferences()) await loadPreferences();
  restoreTheme();
}

let ready: Promise<void> | undefined;

/** Boot starts the read; the first render waits for that same read. */
export function prepareTheme(): Promise<void> {
  return (ready ??= initialize());
}
