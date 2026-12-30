import { useEffect, useRef, useState } from "react";

import { t } from "../../i18n";
import { useServerSetup } from "../../server";
import { Button } from "../../ui";
import type { LinkNeed, LinkRetry } from "../connection";
import { Problem } from "../settings/Problem";
import { CroffleMark } from "../shell/CroffleMark";

/** How long to wait for the removal of an earlier key before going on. */
const PATIENCE_MS = 10_000;

/** The same activity signal as `ConnectionStatus`. */
function Progress({ label }: { readonly label: string }) {
  return (
    <div className="pointer-events-none absolute connection-edge z-overlay">
      <div
        role="progressbar"
        aria-label={label}
        className="
          text-primary
          lg:progress-strip
        "
      >
        <span />
      </div>
    </div>
  );
}

/** A link is already in hand. Never ask for it a second time. */
export function OpeningLink() {
  return (
    <>
      <Progress label={t("pairing.opening.label")} />
      <div className="m-auto flex flex-col gap-2">
        <p role="status" className="text-base font-medium">
          {t("pairing.opening")}
        </p>
        <p className="text-sm wrap-anywhere text-muted-foreground">
          {window.location.origin}
        </p>
      </div>
    </>
  );
}

/** A retry may spend the link. Only an explicit choice sends it again. */
export function RetryLink({ attempt }: { readonly attempt: LinkRetry }) {
  const { busy, message, retry, cancel } = attempt;
  return (
    <main
      className="
        flex min-h-0 min-w-0 flex-1 overflow-y-auto edge-top edge-right
        edge-bottom edge-left px-6 py-12
      "
    >
      <div className="m-auto flex w-full pairing-width flex-col gap-6">
        <CroffleMark />
        {busy ? (
          <OpeningLink />
        ) : (
          <>
            <div className="flex flex-col gap-2">
              <h1 className="text-2xl font-semibold tracking-tight">
                {t("pairing.openFailed")}
              </h1>
              <p className="text-sm wrap-anywhere text-muted-foreground">
                {window.location.origin}
              </p>
            </div>
            <Problem>{message}</Problem>
          </>
        )}
        <div className="flex flex-wrap gap-3">
          <Button autoFocus className="flex-1" disabled={busy} onClick={retry}>
            {t("common.tryAgain")}
          </Button>
          <Button variant="outline" disabled={busy} onClick={cancel}>
            {t("pairing.cancel")}
          </Button>
        </div>
      </div>
    </main>
  );
}

/**
 * Stands in for the pairing page in the apps whose server setup takes the
 * pairing link (see `setupTakesPairingLink`): shows a pairing under way, and
 * otherwise goes back to that setup by itself, once. It stays only to show
 * an error that a new link does not solve, or that the setup did not open.
 */
export function LinkEntry({
  pairing,
  need,
  error,
}: {
  /** A link is being redeemed or is about to be. */
  readonly pairing: boolean;
  /** Null while an earlier key is still being removed. */
  readonly need: LinkNeed | null;
  readonly error: string | null;
}) {
  const { enterLink, problem } = useServerSetup();
  const [waited, setWaited] = useState(false);
  const left = useRef(false);

  const clearing = !pairing && need === null;
  useEffect(() => {
    if (!clearing) return;
    const timer = window.setTimeout(() => {
      setWaited(true);
    }, PATIENCE_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [clearing]);

  const reason = need === "refused" ? "failed" : "required";
  const leaving = !pairing && (need === null ? waited : need !== "held");
  useEffect(() => {
    if (!leaving || left.current) return;
    left.current = true;
    enterLink(reason);
  }, [leaving, reason, enterLink]);

  const held = !pairing && (need === "held" || problem !== null);
  return (
    <main
      className="
        flex min-h-0 min-w-0 flex-1 overflow-y-auto edge-top edge-right
        edge-bottom edge-left px-6 py-12
      "
    >
      {held ? (
        <div className="m-auto flex w-full pairing-width flex-col gap-6">
          <CroffleMark />
          <div className="flex flex-col gap-2">
            <h1 className="text-2xl font-semibold tracking-tight">
              {t("pairing.notPaired")}
            </h1>
            <p className="text-sm wrap-break-word text-muted-foreground">
              {window.location.origin}
            </p>
          </div>
          <Problem>{error}</Problem>
          <Problem>{problem}</Problem>
          <Button
            className="w-full"
            onClick={() => {
              enterLink(reason);
            }}
          >
            {t("pairing.enterLink")}
          </Button>
        </div>
      ) : pairing ? (
        <OpeningLink />
      ) : (
        <Progress label={t("pairing.openingSetup")} />
      )}
    </main>
  );
}
