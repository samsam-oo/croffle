import type { ComponentProps } from "react";

import { cn } from "./cn";

export type TextareaProps = ComponentProps<"textarea">;

/**
 * A multi-line text field. It grows with its content where the browser
 * supports `field-sizing` (elsewhere `rows` sets the height), scrolls beyond
 * about four lines (`max-h-24`), and on touch devices the
 * text grows to 16px so that mobile browsers do not zoom in on focus. Bound
 * the input with `maxLength`; Enter inserts a newline and never submits.
 */
export function Textarea({ className, ...props }: TextareaProps) {
  return (
    <textarea
      data-slot="textarea"
      className={cn(
        `
          flex field-sizing-content max-h-24 min-h-10 w-full min-w-0 resize-none
          overflow-y-auto rounded-xl bg-input px-4 py-2 text-base
          wrap-break-word whitespace-pre-wrap text-foreground transition-colors
          duration-150 ease-standard
          placeholder:text-muted-foreground
          focus-visible:outline-2 focus-visible:outline-offset-2
          focus-visible:outline-ring
          disabled:cursor-not-allowed disabled:opacity-50
          aria-invalid:inset-ring-2 aria-invalid:inset-ring-destructive
          pointer-coarse:min-h-11 pointer-coarse:text-lg
        `,
        className,
      )}
      {...props}
    />
  );
}
