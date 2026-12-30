import { t } from "../../i18n";
import { SettingsGroup, SettingsSection } from "../../ui";
import { botPanelHref, PERMISSIONS_ID } from "../settings/botPanels";
import { SwitchRow } from "../settings/ChannelRows";
import type { PermissionPolicy } from "./permissionPolicy";
import { shownPolicy } from "./policyAutosave";
import { PolicyNotices, PolicyStatus } from "./PolicyNotices";
import type { PolicySettings } from "./usePolicies";

/**
 * The Permissions section of a bot's settings: whether it may manage croffle
 * at all, whatever its approvals are. A change is saved at once; there is no
 * Save button. After a failed save the switch goes back to what the engine
 * has, so a bot that keeps the permission never looks revoked;
 * Retry or the switch tries again.
 */
export function Permissions({
  settings,
  botId,
}: {
  readonly settings: PolicySettings<PermissionPolicy>;
  readonly botId: number;
}) {
  const { snapshot, store } = settings;
  const failed = snapshot.edits.get(botId)?.state.kind === "failed";
  const permissions = failed
    ? (snapshot.stored?.get(botId) ?? null)
    : shownPolicy(snapshot, botId);
  return (
    <SettingsSection
      id={PERMISSIONS_ID}
      href={botPanelHref(botId, PERMISSIONS_ID)}
      title={t("policies.permissions")}
      busy={snapshot.stored === null && snapshot.load === "loading"}
      action={<PolicyStatus settings={settings} botId={botId} />}
    >
      <PolicyNotices
        settings={settings}
        botId={botId}
        texts={{
          name: t("policies.permissions.name"),
          unavailable: t("policies.permissions.unavailable"),
          stale: t("policies.permissions.stale"),
          missing: t("policies.permissions.missing"),
        }}
      />
      {permissions === null ? null : (
        <SettingsGroup>
          <SwitchRow
            label={t("policies.permissions.manage")}
            description={
              failed && permissions.manage ? (
                <span className="text-warning">
                  {t("policies.permissions.manage.unsaved")}
                </span>
              ) : undefined
            }
            checked={permissions.manage}
            disabled={false}
            onChange={(manage) => {
              store.change(botId, { ...permissions, manage });
            }}
          />
        </SettingsGroup>
      )}
    </SettingsSection>
  );
}
