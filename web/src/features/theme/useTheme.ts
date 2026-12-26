import { useLayoutEffect, useState } from "react";

import { syncTheme } from "../../ios";
import {
  changePreferences,
  currentPreferences,
  keepsPreferences,
} from "../../preferences";
import { useLocalAction } from "../chat/manageLocal";

export type Theme = "light" | "dark";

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
function loadTheme(): Theme {
  if (keepsPreferences()) return currentPreferences().theme;
  try {
    return localStorage.getItem(THEME_ENTRY) === "dark" ? "dark" : "light";
  } catch {
    return "light";
  }
}

/** Without storage access the choice still applies, for this page load only. */
function saveTheme(theme: Theme): void {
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
function applyTheme(theme: Theme): void {
  const dark = theme === "dark";
  document.documentElement.classList.toggle("dark", dark);
  syncTheme(dark);
}

/**
 * Puts the saved theme on the page. Called once before the first render, so
 * neither the empty page nor the first frame shows the other theme.
 */
export function restoreTheme(): void {
  applyTheme(loadTheme());
}

/** The theme in use, starting from the saved choice; a change is saved. */
export function useTheme() {
  const [theme, setTheme] = useState<Theme>(loadTheme);

  useLayoutEffect(() => {
    applyTheme(theme);
  }, [theme]);

  const chooseTheme = (next: Theme) => {
    saveTheme(next);
    setTheme(next);
  };
  const toggleTheme = () => {
    chooseTheme(theme === "dark" ? "light" : "dark");
  };
  useLocalAction("theme", (action) => {
    chooseTheme(action.theme);
  });

  return { theme, toggleTheme };
}
