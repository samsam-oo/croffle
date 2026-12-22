import { useEffect, useId, useState, type ReactNode } from "react";

/** Closes the tooltip shown now, so a hovered and a focused one never overlap. */
let closeShown: (() => void) | null = null;

/** What the trigger takes from its tooltip: its name, and its shortcut. */
export interface TooltipTriggerProps {
  readonly "aria-labelledby": string;
  readonly "aria-describedby"?: string;
}

/**
 * A tooltip that names an icon-only control and shows its keyboard
 * shortcut, if any. `children` renders the trigger with the props it gets:
 * the tooltip's label is the trigger's accessible name and the shortcut its
 * description, so both are read even while the tooltip is hidden. It opens
 * on hover with a mouse or pen and on focus, stays while the pointer is over
 * it, and Escape or another tooltip opening closes it until the next hover
 * or focus. It floats above the trigger, centered.
 */
export function Tooltip({
  label,
  shortcut,
  children,
}: {
  readonly label: string;
  readonly shortcut?: string | undefined;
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
      className="relative inline-flex"
      onPointerEnter={(event) => {
        if (event.pointerType !== "touch") {
          setHovered(true);
          setDismissed(false);
        }
      }}
      onPointerLeave={() => {
        setHovered(false);
      }}
      onFocus={() => {
        setFocused(true);
        setDismissed(false);
      }}
      onBlur={() => {
        setFocused(false);
      }}
    >
      {children(
        shortcut === undefined
          ? { "aria-labelledby": labelId }
          : { "aria-labelledby": labelId, "aria-describedby": shortcutId },
      )}
      {/* A zero-height strip on the trigger's top edge stacks the tooltip
          upward. Its padding bridges the gap, so moving onto it keeps it. */}
      <span
        hidden={!open}
        className="
          absolute inset-x-0 top-0 z-overlay flex h-0 flex-col-reverse
          items-center
        "
      >
        <span role="tooltip" className="w-max pb-2">
          <span
            className="
              flex animate-fade-in items-center gap-2 rounded-lg bg-primary px-2
              py-1 text-xs font-medium whitespace-nowrap text-primary-foreground
              shadow-md
            "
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
