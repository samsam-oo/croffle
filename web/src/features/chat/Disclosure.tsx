import { ChevronRight } from "lucide-react";
import type { ReactNode } from "react";

import { cn } from "../../ui";

/**
 * The quiet one-line disclosure shared by tool calls and automated events:
 * an icon, a line that gives way to a narrow screen, and a chevron, opening
 * to details below. `className` only places it among its siblings.
 */
export function Disclosure({
  icon,
  summary,
  title,
  open,
  className,
  children,
}: {
  readonly icon: ReactNode;
  readonly summary: ReactNode;
  /** The whole line, for a pointer on a cut one. */
  readonly title: string;
  readonly open?: boolean;
  readonly className?: string;
  readonly children: ReactNode;
}) {
  return (
    <details
      open={open}
      className={cn(
        `
          group max-w-full min-w-0 rounded-xl bg-surface text-xs
          text-muted-foreground
        `,
        className,
      )}
    >
      <summary
        className="
          disclosure flex min-h-8 max-w-full min-w-0 cursor-pointer items-center
          gap-2 rounded-xl px-3 transition-colors duration-150 ease-standard
          hover:bg-muted
          focus-visible:outline-2 focus-visible:outline-offset-2
          focus-visible:outline-ring
          pointer-coarse:min-h-11
        "
        title={title}
      >
        {/* Every part gives way to a narrow screen with an ellipsis; the
            text itself stays whole for assistive technology. */}
        {icon}
        {summary}
        <ChevronRight
          aria-hidden="true"
          className="
            size-4 shrink-0 transition-transform duration-150 ease-standard
            group-open:rotate-90
          "
        />
      </summary>
      <div className="flex min-w-0 flex-col gap-2 px-3 pt-1 pb-3">
        {children}
      </div>
    </details>
  );
}
