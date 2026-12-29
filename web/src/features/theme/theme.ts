import { syncTheme, systemBeforeApp } from "../../ios";
import {
  changePreferences,
  currentPreferences,
  keepsPreferences,
  loadPreferences,
  type Preferences,
} from "../../preferences";
import { fade } from "./fade";

export type ThemeChoice = Preferences["theme"];
export type Theme = Exclude<ThemeChoice, "system">;

/** Reuse the same live query for first paint and subsequent changes. */
let scheme: MediaQueryList | undefined;

function darkScheme(): MediaQueryList {
  return (scheme ??= window.matchMedia("(prefers-color-scheme: dark)"));
}

export function resolveTheme(choice: ThemeChoice): Theme {
  if (choice !== "system") return choice;
  return systemBeforeApp() ?? (darkScheme().matches ? "dark" : "light");
}

export function subscribeSystemTheme(onChange: () => void): () => void {
  const query = darkScheme();
  query.addEventListener("change", onChange);
  // A page the phone had suspended may not hear of a change meanwhile.
  document.addEventListener("visibilitychange", onChange);
  return () => {
    query.removeEventListener("change", onChange);
    document.removeEventListener("visibilitychange", onChange);
  };
}

export function loadTheme(): ThemeChoice {
  return currentPreferences().theme;
}

export function saveTheme(theme: ThemeChoice): void {
  changePreferences({ theme });
}

/**
 * Dark is a token swap through the `.dark` class on <html>. The browser's own
 * surfaces follow through the meta tags of index.html.
 */
function paint(theme: Theme): void {
  document.documentElement.classList.toggle("dark", theme === "dark");
  document
    .querySelector('meta[name="color-scheme"]')
    ?.setAttribute("content", theme);
  const bar = document.querySelector<HTMLMetaElement>(
    'meta[name="theme-color"]',
  );
  const color = bar?.dataset[theme];
  if (color !== undefined) bar?.setAttribute("content", color);
}

/** Shows `choice`, fading from the theme shown before if that is another. */
export function showTheme(choice: ThemeChoice): void {
  const theme = resolveTheme(choice);
  syncTheme(choice, theme);
  fade(theme, paint);
}

/** Shows the saved theme at once, before anything is on the page. */
export function restoreTheme(): void {
  const choice = loadTheme();
  const theme = resolveTheme(choice);
  syncTheme(choice, theme);
  paint(theme);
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
