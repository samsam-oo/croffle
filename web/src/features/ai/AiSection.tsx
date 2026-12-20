import { useCallback, useEffect, useRef, useState } from "react";

import type { Bot } from "../connection";
import { Accounts } from "./Accounts";
import * as api from "./api";
import { BotChoice } from "./BotChoice";

/**
 * AI settings inside the Settings dialog: which AI answers each bot, and
 * the engine's CLI accounts. Loaded when shown and again whenever any device
 * changes a setting (`revision`).
 */
export function AiSection({
  engineKey,
  bots,
  revision,
  botId,
  onAccountsChanged,
}: {
  readonly engineKey: string;
  readonly bots: readonly Bot[];
  /** Cursor of the newest settings change seen; a change reloads. */
  readonly revision: bigint;
  /** The bot the chat shows: chosen first, and the bot a sign-in is for. */
  readonly botId?: number | undefined;
  /** Called after the accounts changed here, so other views reload. */
  readonly onAccountsChanged?: (() => void) | undefined;
}) {
  const [state, setState] = useState<api.AiState | null>(null);
  const [failed, setFailed] = useState(false);
  /** Only the newest load may set the state. */
  const latest = useRef(0);

  const reload = useCallback(async () => {
    latest.current += 1;
    const mine = latest.current;
    try {
      const fresh = await api.getAi(engineKey);
      if (mine === latest.current) {
        setState(fresh);
        setFailed(false);
      }
    } catch {
      if (mine === latest.current) setFailed(true);
    }
  }, [engineKey]);

  // Load when shown, and again after a settings change or a new bot.
  useEffect(() => {
    latest.current += 1;
    const mine = latest.current;
    api.getAi(engineKey).then(
      (fresh) => {
        if (mine === latest.current) {
          setState(fresh);
          setFailed(false);
        }
      },
      () => {
        if (mine === latest.current) setFailed(true);
      },
    );
  }, [engineKey, revision, bots]);

  if (state === null) {
    return (
      <p className="text-sm text-foreground">
        {failed ? "AI settings are not available right now." : "Loading…"}
      </p>
    );
  }
  return (
    <div className="flex flex-col gap-4">
      {failed ? (
        <p role="alert" className="text-sm text-destructive">
          Could not refresh the AI settings. Showing the last loaded ones.
        </p>
      ) : null}
      <section
        aria-labelledby="settings-ai-bots"
        className="flex flex-col gap-2"
      >
        <h4
          id="settings-ai-bots"
          className="text-sm font-medium text-foreground"
        >
          Bot AI
        </h4>
        <BotChoice
          engineKey={engineKey}
          bots={bots}
          state={state}
          reload={reload}
          initialBotId={botId}
        />
      </section>
      <section
        aria-labelledby="settings-ai-accounts"
        className="flex flex-col gap-2"
      >
        <h4
          id="settings-ai-accounts"
          className="text-sm font-medium text-foreground"
        >
          Accounts
        </h4>
        <Accounts
          engineKey={engineKey}
          accounts={state.accounts}
          reload={reload}
          botId={botId}
          onAccountsChanged={onAccountsChanged}
        />
      </section>
    </div>
  );
}
