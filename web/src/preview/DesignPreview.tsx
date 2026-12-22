import { Monitor, Smartphone } from "lucide-react";
import { useState } from "react";

import { useAiState } from "../features/ai/ChatAi";
import { usePairingOffer } from "../features/pairing/usePairingOffer";
import type { TelemetryState } from "../features/settings/api";
import type { Telemetry } from "../features/settings/useTelemetry";
import { Controls } from "../features/shell/Controls";
import { Workspace, useOpenChat } from "../features/shell/Workspace";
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
 * The real app shell (rail, dialogs, workspace) on fixture data, rendered
 * inside the preview frame at `#design-preview-app`.
 */
export function DesignPreviewApp() {
  const engine = useFixtureEngine();
  const { theme, toggleTheme } = useTheme();
  const telemetry = useLocalTelemetry();
  // No link: the preview never pairs, so no consent notice shows.
  const offer = usePairingOffer(engine, null);
  const chat = useOpenChat(engine);
  // Fixture answers never change, so no cursor ever moves.
  const ai = useAiState(
    engine.key,
    engine.status === "online",
    0n,
    0n,
    engine.bots,
  );

  return (
    <div
      className="
        flex app-viewport flex-col overflow-clip bg-background font-sans
        text-foreground
      "
    >
      <Workspace
        engine={engine}
        offer={offer}
        ai={ai}
        chat={chat}
        prompt={null}
        controls={
          <Controls
            engine={engine}
            telemetry={telemetry}
            aiRevision={0n}
            approvalsRevision={0n}
            mcpRevision={0n}
            integrationsRevision={0n}
            channelsRevision={0n}
            botId={chat.active?.bot.id}
            onAccountsChanged={() => {
              void ai.reload();
            }}
            theme={theme}
            onToggleTheme={toggleTheme}
          />
        }
      />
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
            width === "desktop" ? "w-full" : "mb-3 rounded-2xl",
          )}
        />
      </div>
    </div>
  );
}
