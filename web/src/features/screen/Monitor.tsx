import type { ComponentProps, ReactNode } from "react";

import { cn } from "../../ui";

/** The screen surface, on standby or live; what it lies in shapes it. */
export function MonitorFrame({
  className,
  children,
  ...props
}: ComponentProps<"div">) {
  return (
    <div
      className={cn(
        "relative overflow-hidden bg-monitor text-monitor-foreground",
        className,
      )}
      {...props}
    >
      {children}
    </div>
  );
}

/**
 * An idle monitor with centered content. It fills the flex column it lies in,
 * and is taller where the content needs it. On touch the content stays clear
 * of the grip at the window's edge, which always shows there.
 */
export function Standby({ children }: { readonly children: ReactNode }) {
  return (
    <MonitorFrame className="flex shrink-0 grow flex-col">
      <div
        className="
          flex grow flex-col items-center justify-center gap-2 p-3 text-center
          pointer-coarse:px-6
        "
      >
        {children}
      </div>
    </MonitorFrame>
  );
}
