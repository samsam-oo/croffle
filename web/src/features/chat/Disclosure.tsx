import { ChevronRight } from "lucide-react";
import { useState, type ReactNode, type RefObject } from "react";

import { cn } from "../../ui";

/**
 * The one-line disclosure shared by tool calls, groups of them, automated
 * events, and cards and forms: an icon, a line that gives way to a narrow screen, and a
 * chevron, opening to details below, which fade in when the user opens them
 * but not when they show open from the start. It has a fill of its own but
 * as a `quiet` line of the log, which starts where the words of the bubbles
 * around it do. `className` only places it among its siblings.
 */
export function Disclosure({
  icon,
  summary,
  title,
  open,
  nested = false,
  compact = false,
  quiet = nested || compact,
  wrap = false,
  lineRef,
  className,
  children,
}: {
  readonly icon: ReactNode;
  readonly summary: ReactNode;
  /** The whole line, for a pointer on a cut one. */
  readonly title: string;
  /** Open at first; stays as the user leaves it until this changes. */
  readonly open?: boolean;
  /** Holds disclosures itself, whose chevrons follow only their own state. */
  readonly nested?: boolean;
  /** One of a list of steps: a lower line, though as tall to a finger. */
  readonly compact?: boolean;
  /** Plain text among the messages, as tool calls always are. */
  readonly quiet?: boolean;
  /** On a phone, parts of the line that do not fit go on below it. */
  readonly wrap?: boolean;
  /** Takes the element around the line of one that wraps, to move its end. */
  readonly lineRef?: RefObject<HTMLSpanElement | null>;
  readonly className?: string;
  /** A function builds the body only while open, discarding it on close. */
  readonly children: ReactNode | (() => ReactNode);
}) {
  const [phase, setPhase] = useState<"closed" | "opening" | "open">(
    open ? "open" : "closed",
  );
  const lazy = typeof children === "function";
  return (
    <details
      open={open}
      onToggle={(event) => {
        // Also follows the chat folding a group without a click. A nested
        // step's toggle never changes the group's own state.
        if (lazy && event.target === event.currentTarget) {
          if (event.currentTarget.open !== (phase !== "closed")) {
            setPhase(event.currentTarget.open ? "open" : "closed");
          }
        }
      }}
      className={cn(
        // `group-open` answers to any open ancestor `group`, so a disclosure
        // around others goes by a name of its own.
        nested ? "group/nest" : "group",
        "max-w-full min-w-0 text-xs text-muted-foreground",
        !quiet && "rounded-xl bg-surface",
        className,
      )}
    >
      <summary
        className={cn(
          `
            disclosure flex max-w-full min-w-0 cursor-pointer items-center gap-2
            py-1 transition-colors duration-150 ease-standard
            focus-visible:outline-2 focus-visible:outline-offset-2
            focus-visible:outline-ring
            pointer-coarse:min-h-11
          `,
          compact ? "min-h-6 rounded-md px-2" : "min-h-8 rounded-xl px-3",
          quiet ? "hover:text-foreground" : "hover:bg-muted",
          quiet && !compact && "lg:min-h-6 lg:rounded-md lg:px-4",
        )}
        title={title}
        onClick={(event) => {
          // Also from the keyboard, right before the details open or close.
          setPhase(
            event.currentTarget.closest("details")?.open === false
              ? "opening"
              : "closed",
          );
        }}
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
            `
              -ml-1 size-4 shrink-0 transition-transform duration-150
              ease-standard
            `,
            nested ? "group-open/nest:rotate-90" : "group-open:rotate-90",
          )}
        />
      </summary>
      {lazy && phase === "closed" ? null : (
        <div
          className={cn(
            "flex min-w-0 flex-col gap-2",
            // With the padding of the compact lines in it, they start where
            // the line above them does.
            nested
              ? `
                px-1 pb-1
                lg:px-2
              `
              : compact
                ? "px-2 pt-1 pb-2"
                : "px-3 pt-1 pb-3",
            quiet && !nested && !compact && "lg:px-4",
            phase === "opening" && "animate-fade-in",
          )}
          onAnimationEnd={(event) => {
            // A hidden pane that shows again must not replay the fade.
            if (event.target === event.currentTarget) {
              setPhase("open");
            }
          }}
        >
          {lazy ? children() : children}
        </div>
      )}
    </details>
  );
}

/**
 * The same quiet line, as low as a compact one, for a step with nothing more
 * to tell: it opens nothing, so it has no chevron and stays low on a touch
 * screen, and it wraps rather than hide a part.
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
        flex min-h-6 max-w-full min-w-0 items-center gap-2 px-2 py-1 text-xs
        text-muted-foreground
      "
    >
      {icon}
      <span className="min-w-0 font-medium wrap-break-word text-foreground">
        {children}
      </span>
    </p>
  );
}
