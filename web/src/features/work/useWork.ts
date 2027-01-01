import {
  createContext,
  useCallback,
  useContext,
  useMemo,
  useSyncExternalStore,
} from "react";

import { useJobCounts } from "../jobs/useJobs";
import type { WorkStore } from "./store";
import type { Front, Tab, WorkViews } from "./views";
import type { Work } from "./work";

export interface WorkAccess {
  readonly store: WorkStore;
  readonly views: WorkViews;
  /** Whether the engine has such work; without it `store` stays empty. */
  readonly coding: boolean;
  /** Whether the engine can be asked now. */
  readonly online: boolean;
  /** What a chat is called in the chat list; null where it has none. */
  readonly chatTitle: (chatId: number) => string | null;
  readonly botName: (botId: number) => string;
}

/** Null outside the workspace. */
export const WorkContext = createContext<WorkAccess | null>(null);

const never = () => () => undefined;
const NONE: readonly Work[] = [];
const NO_TABS: readonly Tab[] = [];
const NO_COUNTS: ReadonlyMap<number, number> = new Map();
const NO_WAITING: ReadonlyMap<number, "waiting" | "asking"> = new Map();

export function useWorkAccess(): WorkAccess | null {
  return useContext(WorkContext);
}

/** For the inside of what shows only with that access. */
export function useWorkHere(): WorkAccess {
  const access = useContext(WorkContext);
  if (access === null) throw new Error("There is no work around this.");
  return access;
}

/** Every session known, those that wait for the user first. */
export function useWorks(): readonly Work[] {
  const store = useWorkAccess()?.store;
  return useSyncExternalStore(
    store?.subscribe ?? never,
    store?.all ?? (() => NONE),
  );
}

/** Those the chat `sessionId` has something to show of. */
export function useChatWorks(sessionId: bigint): readonly Work[] {
  const store = useWorkAccess()?.store;
  return useSyncExternalStore(
    store?.subscribe ?? never,
    useCallback(
      () => store?.chat(Number(sessionId)) ?? NONE,
      [store, sessionId],
    ),
  );
}

export function useWorkTabs(): readonly Tab[] {
  const views = useWorkAccess()?.views;
  return useSyncExternalStore(
    views?.subscribe ?? never,
    views?.tabs ?? (() => NO_TABS),
  );
}

/** What of the work is in front of the chat `sessionId`. */
export function useFront(sessionId: bigint): Front | null {
  const views = useWorkAccess()?.views;
  return useSyncExternalStore(
    views?.subscribe ?? never,
    useCallback(() => views?.front(sessionId) ?? null, [views, sessionId]),
  );
}

/**
 * How many background commands and sessions are at work in each chat, by
 * session ID, without those that have none.
 */
export function useRunningCounts(): ReadonlyMap<bigint, number> {
  const jobs = useJobCounts();
  const store = useWorkAccess()?.store;
  const works = useSyncExternalStore(
    store?.subscribe ?? never,
    store?.counts ?? (() => NO_COUNTS),
  );
  return useMemo(() => {
    if (works.size === 0) return jobs;
    const counts = new Map(jobs);
    for (const [chat, count] of works) {
      const id = BigInt(chat);
      counts.set(id, (counts.get(id) ?? 0) + count);
    }
    return counts;
  }, [jobs, works]);
}

/** The chats with work that waits for the user: for approval, or an answer. */
export function useWaitingChats(): ReadonlyMap<number, "waiting" | "asking"> {
  const store = useWorkAccess()?.store;
  return useSyncExternalStore(
    store?.subscribe ?? never,
    store?.waiting ?? (() => NO_WAITING),
  );
}
