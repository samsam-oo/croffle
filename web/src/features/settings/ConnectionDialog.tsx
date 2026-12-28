import type { ReactNode, RefObject } from "react";

import {
  detailContentProps,
  DetailSheet,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
  usePhoneLayout,
} from "../../ui";

/**
 * The details of one connection, opened from its row: a centered dialog, or
 * a `DetailSheet` on a phone, with the same contents and the same keys and
 * focus. Open for as long as it is rendered. The title, `action`, and Close
 * stay while the rest scrolls.
 */
export function ConnectionDialog({
  title,
  description,
  action,
  onClose,
  onEscape,
  returnFocus,
  instant,
  children,
}: {
  readonly title: string;
  /** For assistive technology only. */
  readonly description: string;
  /** An icon button right before Close. */
  readonly action: ReactNode;
  readonly onClose: () => void;
  /** Takes Escape instead while set, such as to take back a question. */
  readonly onEscape: (() => void) | undefined;
  readonly returnFocus: RefObject<HTMLElement | null>;
  /** Without an exit, for what shows or takes a secret; see `Dialog`. */
  readonly instant?: boolean | undefined;
  readonly children: ReactNode;
}) {
  const phone = usePhoneLayout();
  if (phone) {
    return (
      <DetailSheet
        title={title}
        description={description}
        action={action}
        onClose={onClose}
        onEscape={onEscape}
        returnFocus={returnFocus}
        instant={instant}
      >
        {children}
      </DetailSheet>
    );
  }
  return (
    <Dialog
      open
      instant={instant}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <DialogContent
        {...detailContentProps(returnFocus, onEscape)}
        className="
          max-h-full mcp-dialog-width gap-0 overflow-hidden p-0
          focus:outline-none
        "
      >
        {/* The dialog's own Close follows `action`, in the space at the end. */}
        <div
          className="
            flex shrink-0 items-start gap-2 pt-4 pr-12 pl-4
            pointer-coarse:pt-2 pointer-coarse:pr-16
          "
        >
          <DialogTitle
            className="
              min-w-0 flex-1 py-1 wrap-anywhere
              pointer-coarse:py-3
            "
          >
            {title}
          </DialogTitle>
          <div className="flex shrink-0">{action}</div>
        </div>
        <DialogDescription className="sr-only">{description}</DialogDescription>
        <div className="min-h-0 overflow-y-auto overscroll-contain">
          <div className="flex min-w-0 flex-col gap-3 px-4 pt-1 pb-4">
            {children}
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}
