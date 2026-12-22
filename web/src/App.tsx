import { useEffect, useMemo, useRef, useState } from "react";

import { useAiState } from "./features/ai/ChatAi";

import { ConsentPage } from "./features/connect/ConsentPage";
import { useEngine } from "./features/connection";
import { PairingPage } from "./features/pairing/PairingPage";
import { usePairingOffer } from "./features/pairing/usePairingOffer";
import { settingsRevisions } from "./features/settings/revisions";
import { TelemetryNotice } from "./features/settings/TelemetryNotice";
import { useTelemetry } from "./features/settings/useTelemetry";
import { ConnectionStatus } from "./features/shell/ConnectionStatus";
import { Controls } from "./features/shell/Controls";
import { navigate } from "./features/shell/navigation";
import { ThemeToggle } from "./features/shell/ThemeToggle";
import { Workspace, useOpenChat } from "./features/shell/Workspace";
import { useTheme } from "./features/theme/useTheme";

/**
 * `pairingLink` is the `#pair=` value the page was opened with, already
 * removed from the address bar, or null. `connectRequest` is likewise the
 * `#connect=` value: an app waiting for the user's answer. It is kept only
 * here, also while this browser pairs first.
 */
export default function App({
  pairingLink = null,
  connectRequest = null,
}: {
  readonly pairingLink?: string | null;
  readonly connectRequest?: string | null;
}) {
  const engine = useEngine();
  const { theme, toggleTheme } = useTheme();
  const offer = usePairingOffer(engine, pairingLink);
  const [connecting, setConnecting] = useState(connectRequest);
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
  const chat = useOpenChat(engine);
  // The pages one device key had open are not the next one's. A link opened
  // before any key was loaded or paired waits for it.
  const pagesKey = useRef(engine.key);
  useEffect(() => {
    const before = pagesKey.current;
    pagesKey.current = engine.key;
    if (before !== "" && before !== engine.key) {
      navigate("chat", null, "replace");
      navigate("settings", null, "replace");
    }
  }, [engine.key]);
  const ai = useAiState(
    engine.key,
    status === "online",
    revisions.ai,
    revisions.aiRuns,
    engine.bots,
  );

  return (
    <div
      className="
        relative flex app-viewport flex-col overflow-clip bg-background
        font-sans text-foreground
      "
    >
      {unpaired ? (
        <>
          <PairingPage
            pairing={status === "pairing"}
            error={engine.error}
            connecting={connecting !== null}
            onPair={engine.pair}
          />
          {/* After the form in focus order; shown in the corner. */}
          <div className="absolute top-3 right-3">
            <ThemeToggle theme={theme} onToggle={toggleTheme} />
          </div>
        </>
      ) : connecting !== null ? (
        <ConsentPage
          key={engine.key}
          deviceKey={engine.key}
          request={connecting}
          onLeave={(url) => {
            // Replaces this page, so Back never returns to a used request.
            window.location.replace(url);
          }}
          onClose={() => {
            setConnecting(null);
          }}
        />
      ) : engine.key === "" ? (
        // The stored key still loads: whether this browser is paired, and so
        // which page to show, is not known yet.
        <ConnectionStatus status={status} />
      ) : (
        <Workspace
          engine={engine}
          offer={offer}
          ai={ai}
          chat={chat}
          prompt={<TelemetryNotice telemetry={telemetry} />}
          controls={
            <Controls
              engine={engine}
              telemetry={telemetry}
              aiRevision={revisions.ai}
              approvalsRevision={revisions.approvals}
              mcpRevision={revisions.mcp}
              integrationsRevision={revisions.integrations}
              channelsRevision={revisions.channels}
              botId={chat.active?.bot.id}
              onAccountsChanged={() => {
                void ai.reload();
              }}
              theme={theme}
              onToggleTheme={toggleTheme}
            />
          }
        />
      )}
    </div>
  );
}
