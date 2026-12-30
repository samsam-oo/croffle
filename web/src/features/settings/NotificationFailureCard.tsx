import { X } from "lucide-react";

import { useT } from "../../i18n";
import { Button, Card } from "../../ui";
import type { NotificationOpen } from "./notificationOpen";

/**
 * A reply or answer from a system notification that did not arrive. The
 * window may have been in the back, so it stays until the user closes it.
 */
export function NotificationFailureCard({
  failure,
  dismiss,
  openFailed,
}: NotificationOpen) {
  const t = useT();
  if (failure === null) return null;
  return (
    <div
      className="
        pointer-events-none absolute inset-x-0 top-16 z-overlay flex justify-end
        edge-top edge-right edge-left px-3 pt-1
        sm:top-20 sm:px-6 sm:pt-0
      "
    >
      <Card
        className="
          pointer-events-auto relative flex w-full flex-col items-start gap-3
          bg-surface-raised p-4 pr-12 shadow-md
          motion-safe:animate-rise-in
          sm:notification-width
        "
      >
        <div role="alert" className="flex flex-col gap-1 text-sm">
          <p className="font-medium text-foreground">
            {t(
              failure.kind === "reply"
                ? "notifications.failed.reply"
                : "notifications.failed.answer",
            )}
          </p>
          <p className="wrap-anywhere text-muted-foreground">
            {failure.problem.text()}
          </p>
        </div>
        <Button variant="secondary" size="sm" onClick={openFailed}>
          {t("notifications.openChat")}
        </Button>
        <Button
          variant="ghost"
          size="icon"
          aria-label={t("notifications.dismiss")}
          className="
            absolute top-2 right-2
            pointer-coarse:top-0 pointer-coarse:right-0
          "
          onClick={dismiss}
        >
          <X aria-hidden="true" className="size-4" />
        </Button>
      </Card>
    </div>
  );
}
