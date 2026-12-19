import { useEffect, useMemo, useState, useSyncExternalStore } from "react";

import type { Engine } from "./types";

import { EngineClient } from "./client";

/**
 * The engine connection of this app: one client per mounted component,
 * started on mount and closed on unmount. Remounting (StrictMode) reuses the
 * same client, so a pairing in flight is never redeemed twice.
 */
export function useEngine(): Engine {
  const [client] = useState(() => new EngineClient());
  const snapshot = useSyncExternalStore(client.subscribe, client.getSnapshot);

  useEffect(() => {
    client.start();
    return client.stop;
  }, [client]);

  return useMemo(
    () => ({
      ...snapshot,
      pair: client.pair,
      disconnect: client.disconnect,
      send: client.send,
      decide: client.decide,
      cancel: client.cancel,
      grant: client.grant,
      revoke: client.revoke,
      createBot: client.createBot,
      refresh: client.refresh,
    }),
    [snapshot, client],
  );
}
