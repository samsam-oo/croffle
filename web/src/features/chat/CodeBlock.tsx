import { Check, Copy } from "lucide-react";
import { createContext, use, useEffect, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";

import { Button, codeSource, Tooltip } from "../../ui";
import { copyText } from "../../copyText";

/** Whether more of the message around may still come, or is still to show. */
export const Writing = createContext(false);

/** Copies `text`, and says for a moment whether that worked. */
function CopyCode({ text }: { readonly text: string }) {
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
        label="Copy code"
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
              void copyText(text).then((done) => {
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
        {copied ? "Copied." : null}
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
                Copy failed.
              </p>
            </div>,
            document.body,
          )
        : null}
    </>
  );
}

/**
 * A code block of a message, `children` as its code, with a button in its top
 * right corner that copies `text`. The code scrolls sideways beside the
 * button, whose room is kept free from the start, so nothing moves once it
 * shows. `text` is null while only a part of the block shows; one that is not
 * `closed` could still grow, so it has no button while the message is written.
 */
export function CodeBlock({
  text,
  closed,
  children,
}: {
  readonly text: string | null;
  readonly closed: boolean;
  readonly children: ReactNode;
}) {
  return (
    <div
      className="
        relative flex max-w-full items-center rounded-lg bg-current/10 pr-10
        pointer-coarse:min-h-12 pointer-coarse:pr-12
      "
    >
      <pre
        ref={codeSource(text)}
        className="
          min-w-0 flex-1 overflow-x-auto py-2 pr-1 pl-3 font-mono text-base
          whitespace-pre
          lg:text-xs lg:leading-normal
          pointer-coarse:py-3
        "
      >
        <code>{children}</code>
      </pre>
      {text !== null && text !== "" && (closed || !use(Writing)) ? (
        <CopyCode text={text} />
      ) : null}
    </div>
  );
}
