import {
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";

import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
  Input,
} from "../../ui";
import { copyText } from "./copyText";

/**
 * Copies links to messages. Call `copyLink` right from a click or key press,
 * which browsers ask for, and render `feedback` once: it says "Copied.", or,
 * where the browser does not copy, shows the link selected in a dialog.
 */
export function useMessageLink(): {
  copyLink: (url: string) => void;
  feedback: ReactNode;
} {
  const [notice, setNotice] = useState("");
  /** The link the browser did not copy, while its dialog is open. */
  const [refused, setRefused] = useState<string | null>(null);
  /** What had the focus when the dialog opened. */
  const opener = useRef<Element | null>(null);
  const fieldId = useId();

  useEffect(() => {
    if (notice === "") {
      return;
    }
    const timer = setTimeout(() => {
      setNotice("");
    }, 2000);
    return () => {
      clearTimeout(timer);
    };
  }, [notice]);

  const copyLink = useCallback((url: string) => {
    void copyText(url).then((copied) => {
      if (copied) {
        setNotice("Copied.");
      } else {
        opener.current = document.activeElement;
        setNotice("");
        setRefused(url);
      }
    });
  }, []);

  const feedback = (
    <>
      <Dialog
        open={refused !== null}
        onOpenChange={(open) => {
          if (!open) {
            setRefused(null);
          }
        }}
      >
        <DialogContent
          aria-describedby={undefined}
          onCloseAutoFocus={(event) => {
            // Without a trigger Radix would focus nothing: return focus here.
            event.preventDefault();
            if (opener.current instanceof HTMLElement) {
              opener.current.focus({ preventScroll: true });
            }
          }}
        >
          <DialogHeader>
            <DialogTitle>Copy message link</DialogTitle>
          </DialogHeader>
          <div className="flex flex-col gap-2">
            <label
              htmlFor={fieldId}
              className="text-xs font-medium text-muted-foreground"
            >
              Message link
            </label>
            {/* First in the dialog, so it opens focused and selected. */}
            <Input
              id={fieldId}
              readOnly
              value={refused ?? ""}
              autoComplete="off"
              spellCheck={false}
              className="font-mono"
              onFocus={(event) => {
                event.currentTarget.select();
              }}
              onClick={(event) => {
                event.currentTarget.select();
              }}
            />
          </div>
        </DialogContent>
      </Dialog>
      {createPortal(
        <div
          role="status"
          className="
            pointer-events-none fixed inset-x-0 toast-offset z-toast flex
            justify-center
          "
        >
          {notice === "" ? null : (
            <p
              className="
                animate-rise-in rounded-full bg-primary px-4 py-2 text-sm
                font-medium text-primary-foreground shadow-md
              "
            >
              {notice}
            </p>
          )}
        </div>,
        document.body,
      )}
    </>
  );

  return { copyLink, feedback };
}
