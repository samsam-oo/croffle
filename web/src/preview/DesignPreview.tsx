import { Monitor, Smartphone } from "lucide-react";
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
import { useLocale } from "../i18n";
import { Button, cn, ContextMenu } from "../ui";
import { aiRevision, subscribeAi } from "./ai";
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

/** Mobile notifications on fixture data: this device never registers. */
function useLocalNotifications(): Notifications {
  // Read once before the app cleans the address.
  const [options] = useState(() => new URLSearchParams(location.search));
  const [choice, choose] = useState<boolean | "denied">(
    options.get("permission") === "denied" ? "denied" : false,
  );
  const [test, setTest] = useState<Notifications["test"]>(null);
  const configured = options.get("gateway") !== "off";
  return {
    test,
    sendTest: () => {
      setTest({
        result:
          choice === "denied"
            ? "denied"
            : !configured
              ? "not_configured"
              : choice
                ? "sent"
                : "not_enabled",
      });
    },
    platform: options.get("platform") === "android" ? "android" : "ios",
    online: true,
    gateway: configured ? "https://gateway.example.com" : null,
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
  useLocale();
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
            imagesRevision={0n}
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
      <ContextMenu />
    </div>
  );
}

type Width = "desktop" | "mobile";

/**
 * Dev-only design preview at `#design-preview`: a slim width switch over a
 * frame holding the app shell, so media queries see the true width. The
 * frame stays mounted, so switching keeps its state. The frame shares this
 * origin's saved theme, so a reload of either page restores the choice.
 */
export function DesignPreview() {
  const [width, setWidth] = useState<Width>("desktop");
  return (
    <div
      className="
        app-viewport flex flex-col edge-top edge-right edge-bottom edge-left
        bg-muted
      "
    >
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
          title="Croffle design preview"
          src="/#design-preview-app"
          data-preview-width={width}
          className={cn(
            "flex-1 bg-background",
            width === "desktop" ? "w-full" : "mb-3 rounded-2xl",
          )}
        />
      </div>
    </div>
  );
}
