import * as DialogPrimitive from "@radix-ui/react-dialog";
import { XIcon } from "lucide-react";
import type { ComponentProps } from "react";

import { Button } from "./button";
import { cn } from "./cn";

/**
 * Dialog root. Uncontrolled (`defaultOpen`) or controlled (`open` +
 * `onOpenChange`). Radix provides the focus trap, Escape and outside-click
 * dismissal, hiding the rest of the page from assistive technology, and focus
 * return to the trigger; tokens.css locks page scrolling while a
 * `DialogContent` is open.
 */
export function Dialog(props: ComponentProps<typeof DialogPrimitive.Root>) {
  return <DialogPrimitive.Root data-slot="dialog" {...props} />;
}

/** Opens the dialog. Use `asChild` to render a `Button`. */
export function DialogTrigger(
  props: ComponentProps<typeof DialogPrimitive.Trigger>,
) {
  return <DialogPrimitive.Trigger data-slot="dialog-trigger" {...props} />;
}

/** Closes the dialog. Use `asChild` to render a `Button`. */
export function DialogClose(
  props: ComponentProps<typeof DialogPrimitive.Close>,
) {
  return <DialogPrimitive.Close data-slot="dialog-close" {...props} />;
}

export type DialogContentProps = ComponentProps<
  typeof DialogPrimitive.Content
> & {
  /** Accessible name of the built-in close button. */
  closeLabel?: string;
};

/**
 * The dialog panel, rendered in a portal over a scrim. The scrim is also the
 * scroll container, so tall content scrolls instead of being clipped; a
 * pointer press on it dismisses the dialog. Always include a `DialogTitle`
 * and a `DialogDescription`. The scrim is a plain element rather than
 * `DialogPrimitive.Overlay`, whose scroll lock injects `<style>` elements that
 * the engine's Content Security Policy refuses.
 */
export function DialogContent({
  className,
  children,
  closeLabel = "Close",
  ...props
}: DialogContentProps) {
  return (
    <DialogPrimitive.Portal>
      <div
        data-slot="dialog-overlay"
        className="
          pointer-events-auto fixed inset-0 z-overlay flex animate-fade-in
          overflow-y-auto overscroll-contain bg-overlay px-4 pt-4 safe-bottom
        "
      >
        <DialogPrimitive.Content
          data-slot="dialog-content"
          className={cn(
            `
              relative z-modal m-auto flex w-full min-w-0 animate-dialog-in
              flex-col gap-5 rounded-2xl bg-surface-raised p-6 wrap-break-word
              text-foreground shadow-md
              sm:w-2/3
              md:w-3/5
              lg:w-2/5
              xl:w-1/3
            `,
            className,
          )}
          {...props}
        >
          {children}
          <DialogPrimitive.Close asChild>
            <Button
              variant="ghost"
              size="icon"
              aria-label={closeLabel}
              className="absolute top-4 right-4"
            >
              <XIcon aria-hidden="true" className="size-4" />
            </Button>
          </DialogPrimitive.Close>
        </DialogPrimitive.Content>
      </div>
    </DialogPrimitive.Portal>
  );
}

export function DialogHeader({ className, ...props }: ComponentProps<"div">) {
  return (
    <div
      data-slot="dialog-header"
      className={cn("flex flex-col gap-1 pr-10", className)}
      {...props}
    />
  );
}

export function DialogFooter({ className, ...props }: ComponentProps<"div">) {
  return (
    <div
      data-slot="dialog-footer"
      className={cn(
        `
          flex flex-col-reverse gap-2
          sm:flex-row sm:justify-end
        `,
        className,
      )}
      {...props}
    />
  );
}

export function DialogTitle({
  className,
  ...props
}: ComponentProps<typeof DialogPrimitive.Title>) {
  return (
    <DialogPrimitive.Title
      data-slot="dialog-title"
      className={cn(
        "text-lg leading-tight font-semibold tracking-tight",
        className,
      )}
      {...props}
    />
  );
}

export function DialogDescription({
  className,
  ...props
}: ComponentProps<typeof DialogPrimitive.Description>) {
  return (
    <DialogPrimitive.Description
      data-slot="dialog-description"
      className={cn("text-sm text-muted-foreground", className)}
      {...props}
    />
  );
}
