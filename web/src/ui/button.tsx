import { cva, type VariantProps } from "class-variance-authority";
import type { ComponentProps } from "react";

import { cn } from "./cn";

export const buttonVariants = cva(
  `
    inline-flex min-h-8 shrink-0 cursor-pointer items-center justify-center
    rounded-full font-medium whitespace-nowrap transition-colors duration-150
    ease-standard select-none
    focus-visible:outline-2 focus-visible:outline-offset-2
    focus-visible:outline-ring
    disabled:pointer-events-none disabled:opacity-50
    aria-pressed:bg-primary aria-pressed:text-primary-foreground
    aria-pressed:hover:bg-primary/88 aria-pressed:hover:text-primary-foreground
    pointer-coarse:min-h-11
    toggle:transition-none
  `,
  {
    variants: {
      variant: {
        default: `
          bg-primary text-primary-foreground
          hover:bg-primary/88
        `,
        secondary: `
          bg-secondary text-secondary-foreground
          hover:bg-accent hover:text-accent-foreground
        `,
        outline: `
          bg-input text-foreground
          hover:bg-accent hover:text-accent-foreground
        `,
        ghost: `
          text-muted-foreground
          hover:bg-muted hover:text-foreground
        `,
        destructive: `
          bg-destructive text-destructive-foreground
          hover:bg-destructive/88
        `,
      },
      size: {
        sm: "gap-1 px-3 text-xs",
        md: "min-h-10 gap-2 px-4 text-sm",
        icon: `
          h-8 w-8
          pointer-coarse:h-12 pointer-coarse:w-12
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
 * need an `aria-label`. Toggle buttons (with `aria-pressed`) change color
 * without a transition: fading between the inverted pressed fill and the
 * plain one passes through unreadable label/fill pairs.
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
