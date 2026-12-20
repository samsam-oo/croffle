import { ChevronLeft, ChevronRight, MonitorSmartphone } from "lucide-react";
import { useEffect, useId, useMemo, useRef, useState } from "react";
import { hasSignedIn, type AiView } from "../ai/ChatAi";
import type { Bot, Engine } from "../connection";
import { Conversation } from "../chat/Conversation";
import { CreateBotDialog } from "../bots/CreateBotDialog";
import type { PairingOffer } from "../pairing/usePairingOffer";
import { Roster } from "../roster/Roster";
import { summarize } from "../roster/summary";
import { ScreenPanel } from "../screen/ScreenPanel";
import { Button, cn } from "../../ui";
import { Notice } from "./Notice";

/** Which pane a narrow screen shows; wide screens show all three. */
type View = "list" | "chat" | "screen";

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

/** The bot the chat shows: the selected one, else the first. */
export function activeBot(
  bots: readonly Bot[],
  selectedId: number | null,
): Bot | null {
  return bots.find((bot) => bot.id === selectedId) ?? bots[0] ?? null;
}

/**
 * The paired app: roster, conversation, and screen panel side by side on
 * wide screens, told apart by tone. A narrow screen shows one at a time like
 * a messenger; the others stay mounted in the same grid cell, hidden, so the
 * conversation keeps its draft and scroll position. Until any AI account is
 * signed in, a hint points to the chat's Connect AI card.
 */
export function Workspace({
  engine,
  offer,
  ai,
  selectedId,
  onSelect,
}: {
  readonly engine: Engine;
  readonly offer: PairingOffer;
  readonly ai: AiView;
  /** The bot the user picked; see `activeBot`. */
  readonly selectedId: number | null;
  readonly onSelect: (id: number) => void;
}) {
  const [view, setView] = useState<View>("list");
  // Hidden for this page only; it returns until an AI is connected.
  const [hintDismissed, setHintDismissed] = useState(false);
  const panelId = useId();
  const nodesId = useId();
  const selectedRow = useRef<HTMLButtonElement>(null);
  const screenToggle = useRef<HTMLButtonElement>(null);
  const chatBack = useRef<HTMLButtonElement>(null);
  const screenBack = useRef<HTMLButtonElement>(null);
  // Focus follows a view change the user made, never the first render.
  const navigated = useRef(false);
  // The list control to return focus to.
  const returnTo = useRef<"row" | "toggle">("row");
  const bot = activeBot(engine.bots, selectedId);
  const online = engine.status === "online";
  const hint = !hintDismissed && ai.state !== null && !hasSignedIn(ai.state);
  // Without a bot the chat pane has no way back, so the list shows instead.
  const shown = view === "chat" && bot === null ? "list" : view;
  const { events, bots, deviceId, devices } = engine;
  const summaries = useMemo(
    () => summarize(events, bots, { deviceId, devices }),
    [events, bots, deviceId, devices],
  );
  const onlineNodes = engine.nodes.filter((node) => node.online).length;

  useEffect(() => {
    if (!navigated.current) {
      return;
    }
    // Wide screens hide the back buttons and the toggle; focus stays put.
    const target =
      shown === "chat"
        ? chatBack.current
        : shown === "screen"
          ? screenBack.current
          : returnTo.current === "toggle"
            ? screenToggle.current
            : selectedRow.current;
    target?.focus();
  }, [shown]);

  const open = (next: View) => {
    navigated.current = true;
    setView(next);
  };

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
      {hint ? (
        <Notice
          tone="neutral"
          role="region"
          label="Getting started"
          actions={
            <>
              <Button
                variant="secondary"
                size="sm"
                onClick={() => {
                  setHintDismissed(true);
                }}
              >
                Not now
              </Button>
              {bot === null || shown === "chat" ? null : (
                <Button
                  size="sm"
                  className="lg:hidden"
                  onClick={() => {
                    open("chat");
                  }}
                >
                  Show Connect AI
                </Button>
              )}
            </>
          }
        >
          Bots only echo your messages until you connect an AI. Use Connect AI
          in a chat to sign in with Claude or ChatGPT.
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
          grid min-h-0 flex-1 grid-cols-1 grid-rows-1
          lg:grid-cols-12
        "
      >
        <div
          className={cn(
            `
              col-start-1 row-start-1 flex min-h-0 min-w-0 flex-col bg-sidebar
              lg:visible lg:col-span-3 lg:col-start-auto
              xl:col-span-2
            `,
            shown !== "list" && "invisible",
          )}
        >
          <Roster
            bots={engine.bots}
            summaries={summaries}
            selectedId={bot?.id ?? null}
            selectedRef={selectedRow}
            onSelect={(id) => {
              onSelect(id);
              returnTo.current = "row";
              open("chat");
            }}
            onCreate={engine.createBot}
            canCreate={online}
          />
          <div
            className="
              px-2 pt-2 safe-bottom
              lg:hidden
            "
          >
            <Button
              ref={screenToggle}
              variant="ghost"
              aria-controls={panelId}
              aria-expanded={shown === "screen"}
              aria-describedby={nodesId}
              onClick={() => {
                returnTo.current = "toggle";
                open("screen");
              }}
              className="
                w-full justify-start gap-3 rounded-xl px-3 py-2 text-left
                hover:bg-surface-raised/60
              "
            >
              <span
                aria-hidden="true"
                className="
                  flex h-10 w-10 shrink-0 items-center justify-center
                  rounded-full bg-foreground/10 text-foreground
                "
              >
                <MonitorSmartphone className="size-4" />
              </span>
              <span className="flex min-w-0 flex-1 flex-col">
                <span className="text-base font-medium text-foreground">
                  Screen
                </span>
                <span
                  id={nodesId}
                  aria-hidden="true"
                  className="truncate text-sm font-normal text-muted-foreground"
                >
                  {engine.nodes.length === 0
                    ? "No nodes yet"
                    : `Nodes: ${String(onlineNodes)} of ${String(engine.nodes.length)} online`}
                </span>
              </span>
              <ChevronRight aria-hidden="true" className="size-4 shrink-0" />
            </Button>
          </div>
        </div>
        <div
          className={cn(
            `
              col-start-1 row-start-1 flex min-h-0 min-w-0 flex-col
              bg-background
              lg:visible lg:col-span-6 lg:col-start-auto
              xl:col-span-7
            `,
            shown !== "chat" && "invisible",
          )}
        >
          {bot === null ? (
            <EmptyConversation engine={engine} />
          ) : (
            <Conversation
              key={bot.id}
              engine={engine}
              bot={bot}
              ai={ai}
              navigation={
                <Button
                  ref={chatBack}
                  variant="ghost"
                  size="icon"
                  aria-label="Back to bots"
                  onClick={() => {
                    open("list");
                  }}
                  className="
                    -ml-2 shrink-0 rounded-full
                    lg:hidden
                  "
                >
                  <ChevronLeft aria-hidden="true" className="size-5" />
                </Button>
              }
            />
          )}
        </div>
        <div
          id={panelId}
          className={cn(
            `
              col-start-1 row-start-1 min-h-0 min-w-0 overflow-y-auto bg-surface
              safe-bottom
              lg:visible lg:col-span-3 lg:col-start-auto
            `,
            shown !== "screen" && "invisible",
          )}
        >
          <div
            className="
              flex items-center px-2 pt-2
              lg:hidden
            "
          >
            <Button
              ref={screenBack}
              variant="ghost"
              size="icon"
              aria-label="Back to bots"
              onClick={() => {
                open("list");
              }}
              className="rounded-full"
            >
              <ChevronLeft aria-hidden="true" className="size-5" />
            </Button>
          </div>
          <ScreenPanel engine={engine} />
        </div>
      </main>
    </>
  );
}
