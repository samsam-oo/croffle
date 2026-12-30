import type { ComponentProps, ReactNode } from "react";

import { cn } from "../../ui";

/** The page area of the screen's window; what it lies in shapes it. */
export function MonitorFrame({
  className,
  children,
  ...props
}: ComponentProps<"div">) {
  return (
    <div
      className={cn(
        "relative overflow-hidden bg-surface-raised text-foreground",
        className,
      )}
      {...props}
    >
      {children}
    </div>
  );
}

/**
 * What the window says in place of a picture: a mark, a few words, and what
 * to do about it, centered. It fills the flex column it lies in and is taller
 * where the words need it. With `over` it lies over the last picture instead,
 * which shows faintly through it.
 *
 * On touch the words stay clear of the grip at the small card's edge, which
 * always shows there; `action` lies above the surface that moves the card.
 */
export function ViewerNotice({
  icon,
  title,
  action,
  over = false,
  children,
}: {
  readonly icon?: ReactNode;
  readonly title: ReactNode;
  readonly action?: ReactNode;
  readonly over?: boolean;
  /** Quieter words under the title. */
  readonly children?: ReactNode;
}) {
  return (
    <div
      className={cn(
        `
          screen-notice flex flex-col items-center overflow-y-auto text-center
          text-sm text-foreground
        `,
        over
          ? "absolute inset-0 bg-surface-raised/90"
          : "relative shrink-0 grow bg-surface-raised",
      )}
    >
      {/* Auto margins center it, and unlike `justify-center` leave its start
          in reach where it is taller than the picture. */}
      <div className="mt-auto flex max-w-full flex-col items-center gap-2">
        {icon}
        <div className="flex max-w-full flex-col items-center gap-1">
          <p className="max-w-full font-medium wrap-anywhere">{title}</p>
          {children}
        </div>
      </div>
      <div className="relative z-sticky mb-auto">{action}</div>
    </div>
  );
}
