import { useState } from "react";
import type { Engine } from "../connection";
import { Conversation } from "../chat/Conversation";
import { CreateBotDialog } from "../bots/CreateBotDialog";
import type { PairingOffer } from "../pairing/usePairingOffer";
import { Roster } from "../roster/Roster";
import { ScreenPanel } from "../screen/ScreenPanel";
import { Button } from "../../ui";
import { Notice } from "./Notice";

function EmptyConversation({ engine }: { readonly engine: Engine }) {
  const online = engine.status === "online";
  return (
    <section
      aria-labelledby="empty-heading"
      className="flex flex-1 flex-col items-center justify-center gap-3 p-8"
    >
      <h2 id="empty-heading" className="text-lg font-semibold text-foreground">
        {online ? "No bots yet" : "Connecting to the engine"}
      </h2>
      <p className="text-center text-sm text-muted-foreground">
        {online
          ? "Create a bot to start a conversation."
          : "Bots appear once the engine answers."}
      </p>
      {online ? (
        <CreateBotDialog
          onCreate={engine.createBot}
          disabled={false}
          triggerLabel="Create a bot"
        />
      ) : null}
    </section>
  );
}

/** The paired three-column app: roster, conversation, screen panel; stacked on narrow screens. */
export function Workspace({
  engine,
  offer,
}: {
  readonly engine: Engine;
  readonly offer: PairingOffer;
}) {
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const bot =
    engine.bots.find((candidate) => candidate.id === selectedId) ??
    engine.bots[0] ??
    null;
  const online = engine.status === "online";

  return (
    <>
      {offer.needsConsent ? (
        <Notice
          tone="neutral"
          role="region"
          label="Pairing link"
          actions={
            <>
              <Button variant="secondary" size="sm" onClick={offer.dismiss}>
                Ignore
              </Button>
              <Button size="sm" onClick={offer.accept}>
                Pair again
              </Button>
            </>
          }
        >
          This page was opened with a pairing link, but this browser is already
          paired. Pairing again replaces its device key.
        </Notice>
      ) : null}
      {engine.status === "offline" ? (
        <Notice tone="warning" role="status" label={null} actions={null}>
          {engine.error ??
            "The engine is unreachable. Reconnecting automatically."}
        </Notice>
      ) : engine.error === null ? null : (
        <Notice tone="destructive" role="alert" label={null} actions={null}>
          {engine.error}
        </Notice>
      )}
      <main
        className="
          flex flex-1 flex-col
          lg:grid lg:min-h-0 lg:grid-cols-12
        "
      >
        <Roster
          bots={engine.bots}
          selectedId={bot?.id ?? null}
          onSelect={setSelectedId}
          onCreate={engine.createBot}
          canCreate={online}
        />
        <div
          className="
            flex min-h-0 min-w-0 flex-col
            lg:col-span-6
            xl:col-span-7
          "
        >
          {bot === null ? (
            <EmptyConversation engine={engine} />
          ) : (
            <Conversation key={bot.id} engine={engine} bot={bot} />
          )}
        </div>
        <div
          className="
            flex min-h-0 min-w-0 flex-col border-t border-border
            lg:col-span-3 lg:border-t-0 lg:border-l
          "
        >
          <ScreenPanel engine={engine} />
        </div>
      </main>
    </>
  );
}
