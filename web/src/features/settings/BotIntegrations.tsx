import { Button, SettingsGroup, SettingsRow, SettingsSection } from "../../ui";
import * as api from "./integrations";
import { useIntegrations } from "./useIntegrations";

/**
 * On a bot's settings page: the connected accounts this bot may use, seen
 * from its side. They are changed on the Integrations page. Nothing shows
 * while no account is connected at all, or on an engine without them.
 */
export function BotIntegrations({
  engineKey,
  revision,
  botId,
}: {
  readonly engineKey: string;
  /** Cursor of the newest `integrations` change seen; a change reloads. */
  readonly revision: bigint;
  readonly botId: number;
}) {
  const { state, failure, load } = useIntegrations(engineKey, revision);
  if (state === null) {
    return failure === null || failure === "not_found" ? null : (
      <SettingsSection title="Connected accounts">
        <SettingsGroup>
          <SettingsRow
            label="Could not load the connected accounts."
            control={
              <Button
                size="sm"
                variant="secondary"
                aria-label="Retry loading the connected accounts"
                onClick={() => {
                  void load();
                }}
              >
                Retry
              </Button>
            }
          />
        </SettingsGroup>
      </SettingsSection>
    );
  }
  // An account the provider would not give up has no bots any more.
  const usable = state.accounts.filter(
    (account) => account.status !== "revocation_failed",
  );
  if (usable.length === 0) return null;
  const own = usable.filter(
    (account) => account.botIds === null || account.botIds.includes(botId),
  );
  const profiles = new Map(
    state.profiles.map((profile) => [
      profile.id,
      `via ${api.profileLabel(profile)}`,
    ]),
  );
  return (
    <SettingsSection
      title="Connected accounts"
      description="Change this in Settings → Integrations."
    >
      <SettingsGroup>
        {own.length === 0 ? (
          <SettingsRow label="No accounts for this bot." control={null} />
        ) : (
          <ul aria-label="Connected accounts" className="flex flex-col">
            {own.map((account) => (
              <li key={account.id}>
                <SettingsRow
                  label={api.accountName(account)}
                  description={[
                    account.identity,
                    profiles.get(account.profileId),
                  ]
                    .filter((part) => part !== null && part !== undefined)
                    .join(" · ")}
                  control={
                    account.status === "reconnect" ? (
                      <span className="text-sm text-warning">
                        {account.imported === true
                          ? "Repair needed in Composio"
                          : "Reconnect needed"}
                      </span>
                    ) : account.confirmBotIds.includes(botId) ? (
                      <span className="text-sm text-muted-foreground">
                        Asks before use
                      </span>
                    ) : null
                  }
                />
              </li>
            ))}
          </ul>
        )}
      </SettingsGroup>
    </SettingsSection>
  );
}
