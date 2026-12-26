import { ZapIcon } from "lucide-react";

import { Button } from "../../ui";

/** Shown on hover and read as the toggle's description. */
const FAST_HINT = "Fast mode: quicker replies; higher cost may apply";

/**
 * The Fast mode toggle beside a model choice: a lightning icon, gray while
 * off and amber while on (`aria-pressed`), never with a fill behind it.
 * Render it only for a model that supports Fast mode. `label` is its
 * accessible name, such as "Fast mode 1" or "Fast mode for this chat".
 *
 * Forced colors: tokens.css opts pressed buttons out of the adjustment for
 * their Highlight fill. Without a fill this one opts back in, so its icon
 * takes a system color and its Highlight outline marks it as on.
 */
export function FastToggle({
  label,
  pressed,
  onChange,
}: {
  readonly label: string;
  readonly pressed: boolean;
  readonly onChange: (next: boolean) => void;
}) {
  return (
    <Button
      variant="ghost"
      size="icon"
      aria-label={label}
      aria-pressed={pressed}
      title={FAST_HINT}
      onClick={() => {
        onChange(!pressed);
      }}
      className="
        forced-color-adjust-auto
        hover:bg-transparent
        active:bg-transparent
        aria-pressed:bg-transparent aria-pressed:text-warning
        aria-pressed:hover:bg-transparent aria-pressed:hover:text-warning
        aria-pressed:active:bg-transparent
      "
    >
      <ZapIcon aria-hidden="true" className="size-4" />
    </Button>
  );
}
