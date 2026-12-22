import { ZapIcon } from "lucide-react";

import { Button, cn } from "../../ui";

/** Shown on hover and read as the toggle's description. */
const FAST_HINT = "Fast mode: quicker replies; higher cost may apply";

/**
 * The Fast mode toggle beside a model choice: a small round button with a
 * lightning icon, outlined while off and filled while on (`aria-pressed`).
 * Render it only for a model that supports Fast mode. `label` is its
 * accessible name, such as "Fast mode 1" or "Fast mode for this chat".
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
    >
      <ZapIcon
        aria-hidden="true"
        className={cn("size-4", pressed && "fill-current")}
      />
    </Button>
  );
}
