import { useState, useSyncExternalStore } from "react";

import { useAiState } from "../features/ai/ChatAi";
import { usePairingOffer } from "../features/pairing/usePairingOffer";
import type { TelemetryState } from "../features/settings/api";
import type { Notifications } from "../features/settings/useNotifications";
import type { Telemetry } from "../features/settings/useTelemetry";
import { Controls } from "../features/shell/Controls";
import { useCleanAddress } from "../features/shell/navigation";
import { Workspace, useOpenChat } from "../features/shell/Workspace";
import { useTheme } from "../features/theme/useTheme";
import { aiRevision, subscribeAi } from "./ai";
import { useFixtureEngine } from "./fixtures";
import { PreviewFrame } from "./PreviewFrame";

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

/** Mobile notifications on fixture data: this device never registers. */
function useLocalNotifications(): Notifications {
  // Read once before the app cleans the address.
  const [options] = useState(() => new URLSearchParams(location.search));
  const [choice, choose] = useState<boolean | "denied">(
    options.get("permission") === "denied" ? "denied" : false,
  );
  return {
    platform: options.get("platform") === "android" ? "android" : "ios",
    online: true,
    gateway:
      options.get("gateway") === "off" ? null : "https://gateway.example.com",
    on: choice === true,
    banner: null,
    dismiss: () => undefined,
    hold: () => undefined,
    switching: null,
    problem: choice === "denied" ? "denied" : null,
    choose,
    refresh: () => undefined,
  };
}

/**
 * The real app shell (rail, dialogs, workspace) on fixture data, rendered
 * inside the preview frame at `#design-preview-app`. As in the app, the node
 * on this computer shows only where the page is marked as in the desktop app.
 */
export function DesignPreviewApp() {
  useCleanAddress();
  const engine = useFixtureEngine();
  const theme = useTheme();
  const telemetry = useLocalTelemetry();
  const notifications = useLocalNotifications();
  // No link: the preview never pairs, so no consent notice shows.
  const offer = usePairingOffer(engine, null);
  const chat = useOpenChat(engine);
  // Only a saved model order changes a fixture answer that others show.
  const revision = useSyncExternalStore(subscribeAi, aiRevision);
  const ai = useAiState(
    engine.key,
    engine.status === "online",
    revision,
    0n,
    engine.bots,
  );

  return (
    <div
      className="
        app-viewport flex flex-col overflow-clip bg-background font-sans
        text-foreground
      "
    >
      <Workspace
        engine={engine}
        offer={offer}
        ai={ai}
        chat={chat}
        prompt={null}
        controls={(botId, api, notice) => (
          <Controls
            engine={engine}
            people={api}
            peopleNotice={notice}
            telemetry={telemetry}
            notifications={notifications}
            aiRevision={revision}
            approvalsRevision={0n}
            askingRevision={0n}
            learningRevision={0n}
            permissionsRevision={0n}
            mcpRevision={0n}
            integrationsRevision={0n}
            channelsRevision={0n}
            botId={botId}
            onAccountsChanged={() => {
              void ai.reload();
            }}
            theme={theme}
          />
        )}
      />
    </div>
  );
}

/**
 * Dev-only design preview at `#design-preview`: the app shell in a frame
 * whose width can be switched.
 */
export function DesignPreview() {
  return (
    <PreviewFrame title="Croffle design preview" src="/#design-preview-app" />
  );
}
