import type { LucideIcon } from "lucide-react";

import { Button, cn } from "../../ui";

/**
 * An icon button of the browser. One with a `reason` can't be used now: it
 * stays readable and says why, unlike a `disabled` one, which has nothing to
 * do.
 */
export function Tool({
  icon: Icon,
  label,
  reason = null,
  disabled = false,
  pressed,
  strong = false,
  large = false,
  className,
  onPress,
}: {
  readonly icon: LucideIcon;
  readonly label: string;
  readonly reason?: string | null;
  readonly disabled?: boolean;
  readonly pressed?: boolean;
  /** In full color, as the user's to use. */
  readonly strong?: boolean;
  readonly large?: boolean;
  readonly className?: string;
  readonly onPress: () => void;
}) {
  return (
    <Button
      variant="ghost"
      size="sm"
      aria-label={label}
      title={reason ?? label}
      aria-disabled={reason !== null || undefined}
      aria-pressed={pressed}
      disabled={disabled}
      className={cn(
        `
          w-8 rounded-full px-0
          hover:bg-foreground/8
          active:bg-foreground/12
          aria-disabled:cursor-default
          aria-disabled:hover:bg-transparent
          aria-disabled:hover:text-muted-foreground
          aria-disabled:active:bg-transparent
          aria-pressed:bg-background aria-pressed:text-foreground
          aria-pressed:hover:bg-background aria-pressed:hover:text-foreground
          pointer-coarse:w-10
        `,
        strong && "text-foreground",
        className,
      )}
      onClick={() => {
        if (reason === null) {
          onPress();
        }
      }}
    >
      <Icon
        aria-hidden="true"
        className={cn("shrink-0", large ? "size-5" : "size-4")}
      />
    </Button>
  );
}
