import type { RpcMethod } from "../../generated/croffle/v1/rpc_pb";

interface Observer {
  readonly key: string;
  readonly methods: ReadonlySet<RpcMethod>;
  readonly refresh: () => void;
}

const observers = new Map<string, Set<Observer>>();
const pending = new Set<Observer>();
let queued = false;

/** Resource invalidations from this pairing's live RPC log. Empty means resync. */
export function changed(key: string, methods: readonly RpcMethod[]): void {
  const watching = observers.get(key);
  if (watching === undefined) return;
  for (const observer of watching) {
    if (
      methods.length === 0 ||
      methods.some((method) => observer.methods.has(method))
    )
      pending.add(observer);
  }
  if (pending.size === 0 || queued) return;
  queued = true;
  queueMicrotask(() => {
    queued = false;
    // Remove before invoking: an invalidation during a refresh belongs to the
    // next batch, and an unmounted observer never receives a queued refresh.
    const batch = [...pending];
    pending.clear();
    for (const observer of batch) {
      if (observers.get(observer.key)?.has(observer)) observer.refresh();
    }
  });
}

/** Observe selected resources without starting another socket or reading them. */
export function watch(
  key: string,
  methods: readonly RpcMethod[],
  refresh: () => void,
): () => void {
  const observer: Observer = { key, methods: new Set(methods), refresh };
  let watching = observers.get(key);
  if (watching === undefined) {
    watching = new Set();
    observers.set(key, watching);
  }
  watching.add(observer);
  return () => {
    pending.delete(observer);
    if (!watching.delete(observer)) return;
    if (watching.size === 0) observers.delete(key);
  };
}
