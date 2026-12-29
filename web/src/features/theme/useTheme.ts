import { useLayoutEffect, useState, useSyncExternalStore } from "react";

import { useLocalAction } from "../chat/manageLocal";
import {
  loadTheme,
  resolveTheme,
  saveTheme,
  showTheme,
  subscribeSystemTheme,
  type Theme,
  type ThemeChoice,
} from "./theme";

export interface ThemeControls {
  /** The colors currently shown. */
  readonly theme: Theme;
  /** Moves on to the next choice. */
  readonly toggleTheme: () => void;
  /** The saved choice, independent of the current colors. */
  readonly choice: ThemeChoice;
  readonly chooseTheme: (next: ThemeChoice) => void;
}

function fixedTheme() {
  return () => undefined;
}

const NEXT = { light: "dark", dark: "system", system: "light" } as const;

/** The choice after `choice` for a control that goes through all three. */
export function nextTheme(choice: ThemeChoice): ThemeChoice {
  return NEXT[choice];
}

/** Follow the system without saving a change until the user pins a theme. */
export function useTheme(): ThemeControls {
  const [choice, setChoice] = useState(loadTheme);
  const theme = useSyncExternalStore(
    choice === "system" ? subscribeSystemTheme : fixedTheme,
    () => resolveTheme(choice),
  );

  useLayoutEffect(() => {
    showTheme(choice);
  }, [choice, theme]);

  const chooseTheme = (next: ThemeChoice) => {
    saveTheme(next);
    setChoice(next);
  };
  const toggleTheme = () => {
    chooseTheme(nextTheme(choice));
  };
  useLocalAction("theme", (action) => {
    chooseTheme(action.theme);
  });

  return { theme, toggleTheme, choice, chooseTheme };
}
