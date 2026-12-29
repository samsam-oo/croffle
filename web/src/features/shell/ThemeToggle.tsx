import { Monitor, Moon, Sun } from "lucide-react";
import { Button } from "../../ui";
import type { ThemeChoice } from "../theme/theme";
import { nextTheme } from "../theme/useTheme";

const ICONS = { light: Sun, dark: Moon, system: Monitor } as const;
const NAMES = { light: "Light", dark: "Dark", system: "System" } as const;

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
      aria-label={`Theme: ${NAMES[choice]}. Switch to ${NAMES[nextTheme(choice)]}`}
      onClick={onToggle}
    >
      <Icon aria-hidden="true" className="size-4" />
    </Button>
  );
}
