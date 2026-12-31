import { useCallback, useLayoutEffect, useRef, useState } from "react";

import type { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { watch } from "../connection/changes";
import type { Snapshot } from "./api";

/** Watch only a visible, connected app. A read after a write supersedes any
 * older read, even if the earlier reply comes back last. */
export function usePoll<T>(
  key: string,
  enabled: boolean,
  foreground: boolean,
  read: (key: string, etag: string | null) => Promise<Snapshot<T> | null>,
  methods: readonly RpcMethod[],
) {
  // Workspace is keyed by pairing. A validator belongs only to its snapshot.
  const [data, setData] = useState<T | null>(null);
  const [failed, setFailed] = useState(false);
  const snapshot = useRef<Snapshot<T> | null>(null);
  const active = useRef<(() => Promise<T | undefined>) | null>(null);
  const reader = useRef(read);
  useLayoutEffect(() => {
    if (reader.current !== read) {
      // A validator says nothing about what another reader asks for.
      reader.current = read;
      snapshot.current = null;
    }
    if (!enabled) return;
    let version = 0;
    let reading = false;
    let invalidations = 0;
    const refresh = async () => {
      const current = ++version;
      const observed = invalidations;
      reading = true;
      try {
        const reply = await read(key, snapshot.current?.etag ?? null);
        if (current !== version) return;
        if (reply !== null) {
          snapshot.current = reply;
          setData(reply.data);
        }
        setFailed(false);
        // A 304 confirms the cached snapshot. A failed or superseded read does not.
        return snapshot.current?.data;
      } catch {
        if (current === version && foreground) setFailed(true);
        return undefined;
      } finally {
        if (current === version) {
          reading = false;
          if (invalidations !== observed) look();
        }
      }
    };
    active.current = refresh;
    const look = () => {
      if (document.hidden) return;
      if (reading) invalidations++;
      else void refresh();
    };
    const unsubscribe = watch(key, methods, look);
    look();
    document.addEventListener("visibilitychange", look);
    return () => {
      active.current = null;
      version++;
      unsubscribe();
      document.removeEventListener("visibilitychange", look);
    };
  }, [enabled, foreground, key, read, methods]);
  const refresh = useCallback(async () => active.current?.(), []);
  return { data, failed, refresh };
}
