import { useContext } from "react";

import { useT } from "../../i18n";
import { Button, cn } from "../../ui";
import { OpenLogContext, useJobLogs, type Stopping } from "./useJobs";

/** Opens the log of a command; nothing where the engine has none to show. */
export function LogButton({
  id,
  name,
  className,
}: {
  readonly id: number;
  /** What the command is called, for assistive technology. */
  readonly name: string;
  readonly className?: string;
}) {
  const t = useT();
  const openLog = useContext(OpenLogContext);
  return useJobLogs() ? (
    <Button
      variant="ghost"
      size="sm"
      aria-haspopup="dialog"
      aria-label={t("jobs.viewLogOf", { name })}
      onClick={(event) => {
        openLog(id, event.currentTarget);
      }}
      className={cn("font-normal", className)}
    >
      {t("jobs.viewLog")}
    </Button>
  ) : null;
}

/**
 * Asks a running command to stop. It keeps the focus while it waits, and about
 * its width, though that says more.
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
    <Button
      variant="secondary"
      size={size}
      aria-disabled={stopping || undefined}
      aria-label={t(stopping ? "jobs.stoppingOf" : "jobs.stopOf", { name })}
      onClick={stop}
      className={cn(
        "aria-disabled:pointer-events-none aria-disabled:opacity-50",
        size === "sm" && "rounded-full",
        size === "sm" && stopping && "bg-transparent px-1",
        className,
      )}
    >
      {t(stopping ? "jobs.stopping" : "jobs.stop")}
    </Button>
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
