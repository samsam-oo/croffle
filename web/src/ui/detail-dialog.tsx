import type { ReactNode, RefObject } from "react";

import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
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
 * The details of something in a list or a message, or a form about it, in the
 * same panel as every dialog. Open for as long as it is rendered: `onClose`
 * runs however it is closed, and the caller then stops rendering it, in a
 * `DialogExit`, which lets it leave. Title, `action`, Close, and `footer`
 * stay while the rest scrolls; a very long title scrolls by itself.
 * For its keys and its focus see `detailContentProps`.
 */
export function DetailDialog({
  title,
  description,
  action,
  onClose,
  onEscape,
  returnFocus,
  instant,
  size,
  dismiss,
  dirty,
  busy = false,
  footer,
  children,
}: {
  readonly title: ReactNode;
  /** For assistive technology only. */
  readonly description: ReactNode;
  /** An icon button right before Close, such as one for more actions. */
  readonly action?: ReactNode;
  readonly onClose: () => void;
  /** Takes Escape instead while set, such as to take back a question. */
  readonly onEscape?: (() => void) | undefined;
  readonly returnFocus: RefObject<HTMLElement | null>;
  /** Without an exit, for what shows or takes a secret; see `Dialog`. */
  readonly instant?: boolean | undefined;
  readonly size?: "form" | "wide";
  /** What closes it; see `DialogContent`. */
  readonly dismiss?: DialogContentProps["dismiss"];
  readonly dirty?: boolean;
  readonly busy?: boolean;
  /** The buttons of a `DialogFooter`. */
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
      <DialogContent
        {...(size === undefined ? {} : { size })}
        {...(dismiss === undefined ? {} : { dismiss })}
        {...(dirty === undefined ? {} : { dirty })}
        aria-busy={busy || undefined}
        {...detailContentProps(returnFocus, onEscape)}
      >
        <DialogHeader action={action}>
          <DialogTitle className="dialog-title-scroll">{title}</DialogTitle>
          <DialogDescription className="sr-only">
            {description}
          </DialogDescription>
        </DialogHeader>
        <DialogBody>{children}</DialogBody>
        {footer === undefined || footer === null ? null : (
          <DialogFooter>{footer}</DialogFooter>
        )}
      </DialogContent>
    </Dialog>
  );
}
