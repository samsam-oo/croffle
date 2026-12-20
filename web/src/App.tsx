import { useMemo, useState } from "react";

import { useAiState } from "./features/ai/ChatAi";

import { useEngine } from "./features/connection";
import { PairingPage } from "./features/pairing/PairingPage";
import { usePairingOffer } from "./features/pairing/usePairingOffer";
import { settingsRevisions } from "./features/settings/revisions";
import { SettingsDialog } from "./features/settings/SettingsDialog";
import { TelemetryNotice } from "./features/settings/TelemetryNotice";
import { useTelemetry } from "./features/settings/useTelemetry";
import { ConnectionStatus } from "./features/shell/ConnectionStatus";
import { DevicesDialog } from "./features/shell/DevicesDialog";
import { DisconnectDialog } from "./features/shell/DisconnectDialog";
import { TopBar } from "./features/shell/TopBar";
import { Workspace, activeBot } from "./features/shell/Workspace";
import { useTheme } from "./features/theme/useTheme";

/**
 * `pairingLink` is the `#pair=` value the page was opened with, already
 * removed from the address bar, or null.
 */
export default function App({
  pairingLink = null,
}: {
  readonly pairingLink?: string | null;
}) {
  const engine = useEngine();
  const { theme, toggleTheme } = useTheme();
  const offer = usePairingOffer(engine, pairingLink);
  const { status } = engine;
  const unpaired = status === "unpaired" || status === "pairing";
  const revisions = useMemo(
    () => settingsRevisions(engine.events),
    [engine.events],
  );
  const telemetry = useTelemetry(
    engine.key,
    status === "online",
    revisions.telemetry,
  );
  const currentId = engine.deviceId > 0n ? Number(engine.deviceId) : null;
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const ai = useAiState(
    engine.key,
    status === "online",
    revisions.ai,
    revisions.aiRuns,
    engine.bots,
  );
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
        status={unpaired ? null : <ConnectionStatus status={status} />}
        actions={
          unpaired ? null : (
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
                aiRevision={revisions.ai}
                botId={active?.id}
                onAccountsChanged={() => {
                  void ai.reload();
                }}
              />
              <DisconnectDialog onDisconnect={engine.disconnect} />
            </>
          )
        }
      />
      {unpaired ? (
        <PairingPage
          pairing={status === "pairing"}
          error={engine.error}
          onPair={engine.pair}
        />
      ) : (
        <>
          <TelemetryNotice telemetry={telemetry} />
          <Workspace
            engine={engine}
            offer={offer}
            ai={ai}
            selectedId={selectedId}
            onSelect={setSelectedId}
          />
        </>
      )}
    </div>
  );
}
