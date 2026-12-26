import { useLayoutEffect, useState } from "react";

import { useLocalAction } from "../chat/manageLocal";
import { applyTheme, loadTheme, saveTheme, type Theme } from "./theme";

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
