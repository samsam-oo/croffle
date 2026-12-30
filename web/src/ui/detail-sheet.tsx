import { XIcon } from "lucide-react";
import type { ReactNode, RefObject } from "react";

import { t } from "../i18n";
import { Button } from "./button";
import {
  BottomSheetContent,
  Dialog,
  DialogClose,
  DialogDescription,
  DialogTitle,
  type DialogContentProps,
} from "./dialog";

/**
 * How the panel of a dialog that shows the details of something in a list or
 * a message behaves, at any width. Its keys and clicks do not reach the React
 * parents, such as a row whose own Escape closes what it opened. Pointer
 * events do, because Radix tells presses inside from those outside with them.
 * The focus starts on the panel, so no keyboard opens, and ends on
 * `returnFocus` unless it already went elsewhere, such as to the page that
 * Back opened. Escape goes first to what carries `data-settings-escape`, then
 * to `onEscape` while there is one, and only then closes the dialog.
 */
export function detailContentProps(
  returnFocus: RefObject<HTMLElement | null>,
  onEscape: (() => void) | undefined,
) {
  return {
    tabIndex: -1,
    onOpenAutoFocus: (event) => {
      event.preventDefault();
      const content = event.currentTarget;
      if (content instanceof HTMLElement) {
        content.focus({ preventScroll: true });
      }
    },
    onCloseAutoFocus: (event) => {
      event.preventDefault();
      const focused = document.activeElement;
      if (focused === null || focused === document.body) {
        returnFocus.current?.focus({ preventScroll: true });
      }
    },
    onEscapeKeyDown: (event) => {
      // As in the Settings window: what is open inside closes itself.
      const { target } = event;
      if (
        target instanceof Element &&
        target.closest("[data-settings-escape]") !== null
      ) {
        event.preventDefault();
      } else if (onEscape !== undefined) {
        event.preventDefault();
        onEscape();
      }
    },
    onKeyDown: (event) => {
      event.stopPropagation();
    },
    onClick: (event) => {
      event.stopPropagation();
    },
  } satisfies DialogContentProps;
}

/**
 * On a phone, what a wide window opens inside a list or a message, in a
 * sheet from the bottom. Open for as long as it is rendered: `onClose` runs
 * on Close, Escape, a press on the scrim, and a swipe down on the handle,
 * and the caller then stops rendering it, in a `DialogExit`, which lets it
 * leave. The handle, title, Close, and `footer` stay while the rest scrolls;
 * a very long title scrolls by itself.
 * For its keys and its focus see `detailContentProps`.
 */
export function DetailSheet({
  title,
  description,
  action,
  onClose,
  onEscape,
  returnFocus,
  instant,
  footer,
  children,
}: {
  readonly title: ReactNode;
  /** For assistive technology only. */
  readonly description: ReactNode;
  /** An icon button right before Close, such as one for more actions. */
  readonly action?: ReactNode;
  readonly onClose: () => void;
  /** Takes Escape instead, such as to take back a question. */
  readonly onEscape?: (() => void) | undefined;
  readonly returnFocus: RefObject<HTMLElement | null>;
  /** Without an exit, for what shows or takes a secret; see `Dialog`. */
  readonly instant?: boolean | undefined;
  /** What stays in reach below, such as the buttons of a long form. */
  readonly footer?: ReactNode;
  readonly children: ReactNode;
}) {
  return (
    <Dialog
      open
      instant={instant}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <BottomSheetContent
        className="
          detail-sheet-height
          focus:outline-none
        "
        onDismiss={onClose}
        {...detailContentProps(returnFocus, onEscape)}
      >
        {/* The Close icon ends in line with the content at either size. */}
        <div
          className="
            flex shrink-0 items-start gap-2 pr-2 pl-4
            pointer-coarse:pr-0
          "
        >
          <div
            className="
              min-w-0 flex-1 py-1
              pointer-coarse:py-3
            "
          >
            <DialogTitle
              className="
                detail-sheet-title overflow-y-auto overscroll-contain
                leading-normal wrap-anywhere
              "
            >
              {title}
            </DialogTitle>
          </div>
          <div className="flex shrink-0">
            {action}
            <DialogClose asChild>
              <Button
                variant="ghost"
                size="icon"
                aria-label={t("common.close")}
              >
                <XIcon aria-hidden="true" className="size-4" />
              </Button>
            </DialogClose>
          </div>
        </div>
        <DialogDescription className="sr-only">{description}</DialogDescription>
        <div
          className="
            min-h-0 overflow-y-auto overscroll-contain
            last:scroll-bottom
          "
        >
          <div className="flex min-w-0 flex-col gap-3 px-4 py-1">
            {children}
          </div>
        </div>
        {footer === undefined ? null : (
          <div className="min-w-0 shrink-0 px-4 pt-3 safe-bottom">{footer}</div>
        )}
      </BottomSheetContent>
    </Dialog>
  );
}
