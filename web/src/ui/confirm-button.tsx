import { useEffect, useState, type MouseEvent } from "react";

import { t } from "../i18n";
import { Button, type ButtonProps } from "./button";
import { cn } from "./cn";

/** How long a button waits for its second press, in milliseconds. */
const WAIT_MS = 4000;
/** How soon a second press is only the end of a double click, in ms. */
export const DOUBLE_MS = 250;

/**
 * For a button that cannot be undone: its first press asks, its second one
 * runs `act`. It stops asking after a few seconds, when it loses the focus,
 * on a press anywhere else, and once `subject`, what it is about, is another
 * one. Spread `props` on the button and show "Confirm" while `asking`.
 */
export function useSecondPress(
  act: () => void,
  subject: unknown = null,
): {
  readonly asking: boolean;
  readonly props: Pick<ButtonProps, "onBlur" | "onClick" | "onKeyDown">;
} {
  const [asked, setAsked] = useState<{
    readonly subject: unknown;
    readonly button: HTMLButtonElement;
    readonly at: number;
  } | null>(null);
  const asking = asked !== null && Object.is(asked.subject, subject);

  useEffect(() => {
    if (asked === null) return;
    const stop = () => {
      setAsked(null);
    };
    // Safari does not focus a pressed button, which then loses no focus.
    const outside = (event: Event) => {
      if (!(
        event.target instanceof Node && asked.button.contains(event.target)
      )) {
        stop();
      }
    };
    const timer = window.setTimeout(stop, WAIT_MS);
    document.addEventListener("pointerdown", outside, true);
    return () => {
      window.clearTimeout(timer);
      document.removeEventListener("pointerdown", outside, true);
    };
  }, [asked]);

  return {
    asking,
    props: {
      onClick: (event: MouseEvent<HTMLButtonElement>) => {
        const at = performance.now();
        if (!asking) {
          setAsked({ subject, button: event.currentTarget, at });
        } else if (at - asked.at >= DOUBLE_MS) {
          setAsked(null);
          act();
        }
      },
      onBlur: () => {
        setAsked(null);
      },
      onKeyDown: (event) => {
        // Enter held down is one press.
        if (event.key === "Enter" && event.repeat) event.preventDefault();
      },
    },
  };
}

/**
 * A button with a label that acts on its second press; see `useSecondPress`.
 * It is as wide as the wider of its two labels, so neither moves anything.
 */
export function ConfirmButton({
  children,
  subject,
  instant = false,
  onConfirm,
  "aria-label": label,
  ...props
}: Omit<ButtonProps, "onBlur" | "onClick" | "onKeyDown"> & {
  readonly subject?: unknown;
  /** Acts on the first press for now, as what it does can be undone. */
  readonly instant?: boolean;
  readonly onConfirm: () => void;
}) {
  const { asking, props: press } = useSecondPress(onConfirm, subject);
  return (
    <Button
      {...props}
      {...(instant ? { onClick: onConfirm } : press)}
      aria-label={
        asking && label !== undefined
          ? t("ui.secondPress.of", { action: label })
          : label
      }
    >
      <span className="grid justify-items-center">
        <span
          aria-hidden={asking || undefined}
          className={cn(
            "col-start-1 row-start-1 inline-flex items-center gap-2",
            asking && "invisible",
          )}
        >
          {children}
        </span>
        <span
          aria-hidden={!asking || undefined}
          className={cn("col-start-1 row-start-1", !asking && "invisible")}
        >
          {t("ui.secondPress")}
        </span>
      </span>
    </Button>
  );
}
