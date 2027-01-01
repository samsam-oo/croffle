import { useT } from "../../i18n";
import { cn, ConfirmButton } from "../../ui";
import type { Stopping } from "./useJobs";

/**
 * Asks a running command to stop, on the second press. It keeps the focus
 * while it waits, and about its width, though that says more.
 */
export function StopButton({
  name,
  stopping: { stopping, stop },
  size = "sm",
  className,
}: {
  readonly name: string;
  readonly stopping: Stopping;
  /** `md` among the buttons of a dialog. */
  readonly size?: "sm" | "md";
  readonly className?: string;
}) {
  const t = useT();
  return (
    <ConfirmButton
      variant="secondary"
      size={size}
      subject={stopping}
      aria-disabled={stopping || undefined}
      aria-label={t(stopping ? "jobs.stoppingOf" : "jobs.stopOf", { name })}
      onConfirm={stop}
      className={cn(
        "aria-disabled:pointer-events-none aria-disabled:opacity-50",
        size === "sm" && "rounded-full",
        size === "sm" && stopping && "bg-transparent px-1",
        className,
      )}
    >
      {t(stopping ? "jobs.stopping" : "jobs.stop")}
    </ConfirmButton>
  );
}

/** Why it still runs after Stop, right where that was pressed. */
export function StopProblem({ failed }: Pick<Stopping, "failed">) {
  const t = useT();
  return failed ? (
    <p role="alert" className="text-xs text-destructive">
      {t("jobs.stopFailed")}
    </p>
  ) : null;
}
