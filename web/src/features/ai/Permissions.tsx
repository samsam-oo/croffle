import { SettingsGroup, SettingsSection } from "../../ui";
import { botPanelHref, PERMISSIONS_ID } from "../settings/botPanels";
import { SwitchRow } from "../settings/ChannelRows";
import type { PermissionPolicy } from "./permissionPolicy";
import { shownPolicy } from "./policyAutosave";
import { PolicyNotices, PolicyStatus, type PolicyTexts } from "./PolicyNotices";
import type { PolicySettings } from "./usePolicies";

const TEXTS: PolicyTexts = {
  name: "permissions",
  unavailable: "Permissions are not available right now.",
  stale: "Could not refresh the permissions. Showing the last loaded ones.",
  missing: "This bot's permissions are not available yet.",
};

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
      title="Permissions"
      busy={snapshot.stored === null && snapshot.load === "loading"}
      description={
        <>
          What this bot may ask to do in croffle itself. Only you can change
          this, not a bot. <PolicyStatus settings={settings} botId={botId} />
        </>
      }
    >
      <PolicyNotices settings={settings} botId={botId} texts={TEXTS} />
      {permissions === null ? null : (
        <SettingsGroup>
          <SwitchRow
            label="Manage croffle"
            description={
              <>
                Lets this bot ask to read and change croffle when you message it
                in the app, including other bots and their chats, and to connect
                MCP servers for itself from Discord or Slack. You approve every
                request, even one that only reads, except what MCP setup under
                Approvals allows on Auto.
                {failed && permissions.manage ? (
                  <>
                    {" "}
                    <span className="text-warning">
                      Turning this off was not saved, so this bot may still ask.
                    </span>
                  </>
                ) : null}
              </>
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
