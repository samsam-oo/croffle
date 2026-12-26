import { useCallback, useLayoutEffect, useRef, useState } from "react";

import type { Snapshot } from "./api";

/** Poll only a visible, connected app. A read after a write supersedes any
 * older read, even if the earlier reply comes back last. */
export function usePoll<T>(
  key: string,
  enabled: boolean,
  foreground: boolean,
  read: (key: string, etag: string | null) => Promise<Snapshot<T> | null>,
) {
  // Workspace is keyed by pairing. A validator belongs only to its snapshot.
  const [data, setData] = useState<T | null>(null);
  const [failed, setFailed] = useState(false);
  const etag = useRef<string | null>(null);
  const active = useRef<(() => Promise<void>) | null>(null);
  useLayoutEffect(() => {
    if (!enabled) return;
    let version = 0;
    let reading = false;
    const refresh = async () => {
      const current = ++version;
      reading = true;
      try {
        const reply = await read(key, etag.current);
        if (current !== version) return;
        if (reply !== null) {
          etag.current = reply.etag;
          setData(reply.data);
        }
        setFailed(false);
      } catch {
        if (current === version && foreground) setFailed(true);
      } finally {
        if (current === version) reading = false;
      }
    };
    active.current = refresh;
    const poll = () => {
      if (!document.hidden && !reading) void refresh();
    };
    poll();
    const timer = window.setInterval(poll, foreground ? 3_000 : 15_000);
    document.addEventListener("visibilitychange", poll);
    return () => {
      active.current = null;
      version++;
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", poll);
    };
  }, [enabled, foreground, key, read]);
  const refresh = useCallback(async () => active.current?.(), []);
  return { data, failed, refresh };
}
