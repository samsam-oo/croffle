import { Monitor, Moon, Sun } from "lucide-react";
import { t } from "../../i18n";
import { Button } from "../../ui";
import type { ThemeChoice } from "../theme/theme";
import { nextTheme } from "../theme/useTheme";

const ICONS = { light: Sun, dark: Moon, system: Monitor } as const;
const NAMES = {
  light: "shell.theme.light",
  dark: "shell.theme.dark",
  system: "shell.theme.system",
} as const;

/** Shows the chosen theme and moves on to the next: light, dark, system. */
export function ThemeToggle({
  choice,
  onToggle,
}: {
  readonly choice: ThemeChoice;
  readonly onToggle: () => void;
}) {
  const Icon = ICONS[choice];
  return (
    <Button
      variant="ghost"
      size="icon"
      aria-label={t("shell.theme.toggle", {
        now: t(NAMES[choice]),
        next: t(NAMES[nextTheme(choice)]),
      })}
      onClick={onToggle}
    >
      <Icon aria-hidden="true" className="size-4" />
    </Button>
  );
}
