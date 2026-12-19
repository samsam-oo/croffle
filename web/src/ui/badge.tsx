import { cva, type VariantProps } from "class-variance-authority";
import type { ComponentProps } from "react";

import { cn } from "./cn";

export const badgeVariants = cva(
  `
    inline-flex shrink-0 items-center gap-1 rounded-full px-2 py-0.5 text-xs
    font-medium whitespace-nowrap
  `,
  {
    variants: {
      variant: {
        default: "bg-primary text-primary-foreground",
        secondary: "bg-secondary text-secondary-foreground",
        outline: "bg-input text-foreground",
        success: "bg-success/10 text-success",
        warning: "bg-warning/10 text-warning",
        destructive: "bg-destructive/10 text-destructive",
        idle: "bg-idle/10 text-idle",
        thinking: "bg-thinking/10 text-thinking",
        working: "bg-working/10 text-working",
        waiting: "bg-waiting/10 text-waiting",
        blocked: "bg-blocked/10 text-blocked",
        done: "bg-done/10 text-done",
      },
    },
    defaultVariants: {
      variant: "default",
    },
  },
);

export type BadgeProps = ComponentProps<"span"> &
  VariantProps<typeof badgeVariants> & {
    /** Shows a leading status dot in the badge color. */
    dot?: boolean;
  };

export function Badge({
  className,
  variant,
  dot = false,
  children,
  ...props
}: BadgeProps) {
  return (
    <span
      data-slot="badge"
      className={cn(badgeVariants({ variant }), className)}
      {...props}
    >
      {dot ? (
        <span
          data-slot="badge-dot"
          aria-hidden="true"
          className="h-2 w-2 shrink-0 rounded-full bg-current"
        />
      ) : null}
      {children}
    </span>
  );
}
