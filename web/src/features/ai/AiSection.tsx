import { type ReactNode, useEffect, useSyncExternalStore } from "react";

import {
  Button,
  SettingsGroup,
  SettingsPage,
  SettingsRow,
  SettingsSection,
} from "../../ui";
import type { Bot } from "../connection";
import { ACCOUNTS_PAGE, Accounts } from "./Accounts";
import type { AiSettings } from "./aiSettings";
import { BotChoice } from "./BotChoice";
import { HelperPage } from "./HelperPage";

/**
 * The AI pages of the Settings dialog: Bot settings (which AI answers one
 * bot, and its approvals), AI Accounts (the engine's CLI accounts), or
 * Helper model (the account and model of croffle's own small tasks). They
 * share what `settings` loaded, refreshed when shown, on a page switch, and
 * again whenever any device changes an AI setting (`revision`). `settings`
 * outlives the pages, so a page shown again starts from what it last
 * showed, with the outcome of its writes. Bot settings stays usable while
 * the AI state is not loaded: its approvals do not depend on it, nor do
 * `children` (the bot's connected accounts and apps), shown after the
 * approvals.
 */
export function AiSection({
  settings,
  bots,
  revision,
  approvalsRevision,
  botId,
  onAccountsChanged,
  page,
  children,
}: {
  /** What this opening of Settings loaded; its owner keeps it. */
  readonly settings: AiSettings;
  readonly bots: readonly Bot[];
  /** Cursor of the newest settings change seen; a change reloads. */
  readonly revision: bigint;
  /** Cursor of the newest approval policy change seen; a change reloads. */
  readonly approvalsRevision: bigint;
  /**
   * On Bot settings, the bot shown (the first bot when undefined); on AI
   * Accounts, the bot the chat shows, which a sign-in is for.
   */
  readonly botId?: number | undefined;
  /** Called after the accounts changed here, so other views reload. */
  readonly onAccountsChanged?: (() => void) | undefined;
  readonly page: "bot-settings" | "ai-accounts" | "helper-model";
  /** On Bot settings, sections shown after the approvals. */
  readonly children?: ReactNode;
}) {
  const { state, failed } = useSyncExternalStore(
    settings.subscribe,
    settings.getSnapshot,
  );

  // Load when shown, on a page switch, after a settings change or a new bot.
  useEffect(() => {
    void (page === "helper-model" ? settings.loadHelper() : settings.load());
  }, [settings, revision, bots, page]);

  if (page === "bot-settings") {
    return (
      <BotChoice
        settings={settings}
        bots={bots}
        state={state}
        failed={failed}
        approvalsRevision={approvalsRevision}
        botId={botId}
      >
        {children}
      </BotChoice>
    );
  }
  if (page === "helper-model") {
    return (
      <HelperPage
        settings={settings}
        accounts={state?.accounts ?? null}
        failed={failed}
      />
    );
  }
  if (state === null) {
    return (
      <SettingsPage
        title={ACCOUNTS_PAGE.title}
        description={ACCOUNTS_PAGE.description}
      >
        <SettingsSection>
          <SettingsGroup>
            <SettingsRow
              label={
                failed ? (
                  <span role="alert">
                    AI settings are not available right now.
                  </span>
                ) : (
                  "Loading…"
                )
              }
              control={
                failed ? (
                  <Button
                    size="sm"
                    variant="secondary"
                    onClick={() => {
                      void settings.load();
                    }}
                  >
                    Retry
                  </Button>
                ) : null
              }
            />
          </SettingsGroup>
        </SettingsSection>
      </SettingsPage>
    );
  }
  return (
    <Accounts
      engineKey={settings.engineKey}
      accounts={state.accounts}
      reload={settings.load}
      botId={botId}
      onAccountsChanged={onAccountsChanged}
      stale={failed}
    />
  );
}
