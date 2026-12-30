import { useContext, useEffect, useState } from "react";

import { RequestError } from "../connection/http";
import type { JobLog } from "./api";
import { hasEnded, type Job } from "./jobs";
import { JobsContext, useJob } from "./useJobs";

/** How often the log of a running command is asked for while it shows. */
export const POLL_MS = 2000;

interface Loaded {
  readonly log: JobLog | null;
  /** `gone`: the engine no longer knows the command. */
  readonly problem: "failed" | "gone" | null;
}

/**
 * The log of command `id` for as long as it is on the page: loaded once, again
 * as the command ends, and while it runs every 2 seconds in sight. What was
 * loaded stays while that fails.
 */
export function useJobLog(id: number): Loaded & {
  /** The command as last heard of, from the log or since. */
  readonly job: Job | undefined;
  readonly retry: () => void;
} {
  const store = useContext(JobsContext);
  const known = useJob(id);
  const [loaded, setLoaded] = useState<Loaded>({ log: null, problem: null });
  const [attempt, setAttempt] = useState(0);
  const ended = known !== undefined && hasEnded(known.state);
  useEffect(() => {
    if (store === null) return undefined;
    const controller = new AbortController();
    const { signal } = controller;
    let timer: number | undefined;
    // Whether an answer is on its way, or the last one was for good.
    let resting = false;
    const load = () => {
      window.clearTimeout(timer);
      resting = true;
      store.read(id, signal).then(
        (log) => {
          if (signal.aborted) return;
          setLoaded({ log, problem: null });
          resting = hasEnded(store.job(id)?.state ?? log.job.state);
          wait();
        },
        (error: unknown) => {
          if (signal.aborted) return;
          const gone = error instanceof RequestError && error.status === 400;
          setLoaded(({ log }) => ({ log, problem: gone ? "gone" : "failed" }));
          resting = gone || hasEnded(store.job(id)?.state ?? "lost");
          wait();
        },
      );
    };
    const wait = () => {
      if (!resting && document.visibilityState !== "hidden") {
        timer = window.setTimeout(load, POLL_MS);
      }
    };
    const onVisibility = () => {
      window.clearTimeout(timer);
      if (!resting && document.visibilityState !== "hidden") load();
    };
    load();
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      controller.abort();
      window.clearTimeout(timer);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [store, id, ended, attempt]);
  return {
    ...loaded,
    job: known ?? loaded.log?.job,
    retry: () => {
      setLoaded(({ log }) => ({ log, problem: null }));
      setAttempt((count) => count + 1);
    },
  };
}
