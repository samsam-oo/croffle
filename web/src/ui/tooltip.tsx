import { useEffect, useId, useState, type ReactNode } from "react";

import { cn } from "./cn";

/** Closes the tooltip shown now, so a hovered and a focused one never overlap. */
let closeShown: (() => void) | null = null;

/** The trigger's name, shortcut and dismissal on activation. */
export interface TooltipTriggerProps {
  readonly "aria-labelledby": string;
  readonly "aria-describedby"?: string;
  readonly onClickCapture: () => void;
}

/**
 * A tooltip that names an icon-only control and shows its keyboard
 * shortcut, if any. `children` renders the trigger with the props it gets:
 * the tooltip's label is the trigger's accessible name and the shortcut its
 * description, so both are read even while the tooltip is hidden. It opens
 * on hover with a mouse or pen and on visible focus (not on focus a press
 * leaves behind, such as after closing a dialog), stays while the pointer is
 * over it, and activation, Escape or another tooltip opening closes it until
 * the next hover or focus. It floats above the trigger, centered, or with
 * `align` in line with the trigger's start or end, for one beside that edge of the
 * window. `placement` can put it below a button, or `under` a trigger of any
 * height. `stacked` puts the shortcut under the label, for a narrower one.
 * `className` sizes the box around the trigger.
 */
export function Tooltip({
  label,
  shortcut,
  align,
  placement = "above",
  stacked = false,
  className,
  children,
}: {
  readonly label: string;
  readonly shortcut?: string | undefined;
  readonly align?: "start" | "end" | undefined;
  readonly placement?: "above" | "below" | "under" | undefined;
  readonly stacked?: boolean | undefined;
  readonly className?: string | undefined;
  readonly children: (trigger: TooltipTriggerProps) => ReactNode;
}) {
  const id = useId();
  const labelId = `${id}-label`;
  const shortcutId = `${id}-shortcut`;
  const [hovered, setHovered] = useState(false);
  const [focused, setFocused] = useState(false);
  const [dismissed, setDismissed] = useState(false);
  const open = (hovered || focused) && !dismissed;

  useEffect(() => {
    if (!open) {
      return;
    }
    const close = () => {
      setDismissed(true);
    };
    closeShown?.();
    closeShown = close;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        close();
      }
    };
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("keydown", onKeyDown);
      if (closeShown === close) {
        closeShown = null;
      }
    };
  }, [open]);

  return (
    <span
      className={cn("relative inline-flex", className)}
      onPointerEnter={(event) => {
        if (event.pointerType !== "touch") {
          setHovered(true);
          setDismissed(false);
        }
      }}
      onPointerLeave={() => {
        setHovered(false);
      }}
      onFocus={(event) => {
        if (event.target.matches(":focus-visible")) {
          setFocused(true);
          setDismissed(false);
        }
      }}
      onBlur={() => {
        setFocused(false);
      }}
    >
      {children({
        "aria-labelledby": labelId,
        ...(shortcut === undefined ? {} : { "aria-describedby": shortcutId }),
        // The pointer can stay on the trigger while its action moves focus
        // elsewhere. Keep the hint off the newly available controls.
        onClickCapture: () => {
          setDismissed(true);
        },
      })}
      {/* A zero-height strip on the trigger's top edge stacks the tooltip
          upward. Its padding bridges the gap, so moving onto it keeps it. */}
      <span
        hidden={!open}
        className={cn(
          "absolute inset-x-0 z-overlay flex",
          placement === "above" && "top-0 h-0 flex-col-reverse",
          placement === "below" &&
            `
              top-8 flex-col
              pointer-coarse:top-12
            `,
          placement === "under" && "place-under flex-col",
          align === undefined && "items-center",
          align === "start" && "items-start",
          align === "end" && "items-end",
        )}
      >
        <span
          role="tooltip"
          className={cn(
            "w-max",
            placement === "above" && "pb-2",
            placement === "below" && "pt-2",
            placement === "under" && "pt-1",
          )}
        >
          <span
            className={cn(
              `
                flex animate-fade-in rounded-lg bg-primary px-2 py-1 text-xs
                font-medium whitespace-nowrap text-primary-foreground shadow-md
              `,
              stacked ? "flex-col items-start" : "items-center gap-2",
            )}
          >
            <span id={labelId}>{label}</span>
            {shortcut === undefined ? null : (
              <kbd id={shortcutId} className="font-sans font-normal">
                {shortcut}
              </kbd>
            )}
          </span>
        </span>
      </span>
    </span>
  );
}
