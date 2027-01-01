import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useState,
  useSyncExternalStore,
} from "react";

import type { Job } from "./jobs";
import { NO_COUNTS, type JobStore } from "./store";

/** Null outside the workspace, where no commands are known. */
export const JobsContext = createContext<JobStore | null>(null);

/** Opens the log of a command; `opener` gets the focus back. */
export const OpenLogContext = createContext<
  (id: number, opener: HTMLElement) => void
>(() => undefined);

export function useOpenLog(): (id: number, opener: HTMLElement) => void {
  return useContext(OpenLogContext);
}

const never = () => () => undefined;
const NONE: readonly Job[] = [];

/**
 * How many commands run in each chat, by session ID, without those that have
 * none. The map is the same until a number changes.
 */
export function useJobCounts(): ReadonlyMap<bigint, number> {
  const store = useContext(JobsContext);
  return useSyncExternalStore(
    store?.subscribe ?? never,
    store?.counts ?? (() => NO_COUNTS),
  );
}

/**
 * The known commands of a chat on the page, oldest first: those that run and
 * the latest that ended. The list is the same until one of them changes.
 */
export function useChatJobs(sessionId: bigint): readonly Job[] {
  const store = useContext(JobsContext);
  useEffect(() => store?.open(sessionId), [store, sessionId]);
  return useSyncExternalStore(
    store?.subscribe ?? never,
    useCallback(() => store?.chat(sessionId) ?? NONE, [store, sessionId]),
  );
}

/** The commands that run in any chat, newest first. */
export function useRunningJobs(): readonly Job[] {
  const store = useContext(JobsContext);
  return useSyncExternalStore(
    store?.subscribe ?? never,
    store?.running ?? (() => NONE),
  );
}

/** What is known of command `id` apart from the event that tells of it. */
export function useJob(id: number): Job | undefined {
  const store = useContext(JobsContext);
  return useSyncExternalStore(
    store?.subscribe ?? never,
    useCallback(() => store?.job(id), [store, id]),
  );
}

/** Whether the engine can show the log of a command. */
export function useJobLogs(): boolean {
  const store = useContext(JobsContext);
  return store !== null;
}

export interface Stopping {
  /** It was asked to stop, here or elsewhere, and has not ended yet. */
  readonly stopping: boolean;
  /** Asking it to stop failed when it was last tried from here. */
  readonly failed: boolean;
  readonly stop: () => void;
}

export function useStopJob({ id, state }: Pick<Job, "id" | "state">): Stopping {
  const store = useContext(JobsContext);
  const asked = useSyncExternalStore(
    store?.subscribe ?? never,
    useCallback(() => store?.isStopping(id) ?? false, [store, id]),
  );
  const [failed, setFailed] = useState(false);
  const stopping = asked || state === "stopping";
  return {
    stopping,
    failed: failed && state === "running",
    stop: () => {
      if (store === null || stopping) return;
      setFailed(false);
      store.stop(id).catch(() => {
        setFailed(true);
      });
    },
  };
}
