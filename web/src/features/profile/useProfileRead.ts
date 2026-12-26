import { useCallback, useEffect, useRef, useState } from "react";

import { profileProblem } from "./api";

export interface ProfileRead<T> {
  readonly data: T | undefined;
  readonly error: string | null;
  readonly refresh: () => void;
  readonly accept: (value: T) => void;
}

/** Keep the last result during refresh, but never let an older read win a race
 * with a save, a different page, or a newer change from the engine. */
export function useProfileRead<T>(
  key: string,
  botId: number,
  read: (key: string, botId: number) => Promise<T>,
  revision: unknown,
): ProfileRead<T> {
  const [data, setData] = useState<T>();
  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  const serial = useRef(0);
  const accept = useCallback((value: T) => {
    serial.current++;
    setData(value);
    setError(null);
  }, []);
  useEffect(() => {
    const request = serial.current;
    let active = true;
    read(key, botId).then(
      (value) => {
        if (active && request === serial.current) accept(value);
      },
      (reason: unknown) => {
        if (active && request === serial.current) {
          setError(profileProblem(reason));
        }
      },
    );
    return () => {
      active = false;
    };
  }, [key, botId, read, revision, attempt, accept]);
  const refresh = useCallback(() => {
    setAttempt((count) => count + 1);
  }, []);
  return { data, error, refresh, accept };
}
