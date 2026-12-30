import { useContext, type ReactNode } from "react";

import { cn } from "../../ui";
import type { Engine } from "../connection";
import { displayLabels } from "../labels";
import type { PeopleApi } from "../people/types";
import { SettingsDialog } from "../settings/SettingsDialog";
import type { Notifications } from "../settings/useNotifications";
import type { Telemetry } from "../settings/useTelemetry";
import type { ThemeControls } from "../theme/useTheme";
import { deviceName } from "./DevicesList";
import { useDisconnect } from "./DisconnectDialog";
import { MobileNavigation } from "./MobileNavigation";
import { ThemeToggle } from "./ThemeToggle";

/**
 * In the rail, keep the pending node count together with Settings as the
 * controls spread out. The Settings tab holds the rest of the controls,
 * including the shortcut to pending nodes.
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
  imagesRevision,
  mcpRevision,
  integrationsRevision,
  channelsRevision,
  botId,
  onAccountsChanged,
  theme: appearance,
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
  readonly imagesRevision: bigint;
  readonly mcpRevision: bigint;
  readonly integrationsRevision: bigint;
  readonly channelsRevision: bigint;
  /** The bot the chat shows, for the AI part of Settings. */
  readonly botId: number | undefined;
  readonly onAccountsChanged: () => void;
  readonly theme: ThemeControls;
}) {
  const mobile = useContext(MobileNavigation);
  const { devices } = engine;
  const currentId = engine.deviceId > 0n ? Number(engine.deviceId) : null;
  const linked = devices.find(
    ({ linked_device_id: owner }) => owner === currentId,
  );
  const disconnect = useDisconnect({
    mobile,
    node:
      linked === undefined
        ? null
        : (displayLabels(devices, deviceName).get(linked.id) ??
          deviceName(linked)),
    onDisconnect: engine.disconnect,
  });
  const deviceProps = {
    devices,
    currentId,
    onRevoke: engine.revoke,
    onRename: engine.renameNode,
    disabled: engine.status !== "online",
  };
  return (
    <>
      <span className={cn(mobile ? "contents" : "flex items-center")}>
        <SettingsDialog
          disconnect={disconnect.listButton}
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
          imagesRevision={imagesRevision}
          mcpRevision={mcpRevision}
          integrationsRevision={integrationsRevision}
          channelsRevision={channelsRevision}
          botId={botId}
          onAccountsChanged={onAccountsChanged}
          theme={appearance.choice}
          onChooseTheme={appearance.chooseTheme}
          nodesEngine={engine}
          deviceProps={deviceProps}
          tree={engine.tree}
          events={engine.events}
          searchMessages={engine.searchMessages}
          changeTree={engine.changeTree}
          online={engine.status === "online"}
        />
      </span>
      {/* In the rail these two show once the row is in use, and always for a
          finger. The dialog keeps its place on any screen. */}
      <span
        className={cn(
          mobile
            ? "contents"
            : `
              flex items-center gap-0.5 opacity-0 transition-opacity
              group-focus-within/footer:opacity-100
              group-hover/footer:opacity-100
              pointer-coarse:opacity-100
            `,
        )}
      >
        {mobile ? null : (
          <ThemeToggle
            choice={appearance.choice}
            onToggle={appearance.toggleTheme}
          />
        )}
        {disconnect.dialog}
      </span>
    </>
  );
}
