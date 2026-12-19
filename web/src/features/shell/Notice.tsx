import type { ReactNode } from "react";
import { cn } from "../../ui";

/**
 * A tinted, borderless card under the top bar for connection problems and
 * pending decisions.
 */
export function Notice({
  tone,
  role,
  label,
  children,
  actions,
}: {
  readonly tone: "warning" | "destructive" | "neutral";
  readonly role: "alert" | "status" | "region";
  /** Accessible name; required for a region. */
  readonly label: string | null;
  readonly children: ReactNode;
  readonly actions: ReactNode;
}) {
  return (
    <div
      role={role}
      aria-label={label ?? undefined}
      className={cn(
        `
          mx-3 mt-3 flex shrink-0 flex-col gap-3 rounded-xl px-4 py-3 text-sm
          text-foreground
          sm:mx-5 sm:flex-row sm:items-center sm:justify-between
        `,
        tone === "warning" && "bg-warning/10",
        tone === "destructive" && "bg-destructive/10",
        tone === "neutral" && "bg-surface",
      )}
    >
      <p className="min-w-0">{children}</p>
      {actions === null ? null : (
        <div className="flex shrink-0 flex-wrap items-center gap-2">
          {actions}
        </div>
      )}
    </div>
  );
}
