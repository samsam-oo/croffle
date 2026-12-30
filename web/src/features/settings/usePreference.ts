import { useEffect, useMemo, useSyncExternalStore } from "react";

interface Snapshot<T, C> {
  readonly value: T | null;
  readonly stale: boolean;
  readonly saving: boolean;
  readonly failed: { readonly change: C | undefined } | null;
}

/** A confirmed account preference; old requests never overwrite a newer read. */
class Preference<T, C> {
  #snapshot: Snapshot<T, C> = {
    value: null,
    stale: true,
    saving: false,
    failed: null,
  };
  #listeners = new Set<() => void>();
  #ticket = 0;
  #online = false;
  readonly #request: (change?: C) => Promise<T>;
  constructor(request: (change?: C) => Promise<T>) {
    this.#request = request;
  }
  readonly getSnapshot = () => this.#snapshot;
  readonly subscribe = (listener: () => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };
  #publish(change: Partial<Snapshot<T, C>>) {
    this.#snapshot = { ...this.#snapshot, ...change };
    this.#listeners.forEach((listener) => {
      listener();
    });
  }
  readonly invalidate = () => {
    this.#ticket += 1;
  };
  refresh(online: boolean) {
    this.#online = online;
    this.invalidate();
    this.#publish({ stale: true, saving: false });
    if (online) this.send();
  }
  readonly accept = (value: T) => {
    this.invalidate();
    this.#publish({ value, stale: false, saving: false, failed: null });
  };
  readonly send = (change?: C) => {
    if (!this.#online) return;
    const ticket = ++this.#ticket;
    this.#publish({ saving: change !== undefined, failed: null });
    void this.#request(change).then(
      (value) => {
        if (ticket === this.#ticket)
          this.#publish({ value, stale: false, saving: false, failed: null });
      },
      () => {
        if (ticket === this.#ticket)
          this.#publish({
            stale: change === undefined || this.#snapshot.stale,
            saving: false,
            failed: { change },
          });
      },
    );
  };
}

export function usePreference<T, C>(
  engineKey: string,
  online: boolean,
  revision: bigint,
  request: (key: string, change?: C) => Promise<T>,
  watch?: (key: string, accept: (value: T) => void) => () => void,
) {
  const store = useMemo(
    () => new Preference<T, C>((change) => request(engineKey, change)),
    [engineKey, request],
  );
  const snapshot = useSyncExternalStore(store.subscribe, store.getSnapshot);
  useEffect(() => {
    const unsubscribe = online ? watch?.(engineKey, store.accept) : undefined;
    store.refresh(online);
    return () => {
      store.invalidate();
      unsubscribe?.();
    };
  }, [store, engineKey, online, revision, watch]);
  return {
    ...snapshot,
    disabled: !online || snapshot.stale || snapshot.saving,
    choose: store.send,
    retry: () => {
      store.send(snapshot.failed?.change);
    },
  };
}
