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
  DialogDescription,
  DialogHeader,
  DialogTitle,
  Input,
} from "../../ui";

/** The older copy command, which browsers may drop at any time. */
interface CopyCommand {
  readonly execCommand?: (command: "copy") => boolean;
}

/**
 * Copies `text` with the older copy command, the only one a page on plain
 * HTTP has, and returns whether the browser did: it may refuse by an answer
 * or by throwing. The command copies the page's selection, so a hidden element
 * holds the text for that moment; the selection and the focus from before are
 * put back.
 */
function copyBySelection(text: string): boolean {
  const page: CopyCommand = document;
  const selection = document.getSelection();
  if (page.execCommand === undefined || selection === null) {
    return false;
  }
  const { anchorNode, anchorOffset, focusNode, focusOffset } = selection;
  const focused = document.activeElement;
  const holder = document.createElement("span");
  holder.className = "sr-only";
  holder.textContent = text;
  holder.addEventListener("copy", (event) => {
    // Only the text itself, without the element's formatting.
    if (event.clipboardData !== null) {
      event.clipboardData.setData("text/plain", text);
      event.preventDefault();
    }
  });
  document.body.append(holder);
  try {
    selection.selectAllChildren(holder);
    return page.execCommand("copy");
  } catch {
    return false;
  } finally {
    if (anchorNode === null || focusNode === null) {
      selection.removeAllRanges();
    } else {
      selection.setBaseAndExtent(
        anchorNode,
        anchorOffset,
        focusNode,
        focusOffset,
      );
    }
    holder.remove();
    // Some browsers move the focus along with the selection.
    if (focused instanceof HTMLElement && focused !== document.activeElement) {
      focused.focus({ preventScroll: true });
    }
  }
}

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
    const copied = () => {
      setNotice("Copied.");
    };
    const show = () => {
      opener.current = document.activeElement;
      setNotice("");
      setRefused(url);
    };
    // The Clipboard API exists only in secure contexts.
    const clipboard = navigator.clipboard as Clipboard | undefined;
    if (clipboard !== undefined) {
      clipboard.writeText(url).then(copied, show);
    } else if (copyBySelection(url)) {
      copied();
    } else {
      show();
    }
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
            <DialogDescription>
              The browser did not copy the link. Select it here and copy it
              yourself.
            </DialogDescription>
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
