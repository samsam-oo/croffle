import { useEffect, useState, useSyncExternalStore } from "react";

import { t } from "../../i18n";
import { SettingsGroup, SettingsSection } from "../../ui";
import type { Bot } from "../connection";
import { botPanelHref, CHANNEL_PERMISSIONS_ID } from "./botPanels";
import { ScopeRow } from "./ChannelForms";
import {
  ChannelPermissionEditor,
  DraftProblem,
  replacedText,
} from "./ChannelPermissions";
import * as api from "./channels";
import type { ChannelStore } from "./channelStore";
import { Problem } from "./Problem";

/**
 * On a bot's settings page: what this bot may do through one Discord or Slack
 * connection at a time, first one it answers on. It edits the same configs,
 * through the same store, as the Channels page, and shows every change there
 * that was not saved, also of a connection not chosen. Mounted only once it
 * is needed, as it loads the connections.
 */
export function BotChannelPermissions({
  store,
  revision,
  bot,
}: {
  readonly store: ChannelStore;
  /** Cursor of the newest channel change seen; a change reloads. */
  readonly revision: bigint;
  readonly bot: Bot;
}) {
  const { channels, loadFailed, drafts, replaced } = useSyncExternalStore(
    store.subscribe,
    store.getSnapshot,
  );
  const [chosen, setChosen] = useState<string | null>(null);
  useEffect(() => {
    store.load();
  }, [store, revision]);

  const connections = (channels?.connections ?? [])
    .filter(({ config }) => api.isChat(config.provider))
    .map(({ id, config: stored }) => {
      const draft = drafts.get(id);
      const config = draft?.config ?? stored;
      const failure = draft?.failure ?? null;
      return {
        id,
        config,
        label: `${config.name} · ${api.providerName(config.provider)}`,
        saving: draft?.failure === null,
        failure: failure === null ? null : t(failure),
        replaced: replaced.has(id),
      };
    });
  const shown =
    connections.find(({ id }) => id === chosen) ??
    connections.find(({ config }) => config.owner === bot.id) ??
    connections[0];
  const troubled = connections.filter(
    (entry) => entry.failure !== null || entry.replaced,
  );

  return (
    <SettingsSection
      id={CHANNEL_PERMISSIONS_ID}
      title={t("channelRules.bot.title")}
      href={botPanelHref(bot.id, CHANNEL_PERMISSIONS_ID)}
      busy={channels === null && !loadFailed}
    >
      <SettingsGroup>
        {loadFailed ? (
          <div className="px-3 py-2">
            <Problem
              onRetry={() => {
                store.load();
              }}
            >
              {channels === null
                ? t("channelRules.bot.loadFailed")
                : t("channelRules.bot.refreshFailed")}
            </Problem>
          </div>
        ) : null}
        {shown !== undefined ? (
          <ScopeRow
            label={t("channelRules.bot.connection")}
            value={shown.id}
            options={connections.map(({ id, label }) => ({ value: id, label }))}
            answers={shown.config.owner === bot.id}
            saving={shown.saving}
            onChange={setChosen}
          />
        ) : channels !== null ? (
          <div className="flex flex-col gap-1 px-3 py-2">
            <span className="text-base font-medium text-foreground">
              {t("channelRules.bot.empty")}
            </span>
            <span className="text-sm text-muted-foreground">
              {t("channelRules.bot.empty.hint")}
            </span>
          </div>
        ) : loadFailed ? null : (
          <p className="px-3 py-2 text-sm text-muted-foreground">
            {t("channelRules.bot.loading")}
          </p>
        )}
        {troubled.map((entry) => (
          <div
            key={entry.id}
            role="group"
            aria-label={entry.label}
            className="flex flex-col gap-2 px-3 py-2"
          >
            {entry === shown ? null : (
              <span className="text-sm font-medium wrap-break-word">
                {entry.label}
              </span>
            )}
            <DraftProblem
              failure={entry.failure}
              onRetry={() => {
                store.retry(entry.id);
              }}
              onUndo={() => {
                store.undo(entry.id);
              }}
            />
            {entry.replaced ? (
              <p role="status" className="text-sm text-muted-foreground">
                {replacedText()}
              </p>
            ) : null}
          </div>
        ))}
      </SettingsGroup>
      {shown === undefined ? null : (
        <ChannelPermissionEditor
          // A rule typed for one connection never goes to another.
          key={shown.id}
          config={shown.config}
          bot={bot}
          onChange={(next) => {
            // The connection being edited stays, whoever answers on it later.
            setChosen(shown.id);
            store.edit(shown.id, next);
          }}
        />
      )}
    </SettingsSection>
  );
}
