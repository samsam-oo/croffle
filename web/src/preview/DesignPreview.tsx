import { Monitor, Smartphone } from "lucide-react";
import { useState } from "react";

import { useAiState } from "../features/ai/ChatAi";
import { usePairingOffer } from "../features/pairing/usePairingOffer";
import type { TelemetryState } from "../features/settings/api";
import { SettingsDialog } from "../features/settings/SettingsDialog";
import type { Telemetry } from "../features/settings/useTelemetry";
import { ConnectionStatus } from "../features/shell/ConnectionStatus";
import { DevicesDialog } from "../features/shell/DevicesDialog";
import { DisconnectDialog } from "../features/shell/DisconnectDialog";
import { TopBar } from "../features/shell/TopBar";
import { Workspace, activeBot } from "../features/shell/Workspace";
import { useTheme } from "../features/theme/useTheme";
import { Button, cn } from "../ui";
import { useFixtureEngine } from "./fixtures";
import "./preview.css";

/** The telemetry choice kept in memory: nothing is read, saved, or reported. */
function useLocalTelemetry(): Telemetry {
  const [state, setState] = useState<TelemetryState>({
    enabled: false,
    asked: true,
    configured: true,
  });
  const choose = (enabled: boolean) => {
    setState({ enabled, asked: true, configured: true });
  };
  return {
    state,
    saving: false,
    failed: false,
    choose,
    answer: choose,
    refresh: () => undefined,
  };
}

/**
 * The real app shell (top bar, dialogs, workspace) on fixture data, rendered
 * inside the preview frame at `#design-preview-app`.
 */
export function DesignPreviewApp() {
  const engine = useFixtureEngine();
  const { theme, toggleTheme } = useTheme();
  const telemetry = useLocalTelemetry();
  // No link: the preview never pairs, so no consent notice shows.
  const offer = usePairingOffer(engine, null);
  const { status } = engine;
  const currentId = engine.deviceId > 0n ? Number(engine.deviceId) : null;
  const [selectedId, setSelectedId] = useState<number | null>(null);
  // Fixture answers never change, so no cursor ever moves.
  const ai = useAiState(engine.key, status === "online", 0n, 0n, engine.bots);
  const active = activeBot(engine.bots, selectedId);

  return (
    <div
      className="
        flex app-viewport flex-col overflow-y-auto bg-background font-sans
        text-foreground
      "
    >
      <TopBar
        theme={theme}
        onToggleTheme={toggleTheme}
        status={
          status === "unpaired" || status === "pairing" ? null : (
            <ConnectionStatus status={status} />
          )
        }
        actions={
          <>
            <DevicesDialog
              devices={engine.devices}
              currentId={currentId}
              onRevoke={engine.revoke}
              disabled={status !== "online"}
            />
            <SettingsDialog
              telemetry={telemetry}
              engineKey={engine.key}
              bots={engine.bots}
              aiRevision={0n}
              botId={active?.id}
              onAccountsChanged={() => {
                void ai.reload();
              }}
            />
            <DisconnectDialog onDisconnect={engine.disconnect} />
          </>
        }
      />
      <Workspace
        engine={engine}
        offer={offer}
        ai={ai}
        selectedId={selectedId}
        onSelect={setSelectedId}
      />
    </div>
  );
}

type Width = "desktop" | "mobile";

/**
 * Dev-only design preview at `#design-preview`: a slim width switch over a
 * frame holding the app shell, so media queries see the true width. The
 * frame stays mounted, so switching keeps its theme and state.
 */
export function DesignPreview() {
  const [width, setWidth] = useState<Width>("desktop");
  return (
    <div className="flex app-viewport flex-col bg-muted">
      <div className="flex shrink-0 items-center gap-2 px-3 py-1">
        <span className="text-xs font-medium text-muted-foreground">
          Design preview · fixture data
        </span>
        <div
          role="group"
          aria-label="Preview width"
          className="ml-auto flex items-center gap-1"
        >
          <Button
            variant="ghost"
            size="sm"
            aria-pressed={width === "desktop"}
            onClick={() => {
              setWidth("desktop");
            }}
          >
            <Monitor aria-hidden="true" className="size-4" />
            Desktop
          </Button>
          <Button
            variant="ghost"
            size="sm"
            aria-pressed={width === "mobile"}
            onClick={() => {
              setWidth("mobile");
            }}
          >
            <Smartphone aria-hidden="true" className="size-4" />
            Mobile 390
          </Button>
        </div>
      </div>
      <div className="flex min-h-0 flex-1 flex-col items-center">
        <iframe
          title="croffle design preview"
          src="/#design-preview-app"
          data-preview-width={width}
          className={cn(
            "flex-1 bg-background",
            width === "desktop" ? "w-full" : "mb-3 rounded-2xl shadow-md",
          )}
        />
      </div>
    </div>
  );
}
