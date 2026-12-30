import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";

import { t, useLocale } from "../../i18n";
import { Button } from "../../ui";
import { BotPictures } from "../bots/BotPictures";
import { useEngine } from "../connection";
import { ConnectionStatus } from "../shell/ConnectionStatus";
import { useTheme } from "../theme/useTheme";
import { QuickChat } from "./QuickChat";

/** The secondary never mounts pairing, server controls or notifications. */
export function QuickChatRoot() {
  useLocale();
  useTheme();
  const engine = useEngine();
  const [problem, setProblem] = useState<string | null>(null);
  const unavailable =
    engine.status === "unpaired" ||
    engine.status === "pairing" ||
    engine.status === "suspended" ||
    engine.status === "replaced";
  return (
    <div
      className="
        app-viewport flex min-h-0 flex-col overflow-hidden bg-background
        font-sans text-foreground
      "
    >
      {unavailable ? (
        <div
          className="flex flex-1 items-center justify-between gap-3 px-6 py-4"
          data-tauri-drag-region
        >
          <p role="alert" className="text-sm">
            {problem ?? engine.error ?? t("app.quickChat.pairFirst")}
          </p>
          <Button
            variant="outline"
            onClick={() => {
              setProblem(null);
              void invoke("quick_chat_window", { action: "open" }).catch(() => {
                setProblem(t("app.quickChat.openFailed"));
              });
            }}
          >
            {t("app.quickChat.openApp")}
          </Button>
        </div>
      ) : engine.key === "" ? (
        <ConnectionStatus status={engine.status} />
      ) : (
        <BotPictures engine={engine}>
          <QuickChat engine={engine} />
        </BotPictures>
      )}
    </div>
  );
}
