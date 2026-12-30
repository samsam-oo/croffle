import { Check, Copy } from "lucide-react";
import { useEffect, useState } from "react";
import { createPortal } from "react-dom";

import { useT, type PlainKey } from "../../i18n";
import { Button, Tooltip } from "../../ui";

/**
 * A button in the top right corner of the block around it, named `label`. A
 * press runs `copy`, which tells whether that worked, and the button says so
 * for a moment.
 */
export function CopyButton({
  label,
  copy,
}: {
  readonly label: PlainKey;
  /** Called right in the click, which browsers ask for. */
  readonly copy: () => Promise<boolean>;
}) {
  // What `Markdown` draws is cached, so the language comes from here.
  const t = useT();
  /** How the last press ended, another object each time; null after a while. */
  const [result, setResult] = useState<{ readonly copied: boolean } | null>(
    null,
  );

  useEffect(() => {
    if (result === null) {
      return;
    }
    const timer = setTimeout(() => {
      setResult(null);
    }, 2000);
    return () => {
      clearTimeout(timer);
    };
  }, [result]);

  const copied = result?.copied === true;
  return (
    <>
      <Tooltip
        label={t(label)}
        align="end"
        className="
          absolute top-0.5 right-0.5
          pointer-coarse:top-0 pointer-coarse:right-0
        "
      >
        {(trigger) => (
          <Button
            {...trigger}
            variant="ghost"
            size="icon"
            // A tint of the block's own, which lies on either bubble.
            className="
              hover:bg-current/10
              active:bg-current/20
            "
            onClick={() => {
              void copy().then((done) => {
                setResult({ copied: done });
              });
            }}
          >
            {copied ? (
              <Check aria-hidden="true" className="size-4" />
            ) : (
              <Copy aria-hidden="true" className="size-4" />
            )}
          </Button>
        )}
      </Tooltip>
      <span role="status" className="sr-only">
        {copied ? t("chat.copy.done") : null}
      </span>
      {result?.copied === false
        ? createPortal(
            <div
              role="alert"
              className="
                pointer-events-none fixed inset-x-0 toast-offset z-toast flex
                justify-center
              "
            >
              <p
                className="
                  animate-rise-in rounded-full bg-primary px-4 py-2 text-sm
                  font-medium text-primary-foreground shadow-md
                "
              >
                {t("chat.copy.failed")}
              </p>
            </div>,
            document.body,
          )
        : null}
    </>
  );
}
