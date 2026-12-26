import { useCallback, useLayoutEffect, useRef } from "react";

/** Poll only a visible, connected app. A read after a write supersedes any
 * older read, even if the earlier reply comes back last. */
export function usePoll<T>(
  enabled: boolean,
  interval: number,
  read: () => Promise<T>,
  accept: (value: T) => void,
  failed?: () => void,
) {
  const active = useRef<(() => Promise<void>) | null>(null);
  useLayoutEffect(() => {
    if (!enabled) return;
    let version = 0;
    let reading = false;
    const refresh = async () => {
      const current = ++version;
      reading = true;
      try {
        const data = await read();
        if (current === version) accept(data);
      } catch {
        if (current === version) failed?.();
      } finally {
        if (current === version) reading = false;
      }
    };
    active.current = refresh;
    const poll = () => {
      if (!document.hidden && !reading) void refresh();
    };
    poll();
    const timer = window.setInterval(poll, interval);
    document.addEventListener("visibilitychange", poll);
    return () => {
      active.current = null;
      version++;
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", poll);
    };
  }, [enabled, interval, read, accept, failed]);
  return useCallback(async () => active.current?.(), []);
}
