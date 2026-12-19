import type { ComponentProps } from "react";

import { cn } from "./cn";

export type InputProps = ComponentProps<"input">;

/**
 * A single-line text field. On touch devices the text grows to 16px so that
 * mobile browsers do not zoom in on focus.
 */
export function Input({ className, type = "text", ...props }: InputProps) {
  return (
    <input
      data-slot="input"
      type={type}
      className={cn(
        `
          flex min-h-8 w-full min-w-0 rounded-md border border-input bg-card
          px-3 py-1 text-base text-foreground shadow-sm transition-colors
          duration-150 ease-standard
          placeholder:text-muted-foreground
          focus-visible:border-ring focus-visible:outline-2
          focus-visible:outline-offset-2 focus-visible:outline-ring
          disabled:cursor-not-allowed disabled:opacity-50
          aria-invalid:border-destructive
          pointer-coarse:min-h-11 pointer-coarse:text-lg
        `,
        className,
      )}
      {...props}
    />
  );
}
