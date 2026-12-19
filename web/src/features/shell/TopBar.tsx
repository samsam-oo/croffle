import { Moon, Sun } from "lucide-react";
import { Badge, Button } from "../../ui";
import type { Theme } from "../theme/useTheme";
import { AboutDialog } from "./AboutDialog";
import { CroffleMark } from "./CroffleMark";

export function TopBar({
  theme,
  onToggleTheme,
}: {
  readonly theme: Theme;
  readonly onToggleTheme: () => void;
}) {
  const nextTheme = theme === "dark" ? "light" : "dark";
  return (
    <header
      className="
        sticky top-0 z-sticky flex h-12 shrink-0 items-center gap-3 border-b
        border-border bg-background px-4
      "
    >
      <CroffleMark />
      <span className="text-base font-semibold tracking-tight text-foreground">
        croffle
      </span>
      <Badge variant="outline">Preview</Badge>
      <div className="ml-auto flex items-center gap-1">
        <AboutDialog />
        <Button
          variant="ghost"
          size="icon"
          aria-label={`Switch to ${nextTheme} theme`}
          onClick={onToggleTheme}
        >
          {theme === "dark" ? (
            <Sun aria-hidden="true" className="size-4" />
          ) : (
            <Moon aria-hidden="true" className="size-4" />
          )}
        </Button>
      </div>
    </header>
  );
}
