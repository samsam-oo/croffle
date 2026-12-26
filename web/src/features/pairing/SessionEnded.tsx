import { Button } from "../../ui";
import type { Engine } from "../connection";
import { CroffleMark } from "../shell/CroffleMark";
import { DisconnectDialog } from "../shell/DisconnectDialog";
import type { PairingOffer } from "./usePairingOffer";

/** No data from the previous workspace, and no automatic account switch. */
export function SessionEnded({
  engine,
  offer,
}: {
  readonly engine: Engine;
  readonly offer: PairingOffer;
}) {
  const suspended = engine.status === "suspended";
  return (
    <main
      className="
        relative flex min-h-0 min-w-0 flex-1 overflow-y-auto edge-top edge-right
        edge-bottom edge-left px-6 py-12
      "
    >
      <div className="m-auto flex w-full pairing-width flex-col gap-6">
        <CroffleMark />
        <div className="flex flex-col gap-2">
          <h1 className="text-2xl font-semibold tracking-tight">
            {suspended ? "Account suspended" : "Pairing changed"}
          </h1>
          <p className="text-base text-muted-foreground">
            {suspended
              ? "Contact an administrator to restore access, then reload. This device is still paired."
              : "This tab no longer has the saved pairing. Reload to use the current pairing or pair again."}
          </p>
        </div>
        {engine.error === null ? null : (
          <p role="alert" className="text-sm text-destructive">
            {engine.error}
          </p>
        )}
        {suspended && offer.needsConsent ? (
          <section aria-label="Pairing link" className="flex flex-col gap-3">
            <p className="text-sm text-muted-foreground">
              Pair again with the link you opened? This will replace the saved
              pairing. You’ll need a new link to switch back.
            </p>
            <div className="flex gap-2">
              <Button variant="secondary" onClick={offer.dismiss}>
                Ignore
              </Button>
              <Button onClick={offer.accept}>Pair again</Button>
            </div>
          </section>
        ) : (
          <div className="flex items-center gap-2">
            <Button
              onClick={() => {
                window.location.reload();
              }}
            >
              Reload
            </Button>
            {suspended ? (
              <DisconnectDialog node={null} onDisconnect={engine.disconnect} />
            ) : null}
          </div>
        )}
      </div>
    </main>
  );
}
