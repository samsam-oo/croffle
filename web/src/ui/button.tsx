import { cva, type VariantProps } from "class-variance-authority";
import type { ComponentProps } from "react";

import { cn } from "./cn";

export const buttonVariants = cva(
  `
    inline-flex min-h-8 shrink-0 cursor-pointer items-center justify-center
    rounded-md border border-transparent font-medium whitespace-nowrap
    transition-colors duration-150 ease-standard select-none
    focus-visible:outline-2 focus-visible:outline-offset-2
    focus-visible:outline-ring
    disabled:pointer-events-none disabled:opacity-50
    pointer-coarse:min-h-11
  `,
  {
    variants: {
      variant: {
        default: `
          bg-primary text-primary-foreground shadow-sm
          hover:bg-primary/88
        `,
        secondary: `
          bg-secondary text-secondary-foreground
          hover:bg-accent
        `,
        outline: `
          border-border bg-card text-foreground shadow-sm
          hover:bg-accent hover:text-accent-foreground
        `,
        ghost: `
          text-muted-foreground
          hover:bg-accent hover:text-accent-foreground
        `,
        destructive: `
          bg-destructive text-destructive-foreground shadow-sm
          hover:bg-destructive/88
        `,
      },
      size: {
        sm: "gap-1 px-2 text-xs",
        md: "gap-2 px-3 text-sm",
        icon: `
          h-8 w-8
          pointer-coarse:h-11 pointer-coarse:w-12
        `,
      },
    },
    defaultVariants: {
      variant: "default",
      size: "md",
    },
  },
);

export type ButtonProps = ComponentProps<"button"> &
  VariantProps<typeof buttonVariants>;

/**
 * A button. `type` defaults to "button"; icon-only buttons (`size="icon"`)
 * need an `aria-label`.
 */
export function Button({
  className,
  variant,
  size,
  type = "button",
  ...props
}: ButtonProps) {
  return (
    <button
      data-slot="button"
      type={type}
      className={cn(buttonVariants({ variant, size }), className)}
      {...props}
    />
  );
}
