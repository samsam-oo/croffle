import { type ReactNode, useEffect, useSyncExternalStore } from "react";

import { t } from "../../i18n";
import {
  Button,
  SettingsGroup,
  SettingsPage,
  SettingsRow,
  SettingsSection,
} from "../../ui";
import type { Bot } from "../connection";
import { Accounts, accountsTitle } from "./Accounts";
import type { AiSettings } from "./aiSettings";
import { BotChoice } from "./BotChoice";
import { HelperPage } from "./HelperPage";

/**
 * The AI pages of the Settings dialog: Bot settings (all of one bot's, in
 * tabs; see BotChoice.tsx), AI Accounts (the engine's CLI accounts), or Helper
 * model (the account and model of croffle's own small tasks). They share what
 * `settings` loaded, refreshed when shown, on a page switch, and again
 * whenever any device changes an AI
 * setting (`revision`). `settings` outlives the pages, so a page shown again
 * starts from what it last showed, with the outcome of its writes. Bot
 * settings stays usable while the AI state is not loaded: only the model
 * order depends on it.
 */
export function AiSection({
  settings,
  bots,
  revision,
  approvalsRevision,
  permissionsRevision,
  askingRevision,
  learningRevision,
  imagesRevision,
  botId,
  onAccountsChanged,
  page,
  browserProxy,
  deletion,
  channelPermissions,
  channelsUnsaved = false,
  children,
}: {
  /** What this opening of Settings loaded; its owner keeps it. */
  readonly settings: AiSettings;
  readonly bots: readonly Bot[];
  /** Cursor of the newest settings change seen; a change reloads. */
  readonly revision: bigint;
  /** Cursor of the newest approval policy change seen; a change reloads. */
  readonly approvalsRevision: bigint;
  /** Cursor of the newest permission change seen; a change reloads. */
  readonly permissionsRevision: bigint;
  /** Cursor of the newest asking mode change seen; a change reloads. */
  readonly askingRevision: bigint;
  /** Cursor of the newest learning change seen; a change reloads. */
  readonly learningRevision: bigint;
  /** Cursor of the newest image account change seen; a change reloads. */
  readonly imagesRevision: bigint;
  /**
   * On Bot settings, the bot shown (the first bot when undefined); on AI
   * Accounts, the bot the chat shows, which a sign-in is for.
   */
  readonly botId?: number | undefined;
  /** Called after the accounts changed here, so other views reload. */
  readonly onAccountsChanged?: (() => void) | undefined;
  readonly page: "bot-settings" | "ai-accounts" | "helper-model";
  /** On Bot settings, the proxy of this bot's browser. */
  readonly browserProxy?: ReactNode;
  /** On Bot settings, removal of this bot from the workspace. */
  readonly deletion?: ReactNode;
  /** On Bot settings, the bot's channel permissions, a tab of their own. */
  readonly channelPermissions?: ReactNode;
  /** Whether a change to channel permissions was not saved. */
  readonly channelsUnsaved?: boolean;
  /** On Bot settings, the bot's connected accounts and apps, the last tab. */
  readonly children?: ReactNode;
}) {
  const { state, failed } = useSyncExternalStore(
    settings.subscribe,
    settings.getSnapshot,
  );

  // A roster change can add a bot's model order, but never changes the
  // engine-wide helper choice. Refresh that only on entry or a revision.
  const roster = page === "helper-model" ? null : bots;
  useEffect(() => {
    void (page === "helper-model" ? settings.loadHelper() : settings.load());
  }, [settings, revision, roster, page]);

  if (page === "bot-settings") {
    return (
      <BotChoice
        settings={settings}
        bots={bots}
        state={state}
        failed={failed}
        approvalsRevision={approvalsRevision}
        permissionsRevision={permissionsRevision}
        askingRevision={askingRevision}
        learningRevision={learningRevision}
        imagesRevision={imagesRevision}
        botId={botId}
        browserProxy={browserProxy}
        deletion={deletion}
        channelPermissions={channelPermissions}
        channelsUnsaved={channelsUnsaved}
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
      <SettingsPage title={accountsTitle()}>
        <SettingsSection>
          <SettingsGroup>
            <SettingsRow
              label={
                failed ? (
                  <span role="alert">{t("ai.unavailable")}</span>
                ) : (
                  t("common.loading")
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
                    {t("ai.policy.retry")}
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
