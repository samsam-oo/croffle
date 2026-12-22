import { Moon, Sun } from "lucide-react";
import { Button } from "../../ui";
import type { Theme } from "../theme/useTheme";

/** Switches between the light and the dark theme; named for the theme it switches to. */
export function ThemeToggle({
  theme,
  onToggle,
}: {
  readonly theme: Theme;
  readonly onToggle: () => void;
}) {
  const next = theme === "dark" ? "light" : "dark";
  return (
    <Button
      variant="ghost"
      size="icon"
      aria-label={`Switch to ${next} theme`}
      onClick={onToggle}
    >
      {theme === "dark" ? (
        <Sun aria-hidden="true" className="size-4" />
      ) : (
        <Moon aria-hidden="true" className="size-4" />
      )}
    </Button>
  );
}
