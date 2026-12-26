import { syncTheme } from "../../ios";
import {
  changePreferences,
  currentPreferences,
  keepsPreferences,
  loadPreferences,
  type Preferences,
} from "../../preferences";

export type Theme = Preferences["theme"];

/**
 * The theme chosen on this device, kept by the app where it keeps the
 * preferences (preferences.ts), otherwise in this origin's localStorage: not
 * sent to the engine, not tied to the pairing, and kept through Disconnect.
 * Only the literal values `light` and `dark` are written.
 */
const THEME_ENTRY = "croffle.theme";

/**
 * The saved choice, or light (the main theme) when none is saved, the value
 * is not one of ours, or the browser denies storage access.
 */
export function loadTheme(): Theme {
  if (keepsPreferences()) return currentPreferences().theme;
  try {
    return localStorage.getItem(THEME_ENTRY) === "dark" ? "dark" : "light";
  } catch {
    return "light";
  }
}

/** Without storage access the choice still applies, for this page load only. */
export function saveTheme(theme: Theme): void {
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
  applyTheme(loadTheme());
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
