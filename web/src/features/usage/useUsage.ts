import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { isWindowHidden, subscribeWindowHidden } from "../../desktop";
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import type { ChatEvent } from "../connection";
import { watch } from "../connection/changes";
import { getUsage, type Usage } from "./api";
import { dayIn, rangeOf, type Period, type Range } from "./period";

/** A run's record is written just after its reply. */
const SETTLE_MS = 1_500;

/** What ends a run. */
const ENDS: ReadonlySet<string> = new Set([
  "assistant",
  "ai_failed",
  "ai_cancelled",
]);

export interface Loaded {
  readonly usage: Usage;
  readonly range: Range;
  /** The day it was asked for. */
  readonly today: string;
  readonly etag: string | null;
}

interface State {
  /** The newest answer for each period looked at. */
  readonly loaded: Readonly<Partial<Record<Period, Loaded>>>;
  /** The period whose newest load failed. */
  readonly failed: Period | null;
}

/**
 * What was used in `period`, on the days of this device's time zone: read when
 * shown, shortly after a run ends, and on pushed changes while the page is
 * visible. What is shown stays during a load and after one that failed.
 */
export function useUsage(
  engineKey: string,
  online: boolean,
  events: readonly ChatEvent[],
  period: Period,
) {
  const ended = useMemo(
    () => events.findLast(({ kind }) => ENDS.has(kind))?.cursor,
    [events],
  );
  const [state, setState] = useState<State>({ loaded: {}, failed: null });
  /** As in the state, for the tags of the next requests. */
  const answers = useRef<State["loaded"]>({});
  const reader = useRef<{
    readonly read: () => void;
    readonly readSoon: () => void;
  } | null>(null);

  useEffect(() => {
    if (!online) return;
    let request: AbortController | null = null;
    let visible = false;
    let soon: number | undefined;
    let midnight: number | undefined;

    const read = () => {
      window.clearTimeout(soon);
      request?.abort();
      const own = new AbortController();
      request = own;
      const now = Date.now();
      // A new local day changes the question even when no usage changed.
      window.clearTimeout(midnight);
      const nextDay = new Date(now);
      nextDay.setHours(24, 0, 0, 0);
      midnight = window.setTimeout(read, nextDay.getTime() - now);
      // It may change while the page is open.
      const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
      const range = rangeOf(period, zone, now);
      const today = dayIn(zone, now);
      const old = answers.current[period];
      // Another day or zone is another question.
      const etag =
        old?.today === today && old.range.zone === zone ? old.etag : null;
      getUsage(engineKey, range, etag, own.signal).then(
        (reply) => {
          if (request !== own) return;
          request = null;
          if (reply !== null) {
            answers.current = {
              ...answers.current,
              [period]: { ...reply, range, today },
            };
          }
          const loaded = answers.current;
          setState((current) =>
            current.loaded === loaded && current.failed === null
              ? current
              : { loaded, failed: null },
          );
        },
        () => {
          if (request !== own) return;
          request = null;
          setState((current) => ({ ...current, failed: period }));
        },
      );
    };
    const stop = () => {
      window.clearTimeout(soon);
      window.clearTimeout(midnight);
      visible = false;
      const open = request;
      request = null;
      open?.abort();
    };
    const look = () => {
      if (document.visibilityState !== "visible" || isWindowHidden()) {
        stop();
      } else if (!visible) {
        visible = true;
        read();
      }
    };

    reader.current = {
      read,
      readSoon: () => {
        if (!visible) return;
        window.clearTimeout(soon);
        soon = window.setTimeout(read, SETTLE_MS);
      },
    };
    const unwatch = watch(engineKey, [RpcMethod.USAGE_GET], () => {
      if (visible) read();
    });
    look();
    document.addEventListener("visibilitychange", look);
    const unsubscribe = subscribeWindowHidden(look);
    return () => {
      document.removeEventListener("visibilitychange", look);
      unsubscribe();
      unwatch();
      reader.current = null;
      stop();
    };
  }, [engineKey, online, period]);

  const seen = useRef(ended);
  useEffect(() => {
    if (seen.current === ended) return;
    seen.current = ended;
    reader.current?.readSoon();
  }, [ended]);

  const reload = useCallback(() => {
    reader.current?.read();
  }, []);
  return {
    loaded: state.loaded[period] ?? null,
    failed: state.failed === period,
    reload,
  };
}
