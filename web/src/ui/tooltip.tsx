import {
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { cn } from "./cn";
import { place } from "./place";

/** Closes the tooltip shown now, so a hovered and a focused one never overlap. */
let closeShown: (() => void) | null = null;

/** When the last one closed, by `performance.now()`. */
let closedAt = -Infinity;

/** How soon after that the next one opens without its `delay`. */
const NEXT_MS = 300;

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
 * `align` in line with the trigger's start or end. `placement` can put it
 * `below`, or closer `under` one that is small. It is in the top layer, so
 * nothing around the trigger clips it, and gives way at the window's edges
 * (see `place`). `stacked` puts the shortcut under the label, for a narrower
 * one. With a `delay`, in ms, the pointer has to rest that long first, unless
 * it comes from another tooltip. `className` sizes the box around the trigger.
 */
export function Tooltip({
  label,
  shortcut,
  align,
  placement = "above",
  stacked = false,
  delay = 0,
  className,
  children,
}: {
  readonly label: string;
  readonly shortcut?: string | undefined;
  readonly align?: "start" | "end" | undefined;
  readonly placement?: "above" | "below" | "under" | undefined;
  readonly stacked?: boolean | undefined;
  readonly delay?: number | undefined;
  readonly className?: string | undefined;
  readonly children: (trigger: TooltipTriggerProps) => ReactNode;
}) {
  const id = useId();
  const labelId = `${id}-label`;
  const shortcutId = `${id}-shortcut`;
  const box = useRef<HTMLSpanElement>(null);
  const popup = useRef<HTMLSpanElement>(null);
  const [hover, setHover] = useState<"off" | "resting" | "on">("off");
  const [focused, setFocused] = useState(false);
  const [dismissed, setDismissed] = useState(false);
  const open = (hover === "on" || focused) && !dismissed;

  useEffect(() => {
    if (hover !== "resting") {
      return;
    }
    const timer = window.setTimeout(() => {
      setHover("on");
    }, delay);
    return () => {
      window.clearTimeout(timer);
    };
  }, [hover, delay]);

  useLayoutEffect(() => {
    const trigger = box.current;
    const tip = popup.current;
    if (!open || trigger === null || tip === null) {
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
    const settle = () => {
      const side = placement === "above" ? "above" : "below";
      // Its padding is on the trigger's side, and as tall on either.
      tip.toggleAttribute("data-above", side === "above");
      const took = place(tip, trigger.getBoundingClientRect(), {
        side,
        align: align ?? "center",
      });
      tip.toggleAttribute("data-above", took === "above");
    };
    // What scrolls or slides in takes the trigger along.
    const onMove = ({ target }: Event) => {
      if (!(target instanceof Node) || !target.contains(trigger)) {
        return;
      }
      if (target instanceof Element) {
        const pane = target.getBoundingClientRect();
        const at = trigger.getBoundingClientRect();
        if (
          at.bottom < pane.top ||
          at.top > pane.bottom ||
          at.right < pane.left ||
          at.left > pane.right
        ) {
          close();
          return;
        }
      }
      settle();
    };
    // Some browsers have no popovers; there it is only fixed.
    const popover = "showPopover" in tip;
    if (popover) {
      tip.popover = "manual";
      tip.showPopover();
    }
    settle();
    document.addEventListener("keydown", onKeyDown);
    // Capture: scrolling panes do not bubble their scroll events.
    window.addEventListener("scroll", onMove, true);
    window.addEventListener("animationend", onMove, true);
    window.addEventListener("resize", settle);
    return () => {
      document.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("scroll", onMove, true);
      window.removeEventListener("animationend", onMove, true);
      window.removeEventListener("resize", settle);
      if (popover) {
        tip.hidePopover();
      }
      closedAt = performance.now();
      if (closeShown === close) {
        closeShown = null;
      }
    };
    // Another text is as wide as it is.
  }, [open, label, shortcut, align, placement]);

  return (
    <span
      ref={box}
      className={cn("relative inline-flex", className)}
      onPointerEnter={(event) => {
        if (event.pointerType !== "touch") {
          setHover(
            delay === 0 ||
              closeShown !== null ||
              performance.now() - closedAt < NEXT_MS
              ? "on"
              : "resting",
          );
          setDismissed(false);
        }
      }}
      onPointerLeave={() => {
        setHover("off");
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
      {/* Its padding bridges the gap to the trigger, so moving onto it keeps
          it. Closed it is not laid out: a log has hundreds of these. */}
      <span
        ref={popup}
        role="tooltip"
        data-slot="tooltip"
        hidden={!open}
        className={cn(
          "fixed z-overlay w-max overflow-visible bg-transparent",
          placement === "under"
            ? `
              pt-1
              data-above:pt-0 data-above:pb-1
            `
            : `
              pt-2
              data-above:pt-0 data-above:pb-2
            `,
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
  );
}
