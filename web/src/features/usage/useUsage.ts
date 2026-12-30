import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { isWindowHidden, subscribeWindowHidden } from "../../desktop";
import type { ChatEvent } from "../connection";
import { getUsage, type Usage } from "./api";
import { dayIn, rangeOf, type Period, type Range } from "./period";

/** Summaries, reviews and titles end without an event. */
const POLL_MS = 30_000;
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
 * shown, shortly after a run ends, and every 30 seconds, only while the page is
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
    let poll: number | undefined;
    let soon: number | undefined;

    const read = () => {
      window.clearTimeout(soon);
      request?.abort();
      const own = new AbortController();
      request = own;
      const now = Date.now();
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
      window.clearInterval(poll);
      window.clearTimeout(soon);
      poll = undefined;
      const open = request;
      request = null;
      open?.abort();
    };
    const look = () => {
      if (document.visibilityState !== "visible" || isWindowHidden()) {
        stop();
      } else if (poll === undefined) {
        poll = window.setInterval(() => {
          if (request === null) read();
        }, POLL_MS);
        read();
      }
    };

    reader.current = {
      read,
      readSoon: () => {
        if (poll === undefined) return;
        window.clearTimeout(soon);
        soon = window.setTimeout(read, SETTLE_MS);
      },
    };
    look();
    document.addEventListener("visibilitychange", look);
    const unsubscribe = subscribeWindowHidden(look);
    return () => {
      document.removeEventListener("visibilitychange", look);
      unsubscribe();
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
