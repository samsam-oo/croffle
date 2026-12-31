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
  DialogBody,
  DialogContent,
  DialogHeader,
  DialogTitle,
  Input,
} from "../../ui";
import { copyText } from "../../copyText";
import { useT, type PlainKey } from "../../i18n";

/** How long what went wrong shows, and that something was copied. */
const PROBLEM_MS = 5000;
const COPIED_MS = 2000;

/**
 * Copies messages and links to them. Call `copyLink` or `copyMessage` right
 * from a click or key press, which browsers ask for, and render `feedback`
 * once: it says "Copied.", or, where the browser does not copy, so for a
 * message and shows a link selected in a dialog. `tell` says there what went
 * wrong with something else.
 */
export function useMessageLink(): {
  copyLink: (url: string) => void;
  copyMessage: (text: string) => void;
  tell: (problem: () => string) => void;
  feedback: ReactNode;
} {
  const t = useT();
  const [notice, setNotice] = useState<
    PlainKey | { readonly problem: () => string } | null
  >(null);
  /** The link the browser did not copy, while its dialog is open. */
  const [refused, setRefused] = useState<string | null>(null);
  /** What had the focus when the dialog opened. */
  const opener = useRef<Element | null>(null);
  const field = useRef<HTMLInputElement>(null);
  const fieldId = useId();

  useEffect(() => {
    if (notice === null) {
      return;
    }
    const timer = setTimeout(
      () => {
        setNotice(null);
      },
      typeof notice === "string" ? COPIED_MS : PROBLEM_MS,
    );
    return () => {
      clearTimeout(timer);
    };
  }, [notice]);

  const copyLink = useCallback((url: string) => {
    void copyText(url).then((copied) => {
      if (copied) {
        setNotice("menu.copied");
      } else {
        opener.current = document.activeElement;
        setNotice(null);
        setRefused(url);
      }
    });
  }, []);

  const copyMessage = useCallback((text: string) => {
    void copyText(text).then((copied) => {
      setNotice(copied ? "menu.copied" : "menu.copyFailed");
    });
  }, []);

  const tell = useCallback((problem: () => string) => {
    setNotice({ problem });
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
          onOpenAutoFocus={(event) => {
            // Opens with the link selected, after a tap too: a read-only
            // field brings up no keyboard.
            event.preventDefault();
            field.current?.focus({ preventScroll: true });
          }}
          onCloseAutoFocus={(event) => {
            // Without a trigger Radix would focus nothing: return focus here.
            event.preventDefault();
            if (opener.current instanceof HTMLElement) {
              opener.current.focus({ preventScroll: true });
            }
          }}
        >
          <DialogHeader>
            <DialogTitle>{t("menu.copyMessageLink")}</DialogTitle>
          </DialogHeader>
          <DialogBody className="gap-2">
            <label
              htmlFor={fieldId}
              className="text-xs font-medium text-muted-foreground"
            >
              {t("chat.link.label")}
            </label>
            <Input
              ref={field}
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
          </DialogBody>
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
          {notice === null ? null : (
            <p
              className="
                animate-rise-in rounded-full bg-primary px-4 py-2 text-sm
                font-medium text-primary-foreground shadow-md
              "
            >
              {typeof notice === "string" ? t(notice) : notice.problem()}
            </p>
          )}
        </div>,
        document.body,
      )}
    </>
  );

  return { copyLink, copyMessage, tell, feedback };
}
