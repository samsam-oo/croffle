import { Moon, Sun } from "lucide-react";
import type { ReactNode } from "react";
import { Button } from "../../ui";
import type { Theme } from "../theme/useTheme";
import { CroffleMark } from "./CroffleMark";
import { HelpDialog } from "./HelpDialog";

/**
 * Sticky app bar on the sidebar tone, no divider: the brand, the connection,
 * and the device actions. `status` and `actions` are null until the device is
 * paired.
 */
export function TopBar({
  theme,
  onToggleTheme,
  status,
  actions,
}: {
  readonly theme: Theme;
  readonly onToggleTheme: () => void;
  readonly status: ReactNode;
  readonly actions: ReactNode;
}) {
  const nextTheme = theme === "dark" ? "light" : "dark";
  return (
    <header
      className="
        sticky top-0 z-sticky flex h-12 shrink-0 items-center gap-2 bg-sidebar
        px-3
        sm:h-16 sm:gap-3 sm:px-5
      "
    >
      {/* Paired, the actions need the room of the mark on the narrowest touch screens. */}
      {actions === null ? (
        <CroffleMark />
      ) : (
        <span
          className="
            hidden
            sm:flex
          "
        >
          <CroffleMark />
        </span>
      )}
      <span
        className="
          hidden text-lg font-semibold tracking-tight text-foreground
          sm:inline
        "
      >
        croffle
      </span>
      {status}
      <div className="ml-auto flex items-center gap-1">
        {actions}
        <HelpDialog />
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
