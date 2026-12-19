import { useEffect, useState } from "react";

export type Theme = "light" | "dark";

/**
 * Light is the main theme and the start state; dark is a token swap through
 * the `.dark` class on <html>. The choice lives only while the app is mounted.
 */
export function useTheme() {
  const [theme, setTheme] = useState<Theme>("light");

  useEffect(() => {
    document.documentElement.classList.toggle("dark", theme === "dark");
  }, [theme]);

  const toggleTheme = () => {
    setTheme(theme === "dark" ? "light" : "dark");
  };

  return { theme, toggleTheme };
}
