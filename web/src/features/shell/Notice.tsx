import type { ReactNode } from "react";

/**
 * A pending decision as a quiet card in the rail: a lead line, one line of
 * detail, and its actions. `label` names the region.
 */
export function Notice({
  label,
  lead,
  children,
  actions,
}: {
  readonly label: string;
  readonly lead: ReactNode;
  readonly children: ReactNode;
  readonly actions: ReactNode;
}) {
  return (
    <div
      role="region"
      aria-label={label}
      className="
        flex shrink-0 flex-col gap-3 rounded-xl bg-surface-raised p-4
        motion-safe:animate-rise-in
      "
    >
      <div className="flex flex-col gap-1 text-sm">
        <p className="font-medium text-foreground">{lead}</p>
        <p className="text-muted-foreground">{children}</p>
      </div>
      <div className="flex flex-wrap items-center gap-2">{actions}</div>
    </div>
  );
}
