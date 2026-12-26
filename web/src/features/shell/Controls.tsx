import { inDesktopApp } from "../../desktop";
import type { Engine } from "../connection";
import { displayLabels } from "../labels";
import { SettingsDialog } from "../settings/SettingsDialog";
import type { Notifications } from "../settings/useNotifications";
import type { Telemetry } from "../settings/useTelemetry";
import type { Theme } from "../theme/useTheme";
import { deviceName } from "./DevicesList";
import { DisconnectDialog } from "./DisconnectDialog";
import { NodeStatus } from "./NodeStatus";
import { ThemeToggle } from "./ThemeToggle";

/**
 * The app-wide actions at the foot of the rail: settings and the theme,
 * with Disconnect set apart at the end. Nodes waiting for approval show as a
 * count beside Settings that opens them there. The theme stays as a shortcut
 * beside Settings, which holds it, the nodes, the paired devices, and the
 * archived chats too. The macOS and Windows apps also show the node on this
 * computer here. Changing nodes, revoking, and restoring need the engine; the
 * rest stay usable offline.
 */
export function Controls({
  engine,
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
    <div
      role="group"
      aria-label="App controls"
      className="flex flex-wrap items-center gap-1"
    >
      <SettingsDialog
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
        changeTree={engine.changeTree}
        online={engine.status === "online"}
      />
      <ThemeToggle theme={theme} onToggle={onToggleTheme} />
      {inDesktopApp() ? <NodeStatus /> : null}
      <span className="ml-auto">
        <DisconnectDialog
          node={
            linked === undefined
              ? null
              : (displayLabels(devices, deviceName).get(linked.id) ??
                deviceName(linked))
          }
          onDisconnect={engine.disconnect}
        />
      </span>
    </div>
  );
}
