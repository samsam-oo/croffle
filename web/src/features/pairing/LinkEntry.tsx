import { useEffect, useRef, useState } from "react";

import { useServerSetup } from "../../server";
import { Button } from "../../ui";
import type { LinkNeed } from "../connection";
import { Problem } from "../settings/Problem";
import { CroffleMark } from "../shell/CroffleMark";

/** How long to wait for the removal of an earlier key before going on. */
const PATIENCE_MS = 10_000;

/** The strip over the top edge of the window, as `ConnectionStatus` shows it. */
function Progress({ label }: { readonly label: string }) {
  return (
    <div className="pointer-events-none absolute connection-edge z-overlay">
      <div
        role="progressbar"
        aria-label={label}
        className="progress-strip text-primary"
      />
    </div>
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
              This device is not paired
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
            Enter pairing link
          </Button>
        </div>
      ) : (
        <>
          <Progress label={pairing ? "Pairing" : "Opening server setup"} />
          <p
            role="status"
            className="m-auto text-base wrap-anywhere text-muted-foreground"
          >
            {pairing ? `Pairing with ${window.location.host}…` : ""}
          </p>
        </>
      )}
    </main>
  );
}
