import { useEffect, useLayoutEffect, useMemo, type ReactNode } from "react";

import type { Engine } from "../connection";
import { JobStore } from "./store";
import { JobsContext } from "./useJobs";

/**
 * Knows the background commands of the paired engine for everything inside
 * (see `JobStore`). The pieces of a reply are not in the `events` it takes,
 * so none of them does anything here.
 */
export function JobsProvider({
  engine: { key, status, events, log = 0 },
  children,
}: {
  readonly engine: Pick<Engine, "key" | "status" | "events" | "log">;
  readonly children: ReactNode;
}) {
  const store = useMemo(() => new JobStore(key), [key]);
  // Before the page shows what these events changed elsewhere.
  useLayoutEffect(() => {
    store.take(events, log);
  }, [store, events, log]);
  const online = status === "online" && key !== "";
  useEffect(
    () => (online ? store.connect() : undefined),
    // Another log has other cursors, so it needs another answer too.
    [store, online, log],
  );
  return <JobsContext value={store}>{children}</JobsContext>;
}
