import type { ReactNode } from "react";

import type { Engine } from "../connection";
import { displayLabels } from "../labels";
import type { PeopleApi } from "../people/types";
import { SettingsDialog } from "../settings/SettingsDialog";
import type { Notifications } from "../settings/useNotifications";
import type { Telemetry } from "../settings/useTelemetry";
import type { Theme } from "../theme/theme";
import { deviceName } from "./DevicesList";
import { DisconnectDialog } from "./DisconnectDialog";
import { ThemeToggle } from "./ThemeToggle";

/**
 * The rail footer beside Friends. Keep the pending node count together with
 * Settings as the controls spread out. The count opens Nodes directly.
 */
export function Controls({
  engine,
  people = null,
  peopleNotice,
  telemetry,
  notifications,
  aiRevision,
  approvalsRevision,
  permissionsRevision,
  askingRevision,
  learningRevision,
  mcpRevision,
  integrationsRevision,
  channelsRevision,
  botId,
  onAccountsChanged,
  theme,
  onToggleTheme,
}: {
  readonly engine: Engine;
  readonly people?: PeopleApi | null;
  readonly peopleNotice?: ReactNode;
  readonly telemetry: Telemetry;
  readonly notifications: Notifications;
  readonly aiRevision: bigint;
  readonly approvalsRevision: bigint;
  readonly permissionsRevision: bigint;
  readonly askingRevision: bigint;
  readonly learningRevision: bigint;
  readonly mcpRevision: bigint;
  readonly integrationsRevision: bigint;
  readonly channelsRevision: bigint;
  /** The bot the chat shows, for the AI part of Settings. */
  readonly botId: number | undefined;
  readonly onAccountsChanged: () => void;
  readonly theme: Theme;
  readonly onToggleTheme: () => void;
}) {
  const { devices } = engine;
  const currentId = engine.deviceId > 0n ? Number(engine.deviceId) : null;
  const linked = devices.find(
    ({ linked_device_id: owner }) => owner === currentId,
  );
  const deviceProps = {
    devices,
    currentId,
    onRevoke: engine.revoke,
    onRename: engine.renameNode,
    disabled: engine.status !== "online",
  };
  return (
    <>
      <span className="flex items-center">
        <SettingsDialog
          people={people}
          peopleNotice={peopleNotice}
          telemetry={telemetry}
          notifications={notifications}
          engineKey={engine.key}
          bots={engine.bots}
          aiRevision={aiRevision}
          approvalsRevision={approvalsRevision}
          permissionsRevision={permissionsRevision}
          askingRevision={askingRevision}
          learningRevision={learningRevision}
          mcpRevision={mcpRevision}
          integrationsRevision={integrationsRevision}
          channelsRevision={channelsRevision}
          botId={botId}
          onAccountsChanged={onAccountsChanged}
          theme={theme}
          onToggleTheme={onToggleTheme}
          nodesEngine={engine}
          deviceProps={deviceProps}
          tree={engine.tree}
          events={engine.events}
          changeTree={engine.changeTree}
          online={engine.status === "online"}
        />
      </span>
      <ThemeToggle theme={theme} onToggle={onToggleTheme} />
      <DisconnectDialog
        node={
          linked === undefined
            ? null
            : (displayLabels(devices, deviceName).get(linked.id) ??
              deviceName(linked))
        }
        onDisconnect={engine.disconnect}
      />
    </>
  );
}
