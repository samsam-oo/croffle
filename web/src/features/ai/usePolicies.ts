import { useEffect, useMemo, useSyncExternalStore } from "react";

import type { Bot } from "../connection";
import type { Policy, PolicyAutosave, PolicySnapshot } from "./policyAutosave";

/** One kind of policy of one engine's bots and its autosave. */
export interface PolicySettings<T extends Policy> {
  readonly snapshot: PolicySnapshot<T>;
  readonly store: PolicyAutosave<T>;
}

/**
 * Loads every bot's policy into `store` when mounted, when another device
 * changes one (`revision`), and when the bots change. The store outlives the
 * page, so switching bots mid-save still finishes the write, and coming back
 * shows the last policies while they load again.
 */
export function usePolicies<T extends Policy>(
  store: PolicyAutosave<T>,
  revision: bigint,
  bots: readonly Bot[],
): PolicySettings<T> {
  const snapshot = useSyncExternalStore(store.subscribe, store.getSnapshot);
  const ids = bots.map((bot) => bot.id).join(",");

  useEffect(() => {
    store.load();
  }, [store, revision, ids]);

  return useMemo(() => ({ store, snapshot }), [store, snapshot]);
}
