import { ChevronRight } from "lucide-react";
import type { ReactNode, RefObject } from "react";

import { cn } from "../../ui";

/**
 * The quiet one-line disclosure shared by tool calls, groups of them, and
 * automated events: an icon, a line that gives way to a narrow screen, and a
 * chevron, opening to details below. `className` only places it among its
 * siblings.
 */
export function Disclosure({
  icon,
  summary,
  title,
  open,
  nested = false,
  wrap = false,
  lineRef,
  onOpen,
  className,
  children,
}: {
  readonly icon: ReactNode;
  readonly summary: ReactNode;
  /** The whole line, for a pointer on a cut one. */
  readonly title: string;
  readonly open?: boolean;
  /** Holds disclosures itself, whose chevrons follow only their own state. */
  readonly nested?: boolean;
  /** On a phone, parts of the line that do not fit go on below it. */
  readonly wrap?: boolean;
  /** Takes the element around the line of one that wraps, to move its end. */
  readonly lineRef?: RefObject<HTMLSpanElement | null>;
  /** Called each time it opens, for details rendered only once needed. */
  readonly onOpen?: () => void;
  readonly className?: string;
  readonly children: ReactNode;
}) {
  return (
    <details
      open={open}
      onToggle={(event) => {
        if (event.currentTarget.open) {
          onOpen?.();
        }
      }}
      className={cn(
        // `group-open` answers to any open ancestor `group`, so a disclosure
        // around others goes by a name of its own.
        nested ? "group/nest" : "group",
        "max-w-full min-w-0 rounded-xl bg-surface text-xs text-muted-foreground",
        className,
      )}
    >
      <summary
        className="
          disclosure flex min-h-8 max-w-full min-w-0 cursor-pointer items-center
          gap-2 rounded-xl px-3 py-1 transition-colors duration-150
          ease-standard
          hover:bg-muted
          focus-visible:outline-2 focus-visible:outline-offset-2
          focus-visible:outline-ring
          pointer-coarse:min-h-11
        "
        title={title}
      >
        {/* Every part gives way to a narrow screen, with an ellipsis or on
            a line below; the text stays whole for assistive technology. */}
        {icon}
        {wrap ? (
          <span
            ref={lineRef}
            className="
              flex min-w-0 flex-wrap items-center gap-x-2
              sm:flex-nowrap
            "
          >
            {summary}
          </span>
        ) : (
          summary
        )}
        <ChevronRight
          aria-hidden="true"
          className={cn(
            "size-4 shrink-0 transition-transform duration-150 ease-standard",
            nested ? "group-open/nest:rotate-90" : "group-open:rotate-90",
          )}
        />
      </summary>
      <div className="flex min-w-0 flex-col gap-2 px-3 pt-1 pb-3">
        {children}
      </div>
    </details>
  );
}

/**
 * The same quiet line for a step with nothing more to tell: it opens
 * nothing, so it has no chevron, and it wraps rather than hide a part.
 */
export function StatusLine({
  icon,
  children,
}: {
  readonly icon: ReactNode;
  readonly children: ReactNode;
}) {
  return (
    <p
      data-slot="tool-status"
      className="
        flex min-h-8 max-w-full min-w-0 items-center gap-2 rounded-xl bg-surface
        px-3 py-1 text-xs text-muted-foreground
        pointer-coarse:min-h-11
      "
    >
      {icon}
      <span className="min-w-0 font-medium wrap-break-word text-foreground">
        {children}
      </span>
    </p>
  );
}
