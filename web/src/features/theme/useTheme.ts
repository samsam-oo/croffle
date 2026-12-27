import { useLayoutEffect, useState, useSyncExternalStore } from "react";

import { useLocalAction } from "../chat/manageLocal";
import {
  applyTheme,
  loadTheme,
  resolveTheme,
  saveTheme,
  subscribeSystemTheme,
  type Theme,
  type ThemeChoice,
} from "./theme";

export interface ThemeControls {
  /** The colors currently shown, also used to offer the opposite theme. */
  readonly theme: Theme;
  readonly toggleTheme: () => void;
  /** The saved choice shown in Settings, independent of the current colors. */
  readonly choice: ThemeChoice;
  readonly chooseTheme: (next: ThemeChoice) => void;
}

function fixedTheme() {
  return () => undefined;
}

/** Follow Windows without saving a change until the user pins a theme. */
export function useTheme(): ThemeControls {
  const [choice, setChoice] = useState(loadTheme);
  const theme = useSyncExternalStore(
    choice === "system" ? subscribeSystemTheme : fixedTheme,
    () => resolveTheme(choice),
  );

  useLayoutEffect(() => {
    applyTheme(theme);
  }, [theme]);

  const chooseTheme = (next: ThemeChoice) => {
    saveTheme(next);
    setChoice(next);
  };
  const toggleTheme = () => {
    chooseTheme(theme === "dark" ? "light" : "dark");
  };
  useLocalAction("theme", (action) => {
    chooseTheme(action.theme);
  });

  return { theme, toggleTheme, choice, chooseTheme };
}
