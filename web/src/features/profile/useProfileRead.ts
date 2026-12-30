import { useCallback, useEffect, useRef, useState } from "react";

import { t } from "../../i18n";
import { profileProblem } from "./api";

export interface Read<T> {
  readonly data: T | undefined;
  /** Why the newest read failed; null while it did not. */
  readonly failure: { readonly reason: unknown } | null;
  readonly refresh: () => void;
  readonly accept: (value: T) => void;
}

/**
 * Reads at once and again with another `load` or `revision`; without a `load`
 * it waits. Keep the last result during refresh, but never let an older read
 * win a race with a save, a different page, or a newer change from the engine.
 */
export function useRead<T>(
  load: (() => Promise<T>) | null,
  revision: unknown,
): Read<T> {
  const [data, setData] = useState<T>();
  const [failure, setFailure] = useState<Read<T>["failure"]>(null);
  const [attempt, setAttempt] = useState(0);
  const serial = useRef(0);
  const accept = useCallback((value: T) => {
    serial.current++;
    setData(value);
    setFailure(null);
  }, []);
  useEffect(() => {
    if (load === null) return;
    const request = serial.current;
    let active = true;
    load().then(
      (value) => {
        if (active && request === serial.current) accept(value);
      },
      (reason: unknown) => {
        if (active && request === serial.current) setFailure({ reason });
      },
    );
    return () => {
      active = false;
    };
  }, [load, revision, attempt, accept]);
  const refresh = useCallback(() => {
    setAttempt((count) => count + 1);
  }, []);
  return { data, failure, refresh, accept };
}

export interface ProfileRead<T> extends Omit<Read<T>, "failure"> {
  readonly error: string | null;
}

export function useProfileRead<T>(
  key: string,
  botId: number,
  read: (key: string, botId: number) => Promise<T>,
  revision: unknown,
): ProfileRead<T> {
  const load = useCallback(() => read(key, botId), [key, botId, read]);
  const { failure, ...rest } = useRead(load, revision);
  return {
    ...rest,
    error: failure === null ? null : t(profileProblem(failure.reason)),
  };
}
