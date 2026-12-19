import { cva, type VariantProps } from "class-variance-authority";
import type { ComponentProps } from "react";

import { cn } from "./cn";

export const badgeVariants = cva(
  `
    inline-flex shrink-0 items-center gap-1 rounded-full border px-2 py-0.5
    text-xs font-medium whitespace-nowrap
  `,
  {
    variants: {
      variant: {
        default: "border-transparent bg-primary text-primary-foreground",
        secondary: "border-transparent bg-secondary text-secondary-foreground",
        outline: "border-border text-foreground",
        success: "border-success/20 bg-success/10 text-success",
        warning: "border-warning/25 bg-warning/10 text-warning",
        destructive: "border-destructive/20 bg-destructive/10 text-destructive",
        idle: "border-idle/20 bg-idle/10 text-idle",
        thinking: "border-thinking/20 bg-thinking/10 text-thinking",
        working: "border-working/20 bg-working/10 text-working",
        waiting: "border-waiting/25 bg-waiting/10 text-waiting",
        blocked: "border-blocked/20 bg-blocked/10 text-blocked",
        done: "border-done/20 bg-done/10 text-done",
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
