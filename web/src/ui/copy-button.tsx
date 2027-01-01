import { Check, Copy, type LucideIcon } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";

import { copyText } from "../copyText";
import { t } from "../i18n";
import { Button, type ButtonProps } from "./button";
import { cn } from "./cn";

/** How long a button says that it copied, in milliseconds. */
const DONE_MS = 2000;
/** How long what to do instead shows, in milliseconds. */
const FAILED_MS = 4000;

/**
 * What a copy button needs: `press` runs `copy`, which tells whether that
 * worked, and `copied` is true for a moment after it did. Render `feedback`
 * beside the button: it tells a screen reader, and says `failed` for a moment
 * over the page, so that nothing around the button moves. It also serves
 * what is no copying, as sharing a link.
 */
export function useCopy(
  /** Called right in the click, which browsers ask for. */
  copy: () => Promise<boolean>,
  {
    done = t("menu.copied"),
    failed = t("menu.copyFailed"),
    onRefused,
  }: {
    /** What a screen reader hears; null for what tells by itself. */
    readonly done?: string | null;
    readonly failed?: string | undefined;
    /** To offer the text for copying by hand. */
    readonly onRefused?: (() => void) | undefined;
  } = {},
): {
  readonly copied: boolean;
  readonly press: () => void;
  readonly feedback: ReactNode;
} {
  /** How the last press ended, another object each time; null after a while. */
  const [result, setResult] = useState<{ readonly copied: boolean } | null>(
    null,
  );

  useEffect(() => {
    if (result === null) {
      return;
    }
    const timer = setTimeout(
      () => {
        setResult(null);
      },
      result.copied ? DONE_MS : FAILED_MS,
    );
    return () => {
      clearTimeout(timer);
    };
  }, [result]);

  const copied = result?.copied === true;
  return {
    copied,
    press: () => {
      void copy().then((worked) => {
        setResult({ copied: worked });
        if (!worked) onRefused?.();
      });
    },
    feedback: (
      <>
        <span role="status" className="sr-only">
          {copied ? done : null}
        </span>
        {result?.copied === false
          ? createPortal(
              <div
                role="alert"
                className="
                  pointer-events-none fixed inset-x-0 toast-offset z-toast flex
                  justify-center px-4
                "
              >
                <p
                  className="
                    animate-rise-in rounded-full bg-primary px-4 py-2
                    text-center text-sm font-medium text-primary-foreground
                    shadow-md
                  "
                >
                  {failed}
                </p>
              </div>,
              document.body,
            )
          : null}
      </>
    ),
  };
}

/**
 * A button that copies `text` and says so itself for a moment. It is as wide
 * as the wider of its two labels, so neither moves anything, and keeps its
 * name for a screen reader.
 */
export function CopyButton({
  text,
  icon: Icon = Copy,
  failed,
  onRefused,
  narrow = false,
  children,
  ...props
}: Omit<ButtonProps, "onClick"> & {
  readonly text: string;
  readonly icon?: LucideIcon;
  /** What to do where the browser does not copy. */
  readonly failed?: string | undefined;
  readonly onRefused?: (() => void) | undefined;
  /** On a phone only its icons show. */
  readonly narrow?: boolean;
}) {
  const { copied, press, feedback } = useCopy(() => copyText(text), {
    failed,
    onRefused,
  });
  const face = "col-start-1 row-start-1 inline-flex items-center gap-2";
  const label = "max-sm:sr-only";
  return (
    <>
      <Button {...props} onClick={press}>
        <span className="grid justify-items-center">
          <span className={cn(face, copied && "opacity-0")}>
            <Icon aria-hidden="true" className="size-4 shrink-0" />
            <span className={cn(narrow && label)}>{children}</span>
          </span>
          <span aria-hidden="true" className={cn(face, !copied && "invisible")}>
            <Check className="size-4 shrink-0" />
            <span className={cn(narrow && label)}>{t("ui.copied")}</span>
          </span>
        </span>
      </Button>
      {feedback}
    </>
  );
}
