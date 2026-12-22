import { useLayoutEffect, useState } from "react";

export type Theme = "light" | "dark";

/**
 * The theme chosen on this device, kept in this origin's localStorage and
 * nowhere else: not sent to the engine, not tied to the pairing, and kept
 * through Disconnect. Only the literal values `light` and `dark` are written.
 */
const THEME_ENTRY = "croffle.theme";

/**
 * The saved choice, or light (the main theme) when none is saved, the value
 * is not one of ours, or the browser denies storage access.
 */
function loadTheme(): Theme {
  try {
    return localStorage.getItem(THEME_ENTRY) === "dark" ? "dark" : "light";
  } catch {
    return "light";
  }
}

/** Without storage access the choice still applies, for this page load only. */
function saveTheme(theme: Theme): void {
  try {
    localStorage.setItem(THEME_ENTRY, theme);
  } catch {
    // Storage denied or full: nothing is kept.
  }
}

/** Dark is a token swap through the `.dark` class on <html>. */
function applyTheme(theme: Theme): void {
  document.documentElement.classList.toggle("dark", theme === "dark");
}

/**
 * Puts the saved theme on the page. Called once before the first render, so
 * neither the empty page nor the first frame shows the other theme.
 */
export function restoreTheme(): void {
  applyTheme(loadTheme());
}

/** The theme in use, starting from the saved choice; a toggle is saved. */
export function useTheme() {
  const [theme, setTheme] = useState<Theme>(loadTheme);

  useLayoutEffect(() => {
    applyTheme(theme);
  }, [theme]);

  const toggleTheme = () => {
    const next = theme === "dark" ? "light" : "dark";
    saveTheme(next);
    setTheme(next);
  };

  return { theme, toggleTheme };
}
