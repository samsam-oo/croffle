import { useState } from "react";

import type { PlainKey } from "../../i18n";
import { RequestError } from "../connection/http";

export interface Acting {
  /** Which of the actions waits for its answer. */
  readonly busy: string | null;
  readonly problem: PlainKey | null;
  /** Runs one unless another still waits; `then` only once it is done. */
  readonly run: (
    name: string,
    action: () => Promise<unknown>,
    then?: () => void,
  ) => void;
}

/**
 * What the user does with a session, one at a time. `onSettled` hears of every
 * answer: a refusal too means that the session is not as it shows.
 */
export function useAct(onSettled: () => void): Acting {
  const [state, setState] = useState<{
    readonly busy: string | null;
    readonly problem: PlainKey | null;
  }>({ busy: null, problem: null });
  return {
    ...state,
    run: (name, action, then) => {
      if (state.busy !== null) return;
      setState({ busy: name, problem: null });
      action().then(
        () => {
          setState({ busy: null, problem: null });
          onSettled();
          then?.();
        },
        (error: unknown) => {
          const status = error instanceof RequestError ? error.status : 0;
          setState({
            busy: null,
            problem:
              status === 409
                ? "work.problem.changed"
                : status === 429
                  ? "work.problem.limited"
                  : status === 400
                    ? "work.problem.refused"
                    : status === 403
                      ? "work.problem.forbidden"
                      : "work.problem.failed",
          });
          onSettled();
        },
      );
    },
  };
}
