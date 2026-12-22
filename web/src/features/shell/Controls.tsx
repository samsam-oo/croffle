import type { Engine } from "../connection";
import { SettingsDialog } from "../settings/SettingsDialog";
import type { Telemetry } from "../settings/useTelemetry";
import type { Theme } from "../theme/useTheme";
import { DisconnectDialog } from "./DisconnectDialog";
import { ThemeToggle } from "./ThemeToggle";

/**
 * The app-wide actions at the foot of the rail: settings and the theme,
 * with Disconnect set apart at the end. Nodes waiting for approval show as a
 * count beside Settings that opens them there. The theme stays as a shortcut
 * beside Settings, which holds it, the nodes, the paired devices, and the
 * archived chats too. Changing nodes, revoking, and restoring need the
 * engine; the rest stay usable offline.
 */
export function Controls({
  engine,
  telemetry,
  aiRevision,
  approvalsRevision,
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
  readonly aiRevision: bigint;
  readonly approvalsRevision: bigint;
  readonly mcpRevision: bigint;
  readonly integrationsRevision: bigint;
  readonly channelsRevision: bigint;
  /** The bot the chat shows, for the AI part of Settings. */
  readonly botId: number | undefined;
  readonly onAccountsChanged: () => void;
  readonly theme: Theme;
  readonly onToggleTheme: () => void;
}) {
  const deviceProps = {
    devices: engine.devices,
    currentId: engine.deviceId > 0n ? Number(engine.deviceId) : null,
    onRevoke: engine.revoke,
    onRename: engine.renameNode,
    disabled: engine.status !== "online",
  };
  return (
    <div
      role="group"
      aria-label="App controls"
      className="flex items-center gap-1"
    >
      <SettingsDialog
        telemetry={telemetry}
        engineKey={engine.key}
        bots={engine.bots}
        aiRevision={aiRevision}
        approvalsRevision={approvalsRevision}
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
      <span className="ml-auto">
        <DisconnectDialog onDisconnect={engine.disconnect} />
      </span>
    </div>
  );
}
