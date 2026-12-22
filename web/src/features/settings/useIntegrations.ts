import { useCallback, useEffect, useRef, useState } from "react";

import * as api from "./integrations";

export interface LoadedIntegrations {
  /** The last loaded state; null until the first load. */
  readonly state: api.Integrations | null;
  /** The error code of the newest load, if it failed. */
  readonly failure: string | null;
  /** Loads again; answers the new state, or null if it failed. */
  readonly load: () => Promise<api.Integrations | null>;
  /** Shows an account change the engine confirmed, until the next load. */
  readonly patch: (
    accountId: string,
    fields: Partial<Omit<api.Account, "id">>,
  ) => void;
}

/**
 * The engine's integrations, loaded when shown and whenever any device
 * changes them (`revision`). Only the newest load may replace the state.
 */
export function useIntegrations(
  engineKey: string,
  revision: bigint,
): LoadedIntegrations {
  const latest = useRef(0);
  const [state, setState] = useState<api.Integrations | null>(null);
  const [failure, setFailure] = useState<string | null>(null);

  const load = useCallback(() => {
    latest.current += 1;
    const ticket = latest.current;
    return api.getIntegrations(engineKey).then(
      (next) => {
        if (ticket === latest.current) {
          setState(next);
          setFailure(null);
        }
        return next;
      },
      (error: unknown) => {
        if (ticket === latest.current) {
          setFailure(
            error instanceof api.RequestError ? error.code : "unavailable",
          );
        }
        return null;
      },
    );
  }, [engineKey]);

  useEffect(() => {
    void load();
  }, [load, revision]);

  const patch = useCallback<LoadedIntegrations["patch"]>(
    (accountId, fields) => {
      setState(
        (current) =>
          current && {
            ...current,
            accounts: current.accounts.map((account) =>
              account.id === accountId ? { ...account, ...fields } : account,
            ),
          },
      );
    },
    [],
  );

  return { state, failure, load, patch };
}
