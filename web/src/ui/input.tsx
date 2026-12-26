import type { ComponentProps } from "react";

import { cn } from "./cn";

export type InputProps = ComponentProps<"input"> & {
  readonly compact?: boolean;
};

/**
 * A single-line text field on a soft neutral fill that deepens on hover and
 * lifts to the raised tone while focused. On touch devices the text grows to
 * 16px so that mobile browsers do not zoom in on focus.
 */
export function Input({
  className,
  compact,
  type = "text",
  ...props
}: InputProps) {
  return (
    <input
      data-slot="input"
      type={type}
      className={cn(
        `
          flex w-full min-w-0 bg-input px-3 text-foreground transition-colors
          duration-150 ease-standard
          placeholder:text-muted-foreground
          hover:bg-muted
          focus-visible:bg-surface-raised focus-visible:outline-2
          focus-visible:outline-offset-2 focus-visible:outline-field-ring
          disabled:cursor-not-allowed disabled:opacity-50
          aria-invalid:inset-ring-2 aria-invalid:inset-ring-destructive
          pointer-coarse:min-h-11 pointer-coarse:text-lg
        `,
        compact
          ? "min-h-8 rounded-md py-0 text-sm"
          : "min-h-10 rounded-lg py-2 text-base",
        className,
      )}
      {...props}
    />
  );
}
