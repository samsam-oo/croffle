import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { isWindowHidden, subscribeWindowHidden } from "../../desktop";
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import type { ChatEvent } from "../connection";
import { watch } from "../connection/changes";
import { getSchedules, type Schedule } from "./api";

interface Loaded {
  /** Null until the first load. */
  readonly schedules: readonly Schedule[] | null;
  /** The newest load failed. */
  readonly failed: boolean;
  /** What "Today" is relative to: when this was last looked at. */
  readonly now: number;
}

export interface Schedules extends Loaded {
  /** Loads again; resolves to the list, or null if that failed. */
  readonly reload: () => Promise<readonly Schedule[] | null>;
  /** Shows a schedule as the engine answered it. */
  readonly put: (schedule: Schedule) => void;
  /** Takes one out that the engine confirmed as deleted. */
  readonly drop: (id: number) => void;
}

/**
 * Every schedule of the account: loaded when shown, whenever any device or
 * bot changes one, and on returning to the page. What is
 * shown stays during a load. A load never undoes a newer answer to a change.
 */
export function useSchedules(
  engineKey: string,
  online: boolean,
  events: readonly ChatEvent[],
): Schedules {
  const revision = useMemo(
    () => events.findLast(({ kind }) => kind === "schedules_changed")?.cursor,
    [events],
  );
  const latest = useRef(0);
  const loading = useRef(false);
  const [state, setState] = useState<Loaded>(() => ({
    schedules: null,
    failed: false,
    now: Date.now(),
  }));

  // Day labels advance without making a network request.
  useEffect(() => {
    const now = Date.now();
    const tomorrow = new Date(now);
    tomorrow.setHours(24, 0, 0, 0);
    const timer = window.setTimeout(() => {
      setState((current) => ({ ...current, now: Date.now() }));
    }, tomorrow.getTime() - now);
    return () => {
      window.clearTimeout(timer);
    };
  }, [state.now]);

  const reload = useCallback(() => {
    latest.current += 1;
    const ticket = latest.current;
    loading.current = true;
    const show = (change: Partial<Loaded>) => {
      if (ticket !== latest.current) return;
      loading.current = false;
      setState((current) => ({ ...current, ...change, now: Date.now() }));
    };
    return getSchedules(engineKey).then(
      (schedules) => {
        show({ schedules, failed: false });
        return schedules;
      },
      () => {
        show({ failed: true });
        return null;
      },
    );
  }, [engineKey]);

  useEffect(() => {
    if (online) void reload();
  }, [reload, online, revision]);

  useEffect(() => {
    const look = () => {
      if (document.visibilityState !== "visible" || isWindowHidden()) return;
      if (!online) setState((current) => ({ ...current, now: Date.now() }));
      else if (!loading.current) void reload();
    };
    const unwatch = online
      ? watch(engineKey, [RpcMethod.SCHEDULES_GET], () => {
          if (document.visibilityState === "visible" && !isWindowHidden())
            void reload();
        })
      : undefined;
    document.addEventListener("visibilitychange", look);
    const unsubscribe = subscribeWindowHidden(look);
    return () => {
      unwatch?.();
      document.removeEventListener("visibilitychange", look);
      unsubscribe();
    };
  }, [engineKey, reload, online]);

  const settle = useCallback(
    (change: (schedules: readonly Schedule[]) => readonly Schedule[]) => {
      // A load under way may have been answered before the change.
      const again = loading.current;
      latest.current += 1;
      loading.current = false;
      setState((current) => ({
        ...current,
        schedules: current.schedules && change(current.schedules),
        now: Date.now(),
      }));
      if (again) void reload();
    },
    [reload],
  );
  const put = useCallback(
    (schedule: Schedule) => {
      settle((all) => [
        ...all.filter(({ id }) => id !== schedule.id),
        schedule,
      ]);
    },
    [settle],
  );
  const drop = useCallback(
    (id: number) => {
      settle((all) => all.filter((schedule) => schedule.id !== id));
    },
    [settle],
  );

  return { ...state, reload, put, drop };
}
