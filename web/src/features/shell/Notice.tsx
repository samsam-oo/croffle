import type { ReactNode } from "react";
import { cn } from "../../ui";

/** A full-width strip under the top bar for connection problems and pending decisions. */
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
          flex flex-col gap-2 border-b px-4 py-2 text-sm
          sm:flex-row sm:items-center sm:justify-between
        `,
        tone === "warning" && "border-warning/25 bg-warning/10 text-foreground",
        tone === "destructive" &&
          "border-destructive/20 bg-destructive/10 text-foreground",
        tone === "neutral" && "border-border bg-muted text-foreground",
      )}
    >
      <p className="min-w-0">{children}</p>
      {actions === null ? null : (
        <div className="flex shrink-0 gap-2">{actions}</div>
      )}
    </div>
  );
}
