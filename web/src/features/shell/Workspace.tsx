import { ChevronLeft } from "lucide-react";
import {
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import { hasSignedIn, type AiView } from "../ai/ChatAi";
import { useChatModels } from "../ai/ChatAiModel";
import {
  primaryTree,
  type Bot,
  type ChatRoom,
  type ChatTree,
  type Engine,
} from "../connection";
import { MESSAGES } from "../connection/client";
import { Conversation } from "../chat/Conversation";
import { ChatHistories } from "../chat/histories";
import { NewChat } from "../chat/NewChat";
import { present } from "../chat/recipients";
import { useNewChat } from "../chat/useNewChat";
import { CreateBotDialog } from "../bots/CreateBotDialog";
import { useCreateBot } from "../bots/useCreateBot";
import type { PairingOffer } from "../pairing/usePairingOffer";
import { archiveIndex, isUnusedPrimary } from "../roster/explorer";
import { Roster } from "../roster/Roster";
import { ScreenPanel } from "../screen/ScreenPanel";
import { useStepShots } from "../screen/shots";
import { Button, cn } from "../../ui";
import { ConnectionStatus } from "./ConnectionStatus";
import {
  navigate,
  parseRouteId,
  useMessageCursor,
  useRouteParam,
} from "./navigation";
import { Notice } from "./Notice";
import { PaneColumns } from "./PaneColumns";

/** Which pane a narrow screen shows; wide screens show both. */
type View = "list" | "chat";

/** The side-by-side layout starts at the `lg` breakpoint in tokens.css. */
const WIDE = "(min-width: 64rem)";

function subscribeWide(onChange: () => void): () => void {
  if (!("matchMedia" in window)) {
    return () => undefined;
  }
  const list = window.matchMedia(WIDE);
  list.addEventListener("change", onChange);
  return () => {
    list.removeEventListener("change", onChange);
  };
}

/** Whether the panes show side by side; without matchMedia, assume a desktop. */
function useWide(): boolean {
  return useSyncExternalStore(
    subscribeWide,
    () => ("matchMedia" in window ? window.matchMedia(WIDE).matches : true),
    () => true,
  );
}

/**
 * The chat pane with neither a chat nor a new one to show. Until the engine
 * answers, the connection strip already says it is connecting, and until its
 * tree loads nothing of it is known, so the pane stays empty. Without a bot
 * it offers one.
 */
function EmptyConversation({
  engine,
  loaded,
  onCreateBot,
}: {
  readonly engine: Engine;
  /** The engine's tree, and with it its bots, are known. */
  readonly loaded: boolean;
  readonly onCreateBot: (name: string) => void;
}) {
  if (!loaded || engine.status !== "online" || engine.bots.length > 0) {
    return null;
  }
  return (
    <section
      aria-labelledby="empty-heading"
      className="flex flex-1 flex-col items-center justify-center gap-3 p-8"
    >
      <h2 id="empty-heading" className="text-lg font-semibold text-foreground">
        No bots yet
      </h2>
      <p className="text-center text-sm text-muted-foreground">
        Create a bot to start a conversation.
      </p>
      <CreateBotDialog
        onCreate={onCreateBot}
        disabled={false}
        triggerLabel="Create a bot"
      />
    </section>
  );
}

/**
 * The chat pane for a link to a message whose chat cannot be shown. No other
 * chat stands in for it, which would pass for the one linked.
 */
function MissingMessage() {
  return (
    <section
      aria-labelledby="missing-message-heading"
      className="flex flex-1 flex-col items-center justify-center gap-3 p-8"
    >
      <h2
        id="missing-message-heading"
        className="text-lg font-semibold text-foreground"
      >
        Message unavailable
      </h2>
      <p className="text-center text-sm text-muted-foreground">
        The chat this link points to was deleted or archived.
      </p>
    </section>
  );
}

/** What the rail lists while the engine's tree is still loading. */
const NO_TREE: ChatTree = { chats: [], folders: [] };

/**
 * The tree the workspace shows, or null while it loads. An engine that
 * edits a tree loads it after `Ready`; until then nothing is shown, not even
 * a primary chat, which may be archived. Only older fixtures, without
 * `changeTree`, have no tree, and the bots' primary chats stand in for it.
 */
function shownTree(
  tree: ChatTree | undefined,
  editable: boolean,
  bots: readonly Bot[],
): ChatTree | null {
  if (tree !== undefined) {
    return tree;
  }
  return editable ? null : primaryTree(bots);
}

/** A chat with the bot that answers for it: the direct owner or group lead. */
export interface ActiveRoom {
  readonly room: ChatRoom;
  readonly bot: Bot;
}

/**
 * The chat shown from `tree` (see `shownTree`): never one archived or under
 * an archived folder, nor one whose bot is unknown, nor, where a new chat can
 * be started (`editable`), a bot's own chat nobody used yet. The selected
 * chat while it is among them, else the one with the latest activity; null
 * while the tree loads or when there is none.
 */
function pickRoom(
  tree: ChatTree | null,
  editable: boolean,
  bots: readonly Bot[],
  selectedId: number | null,
): ActiveRoom | null {
  if (tree === null) {
    return null;
  }
  const { hiddenChat } = archiveIndex(tree.folders);
  const byId = new Map(bots.map((bot) => [bot.id, bot]));
  let best: ActiveRoom | null = null;
  for (const chat of tree.chats) {
    const bot = byId.get(chat.botId);
    if (
      bot === undefined ||
      hiddenChat(chat) ||
      (editable && isUnusedPrimary(chat, bots))
    ) {
      continue;
    }
    if (chat.id === selectedId) {
      return { room: chat, bot };
    }
    if (best === null || chat.activity > best.room.activity) {
      best = { room: chat, bot };
    }
  }
  return best;
}

/**
 * The bot used last, which a new chat is to unless changed: the one of the
 * chat shown, else of the latest activity anywhere, closed chats included,
 * else the first.
 */
function lastBot(
  active: ActiveRoom | null,
  tree: ChatTree | null,
  bots: readonly Bot[],
): Bot | undefined {
  if (active !== null) {
    return active.bot;
  }
  let last = bots[0];
  let activity = 0;
  for (const chat of tree?.chats ?? []) {
    const bot =
      chat.activity > activity
        ? bots.find((entry) => entry.id === chat.botId)
        : undefined;
    if (bot !== undefined) {
      last = bot;
      activity = chat.activity;
    }
  }
  return last;
}

/** What the workspace shows of the engine's chats for the address. */
export interface OpenChat {
  /** The tree shown, or null while it loads; see `shownTree`. */
  readonly tree: ChatTree | null;
  /** The chat shown, with the bot whose settings go with it. */
  readonly active: ActiveRoom | null;
}

/**
 * The chat the address opens, or the one that stands in for it; see
 * `pickRoom`. The list and the new chat keep the chat shown before them, and
 * so its row, its bot, and its place whatever happens in other chats. That
 * memory is this device key's only.
 */
export function useOpenChat(
  engine: Pick<Engine, "key" | "bots" | "tree" | "changeTree">,
): OpenChat {
  const { key, bots } = engine;
  const editable = engine.changeTree !== undefined;
  const route = useRouteParam("chat");
  const [last, setLast] = useState<{
    readonly key: string;
    readonly id: number | null;
  }>({ key, id: null });
  const selectedId =
    parseRouteId(route) ??
    (route === null || last.key !== key ? null : last.id);
  const tree = useMemo(
    () => shownTree(engine.tree, editable, bots),
    [engine.tree, editable, bots],
  );
  const active = useMemo(
    () => pickRoom(tree, editable, bots, selectedId),
    [tree, editable, bots, selectedId],
  );
  const id = active?.room.id ?? selectedId;
  if (last.key !== key || last.id !== id) {
    setLast({ key, id });
  }
  return { tree, active };
}

/**
 * The `chat` of the address once the tree is loaded: `route` while it can be
 * shown, else what shows instead. That is the list on a narrow screen; a
 * wide one always shows a chat, or the new chat when there is none.
 */
function pageFor(
  route: string | null,
  active: ActiveRoom | null,
  canStart: boolean,
  wide: boolean,
): string | null {
  const id = active === null ? null : String(active.room.id);
  if (route === "new" ? canStart : route !== null && route === id) {
    return route;
  }
  if (!wide) {
    return "list";
  }
  return id ?? (canStart ? "new" : null);
}

/** An engine error, across the whole workspace until it clears. */
function Problem({
  tone,
  children,
}: {
  readonly tone: "warning" | "destructive";
  readonly children: ReactNode;
}) {
  return (
    <p
      role={tone === "warning" ? "status" : "alert"}
      className={cn(
        "shrink-0 px-5 py-2 text-center text-sm text-foreground",
        tone === "warning" ? "bg-warning/10" : "bg-destructive/10",
      )}
    >
      {children}
    </p>
  );
}

/**
 * The paired app: a rail (brand, pending decisions, the chat explorer, and
 * the app controls at its foot) and the open chat side by side on wide
 * screens, told apart by tone, under a strip shown only while connecting or
 * reconnecting. A group chat's bot is its lead. On wide screens the rail can
 * be resized (see `PaneColumns`).
 * A narrow screen shows one at a time like a messenger, the rail being the
 * list. Both stay mounted in the same grid cell, hidden, so the conversation
 * keeps its scroll position; each chat's unsent draft is kept on this page
 * for the paired engine. The chat header's Browser and Screen are mounted
 * only while that chat shows, so no live view runs out of sight or outlives
 * its chat.
 * New chat takes the chat's place, and stands there by itself while there is
 * no chat to show; the chat it creates opens unless the user went elsewhere
 * meanwhile. A bot created here opens it too, to that bot alone.
 * The address says which chat, new chat, or list shows, so a copied link
 * opens the same (see `pageFor`). Until the tree loads it is left as it is,
 * as is a link to a message whose chat cannot be shown, which says so.
 * Until any AI account is signed in, a hint points to the chat's Connect AI
 * card.
 */
export function Workspace({
  engine,
  offer,
  ai,
  chat,
  prompt,
  controls,
}: {
  readonly engine: Engine;
  readonly offer: PairingOffer;
  readonly ai: AiView;
  /** From `useOpenChat` for `engine`. */
  readonly chat: OpenChat;
  /** A further pending decision for the rail, such as the usage report question. */
  readonly prompt: ReactNode;
  /** The app-wide actions at the foot of the rail. */
  readonly controls: ReactNode;
}) {
  // The chat just created from here, which opens ready to write in.
  const [created, setCreated] = useState<number | null>(null);
  // How often the new chat was asked for, each time putting the focus in its
  // field.
  const [asked, setAsked] = useState(0);
  // The chat created here whose first message the engine did not take.
  const [unsent, setUnsent] = useState<number | null>(null);
  // Unsent text and the latest messages per chat session, for this engine
  // only.
  const [drafts, setDrafts] = useState(() => ({
    key: engine.key,
    texts: new Map<bigint, string>(),
    histories: new ChatHistories(),
  }));
  if (drafts.key !== engine.key) {
    setDrafts({
      key: engine.key,
      texts: new Map(),
      histories: new ChatHistories(),
    });
  }
  // Hidden for this page only; it returns until an AI is connected.
  const [hintDismissed, setHintDismissed] = useState(false);
  const wide = useWide();
  const rosterId = useId();
  const rail = useRef<HTMLDivElement>(null);
  const selectedRow = useRef<HTMLButtonElement>(null);
  const chatPane = useRef<HTMLElement>(null);
  const chatBack = useRef<HTMLButtonElement>(null);
  // The view shown last, once the address settled on one.
  const viewed = useRef<View | null>(null);
  const { status, bots } = engine;
  const { tree, active } = chat;
  const bot = active?.bot ?? null;
  const roomId = active?.room.id ?? null;
  // The chat runs on its own session, with its bot's name and settings.
  const chatBot = useMemo(
    () =>
      bot === null || roomId === null
        ? null
        : { ...bot, sessionId: BigInt(roomId) },
    [bot, roomId],
  );
  // For this chat on this device and event log only.
  const shots = useStepShots(
    [engine.deviceId, engine.log ?? 0, roomId ?? 0].join(":"),
  );
  const hint = !hintDismissed && ai.state !== null && !hasSignedIn(ai.state);
  // Outlives each chat: a model picked for one stays while others are open.
  const models = useChatModels(engine.key, ai.state);
  // Whether the new chat is the page open, for its request's end.
  const drafting = useRef(false);
  const newChat = useNewChat({
    engine,
    drafts: drafts.texts,
    models,
    onCreated: (id, sent) => {
      if (!sent) {
        setUnsent(id);
      }
      // The engine's tree holds it by now, unless it is already gone again.
      if (drafting.current) {
        navigate("chat", String(id), "replace");
        setCreated(id);
      }
    },
  });
  const last = lastBot(active, tree, bots);
  const canStart =
    engine.changeTree !== undefined && tree !== null && last !== undefined;
  const route = useRouteParam("chat");
  // The chat of the message the address names, if it names one.
  const routeId = parseRouteId(route);
  const cursor = useMessageCursor(BigInt(routeId ?? 0));
  const linked = cursor === null ? null : routeId;
  // That chat once it showed: when it goes while open, another takes its
  // place as for any chat, and only a link opened later is unavailable.
  const [visited, setVisited] = useState<number | null>(null);
  const reached = linked === roomId || linked === visited ? linked : null;
  if (visited !== reached) {
    setVisited(reached);
  }
  const missing = tree !== null && linked !== reached;
  const page =
    tree === null || missing ? route : pageFor(route, active, canStart, wide);
  if (created !== null && page !== String(created)) {
    setCreated(null);
  }
  // Without a chat to show, the new chat also waits behind the list.
  const fresh = canStart && !missing && (page === "new" || active === null);
  if (fresh && newChat.to === null && !newChat.sending) {
    // Opened by a link or by itself: it stays to this bot, whichever is
    // used elsewhere meanwhile.
    newChat.begin(last.id);
  }
  const to = fresh ? (present(newChat.to, bots) ?? [last.id]) : null;
  const lead = bots.find((entry) => entry.id === to?.[0]);
  const composing = to !== null && lead !== undefined;
  const shown: View =
    page === "new" || parseRouteId(page) !== null ? "chat" : "list";
  // A lost connection is already shown by the strip; other errors still show.
  const problem = engine.error === MESSAGES.unreachable ? null : engine.error;

  useEffect(() => {
    drafting.current = page === "new";
  }, [page]);

  // What stands in for the address takes its place there, and so stays. With
  // the commit, so it never replaces a page the user opened after it.
  useLayoutEffect(() => {
    if (page !== route) {
      navigate("chat", page, "replace");
    }
  }, [page, route]);

  // Focus follows a change of the view, never the first one. Wide screens
  // show both, so there it stays put.
  useEffect(() => {
    if (page !== route) {
      return;
    }
    const before = viewed.current;
    viewed.current = shown;
    if (wide || before === null || before === shown) {
      return;
    }
    if (shown === "list") {
      (selectedRow.current ?? rail.current)?.focus();
    } else if (chatPane.current?.contains(document.activeElement) !== true) {
      // A new chat already has the focus in its message field.
      chatBack.current?.focus();
    }
  }, [page, route, shown, wide]);

  const showNew = () => {
    setAsked((count) => count + 1);
    navigate("chat", "new");
  };
  const startNew = () => {
    if (!composing && last !== undefined) {
      newChat.begin(last.id);
    }
    showNew();
  };
  // A message on its way keeps the draft, and who it is to, until it is sent.
  const newBot = useCreateBot(engine, canStart && !newChat.sending, (id) => {
    newChat.choose([id]);
    showNew();
  });
  const openChat = (id: number) => {
    newBot.forget();
    navigate("chat", String(id));
  };
  const back = (
    <Button
      ref={chatBack}
      variant="ghost"
      size="icon"
      aria-label="Back to chats"
      onClick={() => {
        navigate("chat", "list");
      }}
      className="
        -ml-2 shrink-0 rounded-full
        lg:hidden
      "
    >
      <ChevronLeft aria-hidden="true" className="size-5" />
    </Button>
  );

  return (
    <div className="relative flex min-h-0 flex-1 flex-col">
      <ConnectionStatus status={status} />
      {problem === null ? null : (
        <Problem tone={status === "offline" ? "warning" : "destructive"}>
          {problem}
        </Problem>
      )}
      <PaneColumns wide={wide} rosterId={rosterId}>
        <div
          ref={rail}
          id={rosterId}
          // Takes the focus when it shows again without an open chat's row.
          tabIndex={-1}
          className={cn(
            `
              col-start-1 row-start-1 flex min-h-0 min-w-0 flex-col bg-sidebar
              focus-visible:outline-none
              lg:visible
            `,
            shown !== "list" && "invisible",
          )}
        >
          {/* The brand and search stay at the top; the rest scrolls as one
              column, so nothing is cut off on a short screen. The list keeps
              its full height and the open questions follow it, at the bottom
              when the list is short. */}
          <Roster
            engine={engine}
            tree={tree ?? NO_TREE}
            selectedId={composing || missing ? null : roomId}
            selectedRef={selectedRow}
            onSelect={openChat}
            onNewChat={startNew}
            onCreateBot={newBot.create}
            above={
              offer.needsConsent ? (
                <div className="px-3 pb-2">
                  <Notice
                    label="Pairing link"
                    lead="This page came with a pairing link."
                    actions={
                      <>
                        <Button
                          variant="secondary"
                          size="sm"
                          onClick={offer.dismiss}
                        >
                          Ignore
                        </Button>
                        <Button size="sm" onClick={offer.accept}>
                          Pair again
                        </Button>
                      </>
                    }
                  >
                    This browser is already paired. Pairing again replaces its
                    device key.
                  </Notice>
                </div>
              ) : null
            }
            below={
              <div
                className="
                  flex shrink-0 flex-col gap-2 px-3 py-2
                  empty:hidden
                "
              >
                {hint ? (
                  <Notice
                    label="Getting started"
                    lead="Bots can't answer until you connect an AI."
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
                        {(roomId === null && !composing) ||
                        shown === "chat" ? null : (
                          <Button
                            size="sm"
                            className="lg:hidden"
                            onClick={() => {
                              if (composing || roomId === null) {
                                startNew();
                              } else {
                                openChat(roomId);
                              }
                            }}
                          >
                            Show Connect AI
                          </Button>
                        )}
                      </>
                    }
                  >
                    Sign in with Claude or ChatGPT from Connect AI in a chat.
                  </Notice>
                ) : null}
                {prompt}
              </div>
            }
          />
          <div className="shrink-0 px-3 pt-2 safe-bottom">{controls}</div>
        </div>
        <main
          ref={chatPane}
          className={cn(
            `
              col-start-1 row-start-1 flex min-h-0 min-w-0 flex-col
              bg-background
              lg:visible lg:col-start-2
            `,
            shown !== "chat" && "invisible",
          )}
        >
          {composing ? (
            <NewChat
              key={asked}
              engine={engine}
              draft={newChat}
              to={to}
              lead={lead}
              drafts={drafts.texts}
              ai={ai}
              models={models}
              navigation={back}
              autoFocus={asked > 0}
            />
          ) : missing || active === null || chatBot === null ? (
            <>
              {/* A link to a chat opened on a phone, still loading or to a
                  message whose chat is gone. */}
              {wide || shown === "list" ? null : (
                <div
                  className="
                    flex min-h-12 shrink-0 items-center px-3 py-1
                    sm:px-6
                  "
                >
                  {back}
                </div>
              )}
              {missing ? (
                <MissingMessage />
              ) : (
                <EmptyConversation
                  engine={engine}
                  loaded={tree !== null}
                  onCreateBot={newBot.create}
                />
              )}
            </>
          ) : (
            <Conversation
              key={active.room.id}
              engine={engine}
              room={active.room}
              bot={chatBot}
              drafts={drafts.texts}
              histories={drafts.histories}
              ai={ai}
              models={models}
              compose={created === active.room.id}
              unsent={
                unsent === active.room.id && drafts.texts.has(chatBot.sessionId)
              }
              shots={shots}
              navigation={back}
              // Unmounted while a narrow screen shows the list instead, so
              // no hidden chat shows a screen; keyed with the chat.
              actions={
                wide || shown === "chat" ? (
                  <ScreenPanel
                    engine={engine}
                    sessionId={chatBot.sessionId}
                    bot={active.bot}
                    members={active.room.members}
                    shots={shots}
                  />
                ) : null
              }
            />
          )}
        </main>
      </PaneColumns>
    </div>
  );
}
