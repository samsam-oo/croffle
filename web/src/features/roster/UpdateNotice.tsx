import { X } from "lucide-react";
import { memo, useId, useSyncExternalStore } from "react";

import { t, useLocale } from "../../i18n";
import { Button, cn } from "../../ui";
import { useClientUpdate } from "../shell/clientUpdate";
import type { Unsent } from "../shell/unsent";

const NOTHING_UNSENT: Unsent = {
  subscribe: () => () => undefined,
  any: () => false,
};

/**
 * Suggests a reload once the engine serves a newer client, and says so while
 * that would lose something. It stays until dismissed, so unlike the notices
 * that go by themselves it covers no chat on wide screens either.
 */
export const UpdateNotice = memo(function UpdateNotice({
  online,
  mismatches = 0,
  unsent = NOTHING_UNSENT,
  sending,
}: {
  readonly online: boolean;
  /** As `Engine.mismatches`: the engine answers, but not to this page. */
  readonly mismatches?: number | undefined;
  readonly unsent?: Unsent | undefined;
  /** A message waits for the engine to confirm it, or failed. */
  readonly sending: boolean;
}) {
  useLocale();
  const { available, dismiss } = useClientUpdate(online, mismatches);
  const drafted = useSyncExternalStore(unsent.subscribe, unsent.any);
  const lossId = useId();
  const loses = drafted || sending;
  return (
    // Always mounted so that its text is announced as it comes.
    <div
      className={cn(
        available
          ? `
            mx-3 mb-2 flex shrink-0 items-center gap-1 rounded-2xl bg-popover
            py-0.5 pr-0.5 pl-3 text-xs text-foreground shadow-md
            motion-safe:animate-rise-in
            max-lg:order-2 max-lg:text-base
            lg:mt-2
          `
          : "sr-only",
      )}
    >
      <div className="min-w-0 flex-1 py-1">
        <p role="status">{available ? t("roster.update.available") : null}</p>
        {available && loses ? (
          <p id={lossId} className="text-muted-foreground">
            {t("roster.update.loses")}
          </p>
        ) : null}
      </div>
      {available ? (
        <>
          <Button
            variant="ghost"
            size="sm"
            disabled={!online && mismatches === 0}
            aria-describedby={loses ? lossId : undefined}
            onClick={() => {
              window.location.reload();
            }}
            className="
              rounded-full px-2 text-foreground
              max-lg:text-base
            "
          >
            {t("roster.update.reload")}
          </Button>
          <Button
            variant="ghost"
            size="icon"
            aria-label={t("roster.update.dismiss")}
            title={t("roster.update.dismiss")}
            onClick={dismiss}
          >
            <X aria-hidden="true" className="size-4" />
          </Button>
        </>
      ) : null}
    </div>
  );
});
