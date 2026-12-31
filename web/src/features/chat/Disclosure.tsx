import { ChevronRight } from "lucide-react";
import { useState, type ReactNode } from "react";

import { cn } from "../../ui";
import { ActivityLine } from "./ActivityRow";

/**
 * The one-line disclosure shared by tool calls, groups of them, automated
 * events, and cards and forms: an icon, a line that gives way to a narrow
 * screen, and a chevron, opening to details below, which fade in when the user
 * opens them but not when they show open from the start. It has a fill of its
 * own but as a `row` of activity (see ActivityRow), whose chevron stands at
 * the right edge.
 */
export function Disclosure({
  icon,
  summary,
  end,
  title,
  open,
  row = false,
  nested = false,
  below = false,
  children,
}: {
  readonly icon: ReactNode;
  readonly summary: ReactNode;
  /** Before the chevron of a `row`. */
  readonly end?: ReactNode;
  /** The whole line, for a pointer on a cut one. */
  readonly title: string;
  /** Open at first; stays as the user leaves it until this changes. */
  readonly open?: boolean;
  /** Is a row of activity in the log, or a step in one. */
  readonly row?: boolean;
  /**
   * A `row` that holds disclosures itself, rows as well, whose chevrons follow
   * only their own state.
   */
  readonly nested?: boolean;
  /** More activity stands right below a `nested` one. */
  readonly below?: boolean;
  /** A function builds the body only while open, discarding it on close. */
  readonly children: ReactNode | (() => ReactNode);
}) {
  const [phase, setPhase] = useState<"closed" | "opening" | "open">(
    open ? "open" : "closed",
  );
  const lazy = typeof children === "function";
  const chevron = (
    <ChevronRight
      aria-hidden="true"
      className={cn(
        "size-4 shrink-0 transition-transform duration-150 ease-standard",
        !row && "-ml-1",
        nested ? "group-open/nest:rotate-90" : "group-open:rotate-90",
      )}
    />
  );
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
        !row && "rounded-xl bg-surface",
      )}
    >
      <summary
        // The steps below an open one go on with the line through its icon.
        data-below={(nested && (below || phase !== "closed")) || undefined}
        className={cn(
          `
            disclosure flex min-h-8 max-w-full min-w-0 cursor-pointer
            transition-colors duration-150 ease-standard
            focus-visible:outline-2 focus-visible:outline-offset-2
            focus-visible:outline-ring
          `,
          row
            ? `
              rounded-lg
              hover:text-foreground
            `
            : `
              items-center gap-2 rounded-xl px-3 py-1
              hover:bg-muted
              pointer-coarse:min-h-11
            `,
          nested && "activity-node",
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
        {/* Every part gives way to a narrow screen, with an ellipsis; the
            text stays whole for assistive technology. */}
        {row ? (
          <ActivityLine
            icon={icon}
            end={
              <>
                {end === undefined ? null : <> {end}</>}
                {chevron}
              </>
            }
          >
            {summary}
          </ActivityLine>
        ) : (
          <>
            {icon}
            {summary}
            {chevron}
          </>
        )}
      </summary>
      {lazy && phase === "closed" ? null : (
        <div
          className={cn(
            "flex min-w-0 flex-col",
            !nested && "gap-2 pt-1 pb-3",
            // Below the words of its line.
            row ? !nested && "pr-2 activity-body" : "px-3",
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
 * A quiet line below a message with a status that opens nothing, so it has no
 * chevron and stays low on a touch screen, and it wraps rather than hide a
 * part.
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
