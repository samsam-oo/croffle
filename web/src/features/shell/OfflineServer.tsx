import { useEffect, useState } from "react";

import { t } from "../../i18n";
import { useServerSetup } from "../../server";
import { Button } from "../../ui";
import { Problem } from "../settings/Problem";

/** A shorter loss of the connection shows in the strip at the top only. */
const PATIENCE_MS = 10_000;

/** An earlier request banner may already have been dismissed by this point. */
export function useOfflineServer(offline: boolean) {
  const [visible, setVisible] = useState(false);
  if (!offline && visible) setVisible(false);
  useEffect(() => {
    if (!offline) return;
    const timer = window.setTimeout(() => {
      setVisible(true);
    }, PATIENCE_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [offline]);
  return {
    visible,
    dismiss: () => {
      setVisible(false);
    },
  };
}

export function OfflineServer() {
  const { open, problem } = useServerSetup();
  return (
    <div
      role="group"
      aria-label={t("shell.offline.label")}
      className="flex flex-col items-center text-foreground"
    >
      <div className="flex flex-wrap items-center justify-center gap-x-2">
        <p role="status" className="min-w-0 wrap-anywhere">
          <span className="font-medium">{t("shell.offline.unreachable")}</span>{" "}
          {t("shell.offline.retrying", { server: window.location.origin })}
        </p>
        <Button
          variant="ghost"
          size="sm"
          className="px-2 text-foreground underline underline-offset-2"
          onClick={open}
        >
          {t("shell.offline.change")}
        </Button>
      </div>
      <Problem>{problem}</Problem>
    </div>
  );
}
