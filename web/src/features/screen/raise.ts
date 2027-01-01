import { useEffect, useEffectEvent } from "react";

import type { Target } from "./lifecycle";

type Raise = (sessionId: bigint, target: Target) => void;

let raise: Raise | null = null;

/**
 * Asks the window of the open chat to come forward if it shows `target`
 * already. The address of a view that is open says nothing new, so opening its
 * page once more would else change nothing.
 */
export function raiseScreen(sessionId: bigint, target: Target): void {
  raise?.(sessionId, target);
}

/** Answers `raiseScreen` with `run` while the caller is mounted. */
export function useRaise(run: Raise): void {
  const latest = useEffectEvent(run);
  useEffect(() => {
    const handler: Raise = (sessionId, target) => {
      latest(sessionId, target);
    };
    raise = handler;
    return () => {
      if (raise === handler) {
        raise = null;
      }
    };
  }, []);
}
