import { useEffect, useState } from "react";

import { t, useLocale, type PlainKey } from "../../i18n";
import { duration } from "./duration";
import { tookMs, type Job, type JobState } from "./jobs";

export const STATES: Readonly<Record<JobState, PlainKey>> = {
  running: "jobs.runs",
  stopping: "jobs.stopping",
  succeeded: "jobs.succeeded",
  failed: "jobs.failed",
  stopped: "jobs.stopped",
  lost: "jobs.lost",
};

const since = (startedAtMs: number) => Math.max(0, Date.now() - startedAtMs);

/**
 * The time since `startedAtMs`, each second. Only this text renders for it,
 * and all that count from one start change at the same moment.
 */
export function Elapsed({ startedAtMs }: { readonly startedAtMs: number }) {
  useLocale();
  const [ms, setMs] = useState(() => since(startedAtMs));
  useEffect(() => {
    let timer = 0;
    const wait = () => {
      timer = window.setTimeout(
        () => {
          setMs(since(startedAtMs));
          wait();
        },
        1000 - (since(startedAtMs) % 1000),
      );
    };
    wait();
    return () => {
      window.clearTimeout(timer);
    };
  }, [startedAtMs]);
  return <span className="tabular-nums">{duration(ms)}</span>;
}

/** How a command ended and how long it took, as far as known. */
export function endText(state: JobState, took: number | null): string {
  return took === null
    ? t(STATES[state])
    : t("jobs.stateFor", { state: t(STATES[state]), duration: duration(took) });
}

/** The time a command has run so far, or how it ended and how long it took. */
export function JobTime({ job }: { readonly job: Job }) {
  useLocale();
  return job.state === "running" || job.state === "stopping" ? (
    <Elapsed key={job.startedAtMs} startedAtMs={job.startedAtMs} />
  ) : (
    <span className="tabular-nums">{endText(job.state, tookMs(job))}</span>
  );
}
