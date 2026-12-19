import { useEngine } from "./features/connection";
import { PairingPage } from "./features/pairing/PairingPage";
import { usePairingOffer } from "./features/pairing/usePairingOffer";
import { ConnectionStatus } from "./features/shell/ConnectionStatus";
import { DevicesDialog } from "./features/shell/DevicesDialog";
import { DisconnectDialog } from "./features/shell/DisconnectDialog";
import { TopBar } from "./features/shell/TopBar";
import { Workspace } from "./features/shell/Workspace";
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
  const currentId = engine.deviceId > 0n ? Number(engine.deviceId) : null;

  return (
    <div
      className="
        flex min-h-screen flex-col bg-background font-sans text-foreground
        lg:h-screen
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
        <Workspace engine={engine} offer={offer} />
      )}
    </div>
  );
}
