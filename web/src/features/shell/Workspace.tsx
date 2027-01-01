import { ChevronLeft, MessageCircle, Plus, X } from "lucide-react";
import {
  startTransition,
  useEffect,
  useEffectEvent,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { createPortal, flushSync } from "react-dom";
import type { AiView } from "../ai/ChatAi";
import { pickFor, useChatModels } from "../ai/ChatAiModel";
import {
  primaryTree,
  type Bot,
  type ChatRoom,
  type ChatTree,
  type Engine,
  type PendingSend,
} from "../connection";
import { MESSAGES } from "../connection/client";
import { AskingContext } from "../chat/asking/cards";
import { useAsking } from "../chat/asking/useAsking";
import { attachmentsOf } from "../chat/attachments";
import { ChannelApprovals } from "../chat/ChannelApprovals";
import { ChatHeader } from "../chat/ChatHeader";
import { Conversation } from "../chat/Conversation";
import { answering, ChatGuests } from "../chat/guests";
import { ChatHistories } from "../chat/histories";
import { useLocalAction } from "../chat/manageLocal";
import { ChatLinksContext, useChatLinksOf } from "../chat/chatLinks";
import { draftAddresses, participantsOf, shownMentions } from "../chat/mention";
import { NewChat } from "../chat/NewChat";
import {
  leadFirst,
  present,
  sameRecipients,
  type Recipients,
} from "../chat/recipients";
import { reveal } from "../chat/text";
import { buildTimeline } from "../chat/timeline";
import { botLabels } from "../labels";
import { NEW_SESSION, useNewChat } from "../chat/useNewChat";
import { CreateBotPage } from "../bots/CreateBotPage";
import { useCreateBot } from "../bots/useCreateBot";
import { JobsProvider } from "../jobs/JobsProvider";
import type { Item } from "../inbox/api";
import { CriticalCard } from "../inbox/CriticalCard";
import { chosenItem } from "../inbox/chosen";
import {
  ALL_ACTIVITY,
  Inbox,
  InboxButton,
  NothingChosen,
} from "../inbox/Inbox";
import { ChatNotifications } from "../inbox/preferences";
import { useInbox } from "../inbox/useInbox";
import type { PairingOffer } from "../pairing/usePairingOffer";
import { pendingForBot } from "../people/Inbox";
import { PeoplePane, PrivateRequests, usePeople } from "../people/People";
import type { SharedThread } from "../people/threads";
import { isDirectReview, type PeopleApi } from "../people/types";
import { BotProfile } from "../profile/BotProfile";
import { archiveIndex, chatTitle, isUnusedPrimary } from "../roster/explorer";
import { Roster, type Relisted } from "../roster/Roster";
import { chatPageLabel } from "../roster/WorkspaceHistory";
import { useLeftViews } from "../screen/leftViews";
import { raiseScreen } from "../screen/raise";
import { BROWSER, openTo, SCREEN } from "../screen/scopes";
import { ScreenPanel } from "../screen/ScreenPanel";
import { ArchivedBar } from "../chat/ArchivedBar";
import { useRestoring } from "../chat/restoring";
import { ClosedChats } from "../settings/ArchivePage";
import { openArchive } from "../settings/archivePlace";
import { canAdminister, settingsPageTitle } from "../settings/SettingsDialog";
import { WorkProvider } from "../work/WorkProvider";
import { t, useLocale, useT, type Locale } from "../../i18n";
import { inIosApp } from "../../ios";
import { inMacApp } from "../../nativeNotifications";
import { canChangeServer } from "../../server";
import {
  Button,
  cn,
  DialogExit,
  driftBeneath,
  focusQuietly,
  Hold,
  paneSlide,
  useEdgeBack,
  useHeld,
  usePaneSlide,
  useParked,
  usePhoneLayout,
  useBackspaceToWrite,
  useWorkspaceShortcut,
  type PaneSlide,
} from "../../ui";
import { ConnectionStatus } from "./ConnectionStatus";
import {
  MobileNavigation,
  NavigationButton,
  SettingsPane,
} from "./MobileNavigation";
import {
  ChatDetailsContext,
  currentRoute,
  leaveNewBot,
  messagePage,
  navigate,
  newChatPage,
  parseRouteId,
  ProfileContext,
  useChatDetailsHistory,
  useInboxNavigation,
  useMessageCursor,
  useNewChatRecipients,
  usePageShown,
  useProfileNavigation,
  useRouteParam,
  useViewerRoute,
  viewerPage,
} from "./navigation";
import { Notice } from "./Notice";
import { OfflineServer, useOfflineServer } from "./OfflineServer";
import { PaneColumns } from "./PaneColumns";
import { unsentOf, UnsentTexts } from "./unsent";
import { useWide } from "./useWide";

/** Report the portal's actual visibility after render, never a raw route. */
function SettingsPresence({
  open,
  onOpenChange,
  children,
}: {
  readonly open: boolean;
  readonly onOpenChange: (open: boolean) => void;
  readonly children: ReactNode;
}) {
  useLayoutEffect(() => {
    onOpenChange(open);
  }, [open, onOpenChange]);
  useLayoutEffect(
    () => () => {
      onOpenChange(false);
    },
    [onOpenChange],
  );
  return children;
}

/** Which pane a narrow screen shows; wide screens show both. */
type View = "list" | "chat";
type Surface = View | "inbox" | "friends" | "settings";

function surfaceOf(
  page: string | null,
  settingsTab: boolean,
  shown: View,
): Surface {
  if (settingsTab) return "settings";
  if (page === "inbox") return "inbox";
  if (page === "people") return "friends";
  return shown;
}

/** How the open page came in. */
interface Arrival {
  readonly page: string | null;
  readonly surface: Surface;
  readonly wide: boolean;
  /** The Inbox stands in the chat list's place, on a wide screen. */
  readonly inboxRail: boolean;
  /** An archived chat, which opens from a list in Settings. */
  readonly archived: boolean;
  /** On a narrow one, into or out of a detail. Tabs are peers. */
  readonly slide: PaneSlide | null;
  /** The Inbox on a wide one, over the chat list from the left or off it. */
  readonly sweep: PaneSlide | null;
}

/** How the page and the Inbox move from `last` to `next`. */
function arrive(
  last: Arrival,
  next: Omit<Arrival, "slide" | "sweep">,
  /** The page is in its place already; see `usePageShown`. */
  pageShown: boolean,
): Arrival {
  const { surface, wide, inboxRail } = next;
  const from = last.surface;
  const still = { ...next, slide: null, sweep: null };
  if (wide !== last.wide) return still;
  if (wide) {
    if (inboxRail === last.inboxRail) return { ...still, sweep: last.sweep };
    return {
      ...still,
      sweep: pageShown ? null : paneSlide(!inboxRail, "left"),
    };
  }
  // Another page in the same pane doesn't stop the pane.
  if (surface === from) return { ...still, slide: last.slide };
  // Settings lies over the other tabs, which stay as they are.
  if (surface === "settings") return still;
  if (from === "settings" && (surface !== "chat" || !next.archived)) {
    return still;
  }
  // The tabs take each other's place at once.
  if (surface !== "chat" && from !== "chat") return still;
  // A contact is no step of the browser's.
  if (pageShown && last.page !== next.page) return still;
  return { ...still, slide: paneSlide(from === "chat") };
}

/**
 * A page in the chat pane, keyed by which it is. On a wide screen it takes the
 * place of another in one frame: fading in would show the empty pane first.
 * There Back and Forward float at its top left. A chat's header (`floating`)
 * stands around them; any other page starts below a row of their own, which
 * also moves the window of the macOS app.
 * Once `gone` it stays as it was, under the page after it and parked.
 */
function PaneContent({
  gone = false,
  floating = false,
  children,
}: {
  readonly gone?: boolean;
  readonly floating?: boolean;
  readonly children: ReactNode;
}) {
  const page = useRef<HTMLDivElement>(null);
  useParked(page, gone);
  return (
    <div
      ref={page}
      aria-hidden={gone || undefined}
      className={cn(
        `
          col-start-1 row-start-1 flex min-h-0 min-w-0 flex-1 flex-col
          max-lg:bg-inherit
          lg:isolate lg:chat-frame-inset lg:overflow-clip lg:rounded-xl
          lg:bg-background
        `,
        gone ? "z-base" : "max-lg:z-sticky",
      )}
    >
      {floating ? null : (
        <div
          data-tauri-drag-region=""
          className="
            h-10 shrink-0
            max-lg:hidden
            pointer-coarse:h-16
          "
        />
      )}
      <Hold still={gone}>{children}</Hold>
    </div>
  );
}

/** After a slide, how long the page before stays, in milliseconds. */
const PAGE_KEPT = 200;

/**
 * The page of the chat pane, with `id` as its key. While the pane slides it
 * keeps the one before underneath: taking a long chat apart takes as long as
 * a few frames, and the slide would have to wait for it.
 */
function PanePages({
  id,
  slides,
  children,
}: {
  readonly id: string;
  readonly slides: boolean;
  readonly children: ReactNode;
}) {
  const [last, setPages] = useState<{
    readonly id: string;
    readonly before: string | null;
  }>({ id, before: null });
  let pages = last;
  if (pages.id !== id) {
    pages = { id, before: slides ? pages.id : null };
    setPages(pages);
  }
  const { before } = pages;
  useEffect(() => {
    if (slides || before === null) return;
    const timer = window.setTimeout(() => {
      startTransition(() => {
        setPages((now) => ({ ...now, before: null }));
      });
    }, PAGE_KEPT);
    return () => {
      window.clearTimeout(timer);
    };
  }, [slides, before]);
  return (
    <>
      {children}
      {before === null ? null : (
        <PaneContent key={before} gone>
          {null}
        </PaneContent>
      )}
    </>
  );
}

/**
 * A chat that opens with a slide mounts right after its first frame: a long
 * one would else hold up the slide the tap asked for. Until then only
 * `navigation` stands in its place. With a mouse it is there at once, for the
 * selection its press may have begun.
 */
function AfterFirstFrame({
  wait,
  navigation,
  backButton,
  children,
}: {
  readonly wait: boolean;
  readonly navigation: ReactNode;
  /** The Back button in `navigation`, also of the chat once it is there. */
  readonly backButton: React.RefObject<HTMLButtonElement | null>;
  readonly children: ReactNode;
}) {
  const [ready, setReady] = useState(
    () => !wait || !document.documentElement.hasAttribute("data-touch-focus"),
  );
  const focused = useRef(false);
  const pressed = useRef(false);
  useEffect(() => {
    if (ready) return;
    let timer = 0;
    const frame = requestAnimationFrame(() => {
      timer = window.setTimeout(() => {
        // In pieces, so that the slide it comes in with keeps its frames.
        startTransition(() => {
          setReady(true);
        });
      });
    });
    return () => {
      cancelAnimationFrame(frame);
      window.clearTimeout(timer);
    };
  }, [ready]);
  // The button is another one now. Keep the focus unless the chat took it.
  useLayoutEffect(() => {
    if (
      ready &&
      focused.current &&
      (document.activeElement === null ||
        document.activeElement === document.body)
    ) {
      backButton.current?.focus({ preventScroll: true });
    }
  }, [ready, backButton]);
  // A press on it that began before goes on. The browser drops its click, as
  // the button it began on is gone.
  useLayoutEffect(() => {
    if (!ready || !pressed.current) return;
    pressed.current = false;
    const lift = ({ type, clientX, clientY }: PointerEvent) => {
      stop();
      const button = backButton.current;
      const over = document.elementFromPoint(clientX, clientY);
      if (type === "pointerup" && button?.contains(over)) button.click();
    };
    const stop = () => {
      window.removeEventListener("pointerup", lift, true);
      window.removeEventListener("pointercancel", lift, true);
    };
    window.addEventListener("pointerup", lift, true);
    window.addEventListener("pointercancel", lift, true);
    return stop;
  }, [ready, backButton]);
  return ready ? (
    children
  ) : (
    <div
      onFocus={() => {
        focused.current = true;
      }}
      onBlur={() => {
        focused.current = false;
      }}
      onPointerDown={(event) => {
        pressed.current =
          backButton.current?.contains(event.target as Node) === true;
      }}
      onPointerUp={() => {
        pressed.current = false;
      }}
      onPointerCancel={() => {
        pressed.current = false;
      }}
      className="relative"
    >
      <ChatHeader navigation={navigation}>{null}</ChatHeader>
    </div>
  );
}

/** A modal hides the app from assistive technology, or makes it inert
 * (expanded screen). Observe the pane's ancestors, not the streaming log. */
function useCovered(pane: React.RefObject<HTMLElement | null>): boolean {
  const [covered, setCovered] = useState(false);
  useLayoutEffect(() => {
    const element = pane.current;
    if (element === null) return;
    const update = () => {
      setCovered(element.closest('[aria-hidden="true"], [inert]') !== null);
    };
    const observer = new MutationObserver(update);
    for (
      let node: HTMLElement | null = element;
      node;
      node = node.parentElement
    ) {
      observer.observe(node, { attributeFilter: ["aria-hidden", "inert"] });
    }
    update();
    return () => {
      observer.disconnect();
    };
  }, [pane]);
  return covered;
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
  readonly onCreateBot: () => void;
}) {
  if (!loaded || engine.status !== "online" || engine.bots.length > 0) {
    return null;
  }
  return (
    <PaneContent>
      <section
        aria-labelledby="empty-heading"
        className="
          flex min-h-0 flex-1 scroll-bottom flex-col items-center
          justify-center-safe gap-3 overflow-y-auto overscroll-contain px-8 pt-8
        "
      >
        <h2
          id="empty-heading"
          className="text-lg font-semibold text-foreground"
        >
          {t("shell.empty.title")}
        </h2>
        <Button
          variant="outline"
          size="sm"
          data-new-bot=""
          onClick={onCreateBot}
        >
          <Plus aria-hidden="true" className="size-4" />
          {t("shell.empty.create")}
        </Button>
      </section>
    </PaneContent>
  );
}

/**
 * The chat pane for a link to what cannot be shown: a message or screen whose
 * chat is gone, or a new chat to bots that are. Nothing else stands in for
 * it, which would pass for the one linked.
 */
function Unavailable({
  title,
  children,
}: {
  readonly title: string;
  /** Why, and where to go on. */
  readonly children: ReactNode;
}) {
  const headingId = useId();
  return (
    <PaneContent>
      <section
        aria-labelledby={headingId}
        className="
          flex min-h-0 flex-1 scroll-bottom flex-col items-center
          justify-center-safe gap-3 overflow-y-auto overscroll-contain px-8 pt-8
        "
      >
        <h2 id={headingId} className="text-lg font-semibold text-foreground">
          {title}
        </h2>
        {children}
      </section>
    </PaneContent>
  );
}

/** Whether the chat `id` is archived, or a folder it is in. */
function isArchived(tree: ChatTree, id: number): boolean {
  const chat = tree.chats.find((entry) => entry.id === id);
  return chat !== undefined && archiveIndex(tree.folders).archivedChat(chat);
}

/** Focuses the search field, with its text selected to type over. */
function focusSearch(field: HTMLInputElement | null) {
  field?.focus();
  field?.select();
}

/** The message field in `pane` that can be written in, if any. */
function writableField(pane: HTMLElement | null): HTMLTextAreaElement | null {
  return (
    pane?.querySelector<HTMLTextAreaElement>(
      "textarea[data-chat-composer]:enabled:not([readonly])",
    ) ?? null
  );
}

/** What the rail lists while the engine's tree is still loading. */
const NONE_SENT: readonly PendingSend[] = [];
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
 * The chat shown from `tree` (see `shownTree`): never one whose bot is
 * unknown. A bot's own unused chat can be opened explicitly, but is never a
 * default; so can a hidden chat and an archived one, or one under an archived
 * folder, unless it is the one `left`. The selected chat while it is among
 * them, else the one with the latest activity; null while the tree loads or
 * when there is none.
 */
function pickRoom(
  tree: ChatTree | null,
  editable: boolean,
  bots: readonly Bot[],
  selectedId: number | null,
  left: number | null = null,
): ActiveRoom | null {
  if (tree === null) {
    return null;
  }
  const { archivedChat } = archiveIndex(tree.folders);
  const byId = new Map(bots.map((bot) => [bot.id, bot]));
  let best: ActiveRoom | null = null;
  for (const chat of tree.chats) {
    const bot = byId.get(chat.botId);
    if (
      bot === undefined ||
      chat.members.some((id) => !byId.has(id)) ||
      ((chat.hidden === true || archivedChat(chat)) &&
        (chat.id !== selectedId || chat.id === left)) ||
      (editable && chat.id !== selectedId && isUnusedPrimary(chat, bots))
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
 * The bot used last, which a new chat is to unless changed or started from a
 * group chat: the one of the chat shown, else of the latest activity
 * anywhere, closed chats included, else the first.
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
  /** The chat shown is archived, or a folder it is in: it is read only. */
  readonly archived: boolean;
  /** A recipient of the selected chat was deleted while it was open. */
  readonly deleted: boolean;
}

/**
 * The chat the address opens, or the one that stands in for it; see
 * `pickRoom`. The list and the new chat keep the chat shown before them, and
 * so its row, its bot, and its place whatever happens in other chats. That
 * memory is this device key's only. A chat that gets hidden or archived while
 * it is open is left; opened again, it shows.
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
    readonly members: Recipients | null;
    /** The chat list has it. */
    readonly listed: boolean;
    /** The chat put away while open, as long as the address names it. */
    readonly left: number | null;
  }>({ key, id: null, members: null, listed: false, left: null });
  const routeId = parseRouteId(route);
  const selectedId =
    routeId ?? (route === null || last.key !== key ? null : last.id);
  const tree = useMemo(
    () => shownTree(engine.tree, editable, bots),
    [engine.tree, editable, bots],
  );
  // A never-valid address still gets the usual default. Losing an open
  // chat must not silently put another conversation under the user's hands.
  const deleted = useMemo(
    () =>
      last.key === key &&
      last.id === selectedId &&
      last.members !== null &&
      present(last.members, bots) !== last.members,
    [key, last, bots, selectedId],
  );
  const { archivedChat } = useMemo(
    () => archiveIndex(tree?.folders ?? []),
    [tree?.folders],
  );
  const selected = tree?.chats.find((chat) => chat.id === selectedId);
  const restoring = useRestoring(key, selected?.id)?.state === "busy";
  const puttingAway =
    last.key === key &&
    last.id === selectedId &&
    last.listed &&
    selected !== undefined &&
    !restoring &&
    (selected.hidden === true || archivedChat(selected));
  const left =
    puttingAway ||
    (last.key === key && last.left !== null && last.left === routeId)
      ? selectedId
      : null;
  const active = useMemo(
    () => (deleted ? null : pickRoom(tree, editable, bots, selectedId, left)),
    [tree, editable, bots, selectedId, left, deleted],
  );
  const id = active?.room.id ?? (left === null ? selectedId : null);
  const archived =
    active !== null &&
    (archivedChat(active.room) ||
      (restoring && active.room.id === selected?.id));
  const listed = active !== null && active.room.hidden !== true && !archived;
  const named = left === routeId ? left : null;
  if (
    last.key !== key ||
    last.id !== id ||
    last.left !== named ||
    (active !== null && (last.members === null || last.listed !== listed))
  ) {
    setLast({
      key,
      id,
      members:
        active === null ? null : leadFirst(active.bot.id, active.room.members),
      listed,
      left: named,
    });
  }
  return { tree, active, archived, deleted };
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
  if (route === "new-bot") return route;
  const id = active === null ? null : String(active.room.id);
  if (route === "new" ? canStart : route !== null && route === id) {
    return route;
  }
  if (!wide) {
    return "list";
  }
  return id ?? (canStart ? "new" : null);
}

/** Names a try to send a message: a failed one sent again may fail anew. */
const tryOf = ({ id, sentAtMs }: PendingSend) =>
  `${String(id)}:${String(sentAtMs)}`;

/**
 * The chat of the latest message that was not sent, while the user has not
 * seen that: its chat, the one in `view`, tells it there. Null without one.
 */
function useUnseenFailure(
  pending: Engine["pending"] = NONE_SENT,
  view: string | null,
) {
  const [seen, setSeen] = useState<readonly string[]>([]);
  const unseen = pending.filter(
    (sent) => sent.state === "failed" && !seen.includes(tryOf(sent)),
  );
  const see = (sent: readonly PendingSend[]) => {
    setSeen((before) => [...before, ...sent.map(tryOf)]);
  };
  const inView = unseen.filter(
    ({ sessionId }) => view === `chat:${String(sessionId)}`,
  );
  if (inView.length > 0) {
    see(inView);
  }
  return {
    chat: unseen.findLast((sent) => !inView.includes(sent))?.sessionId ?? null,
    dismiss: () => {
      see(unseen);
    },
  };
}

/** Says that a message of chat `id` was not sent, naming the chat if known. */
function unsentIn(
  id: bigint,
  tree: ChatTree | null,
  bots: readonly Bot[],
): string {
  const chat = tree?.chats.find((entry) => BigInt(entry.id) === id);
  if (chat === undefined) {
    return t("shell.unsent");
  }
  const bot =
    chat.members.length > 0 ? undefined : botLabels(bots).get(chat.botId);
  return bot === undefined
    ? t("shell.unsent.in", { chat: chat.title })
    : t("shell.unsent.to", { bot, chat: chat.title });
}

/** Dismissing a report here must not clear the error for other consumers. */
function useWorkspaceProblem(
  { key, status, error, errorId = 0, pending, bots }: Engine,
  tree: ChatTree | null,
  view: string | null,
) {
  const unsent = useUnseenFailure(pending, view);
  const warning = status === "offline";
  const server = useOfflineServer(warning && canChangeServer());
  const [dismissed, setDismissed] = useState<{
    key: string;
    error: string;
    errorId: number;
    warning: boolean;
    language: Locale;
  } | null>(null);
  const language = useLocale();
  if (dismissed !== null) {
    const translated = dismissed.language !== language;
    if (
      dismissed.key !== key ||
      error === null ||
      (dismissed.error !== error && !translated) ||
      dismissed.errorId !== errorId ||
      dismissed.warning !== warning
    ) {
      setDismissed(null);
    } else if (translated) {
      // The same report in another language stays dismissed.
      setDismissed({ ...dismissed, error, language });
    }
  }
  // Routine reconnection has its own progress indicator.
  const report =
    dismissed === null && error !== MESSAGES.unreachable ? error : null;
  const message =
    report ?? (unsent.chat === null ? null : unsentIn(unsent.chat, tree, bots));
  return {
    message,
    warning,
    showServer: server.visible,
    dismiss: () => {
      if (report !== null) {
        setDismissed({ key, error: report, errorId, warning, language });
      } else {
        unsent.dismiss();
      }
      if (server.visible) server.dismiss();
    },
  };
}

/** Where a chat that a message refers to opens. */
const openLinkedChat = (id: string) => {
  navigate("workspace", id);
};

/**
 * The paired app: a rail (search, pending decisions, the chat explorer, and
 * the app controls at its foot) and the open chat side by side on wide
 * screens, told apart by tone, under a strip shown only while connecting or
 * reconnecting. A group chat's bot is its lead. On wide screens the rail can
 * be resized (see `PaneColumns`).
 * A narrow screen shows one at a time like a messenger, the rail being the
 * list. Both stay rendered in the same grid cell, the one not in use parked
 * (`useParked`), so that a slide has nothing to prepare and the conversation
 * keeps its scroll position; each chat's unsent draft is kept on this page
 * for the paired engine. The chat header's Browser and Screen are mounted
 * only while that chat shows, so no live view runs out of sight or outlives
 * its chat. On phones only the pane coming in from a detail or list moves;
 * on desktop a chat takes another's place at once. The Inbox alone comes in
 * from the left, over the chat list or the tab before it, and goes back
 * there. In the iOS app a swipe from the left edge moves the chat off the
 * list, like its back button. The shortcut to search the chats shows the
 * list there first.
 * New chat takes the chat's place, and stands there by itself while there is
 * no chat to show; the chat it creates opens unless the user went elsewhere
 * meanwhile. Started from a group chat, it is to all of that chat's bots. A
 * bot created here opens it too, to that bot alone.
 * The Inbox takes the chat list's place in the rail of a wide screen, and
 * keeps it while the chats of its items open beside it, until the user goes
 * back to the list or on to another page. The history entry tells (see
 * `useInboxNavigation`), so Back, Forward, and a reload agree with it. The
 * list only hides meanwhile, with its place and open folders.
 * The address says which chat, new chat, or list shows, so a copied link
 * opens the same (see `pageFor`). It also names who a new chat is to: each
 * choice is an entry of its own, and going Back to another one changes who
 * the draft is to, never its text. A message on its way holds its own there.
 * Until the tree loads the address is left as it is, as is a link to a
 * message or screen whose chat cannot be shown, or a new chat to bots that
 * are all gone, which says so.
 */
export function Workspace({
  engine,
  offer,
  ai,
  chat,
  appBadge,
  prompt,
  controls,
}: {
  readonly engine: Engine;
  readonly offer: PairingOffer;
  readonly ai: AiView;
  /** From `useOpenChat` for `engine`. */
  readonly chat: OpenChat;
  readonly appBadge?: boolean | undefined;
  /** A further pending decision for the rail, such as the usage report question. */
  readonly prompt: ReactNode;
  /**
   * The app-wide actions at the foot of the rail, for the bot of the chat
   * shown, or the lead of the new chat in its place; undefined without one.
   */
  readonly controls: (
    botId: number | undefined,
    people: PeopleApi | null,
    membersNotice: ReactNode,
  ) => ReactNode;
}) {
  // The chat that its own page hid from the list or showed there again.
  const [relisted, setRelisted] = useState<Relisted>();
  // The chat just created from here, which opens ready to write in.
  const [created, setCreated] = useState<number | null>(null);
  // How often the new chat was asked for, each time putting the focus in its
  // field.
  const [asked, setAsked] = useState(0);
  // The chat created here whose first message the engine did not take.
  const [unsent, setUnsent] = useState<number | null>(null);
  // How often a message field got a draft a bot was allowed to put there.
  const [prefills, setPrefills] = useState(0);
  // Unsent text, the latest messages, and the guests seen per chat session,
  // for this engine only.
  const [drafts, setDrafts] = useState(() => ({
    key: engine.key,
    texts: new UnsentTexts(),
    histories: new ChatHistories(),
    guests: new ChatGuests(),
  }));
  if (drafts.key !== engine.key) {
    setDrafts({
      key: engine.key,
      texts: new UnsentTexts(),
      histories: new ChatHistories(),
      guests: new ChatGuests(),
    });
  }
  const leftViews = useLeftViews(engine);
  const wide = useWide();
  const phone = usePhoneLayout();
  const [settingsPane, setSettingsPane] = useState<HTMLDivElement | null>(null);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const rosterId = useId();
  const rail = useRef<HTMLDivElement>(null);
  const selectedRow = useRef<HTMLButtonElement>(null);
  const search = useRef<HTMLInputElement>(null);
  const [navigationBar, setNavigationBar] = useState<HTMLDivElement | null>(
    null,
  );
  const [optionsBar, setOptionsBar] = useState<HTMLDivElement | null>(null);
  // The list was asked for to search it, so its field takes the focus.
  const searching = useRef(false);
  const workspace = useRef<HTMLDivElement>(null);
  const chatPane = useRef<HTMLElement>(null);
  const friendsPane = useRef<HTMLDivElement>(null);
  /** In the rail of a wide screen, a tab of its own on a narrow one. */
  const inboxPane = useRef<HTMLDivElement>(null);
  const tabs = useRef<HTMLDivElement>(null);
  const chatBack = useRef<HTMLButtonElement>(null);
  const composerTarget = useRef<string | null>(null);
  // A root screen and a conversation can occupy the same pane.
  const viewed = useRef<Surface | null>(null);
  const { status, bots } = engine;
  const { tree, active, archived, deleted } = chat;
  const route = useRouteParam("chat");
  const inInbox = route === "inbox";
  const creatingBot = route === "new-bot";
  const botTrigger = useRef<{ chat: string | null; empty: boolean } | null>(
    null,
  );
  // Where setup returned after a submission, until its new bot is listed.
  const botLanding = useRef<string | null | undefined>(undefined);
  const { destination, fromInbox, open, leave } = useInboxNavigation();
  const [inboxView, setInboxView] = useState(ALL_ACTIVITY);
  const inboxList = useRef<HTMLElement>(null);
  const inboxPlace = useRef(0);
  // The chat or shared room that was open last, to go back to from the Inbox;
  // on a narrow screen also the list.
  const lastChat = useRef<string | null>(null);
  const profiles = useProfileNavigation(bots, status === "online");
  const profileBot = profiles.active;
  const settings = useRouteParam("settings");
  const settingsTab = !wide && settingsOpen;
  const covered = useCovered(workspace);
  const details = useChatDetailsHistory();
  const uncovered = !covered && !settingsOpen && profileBot === null;
  const people = usePeople(
    engine,
    route,
    destination,
    uncovered && !details.open,
  );
  const unsentDrafts = useMemo(
    () => unsentOf(drafts.texts, people.drafts),
    [drafts.texts, people.drafts],
  );
  const { rosterThreads, closedThreads } = useMemo(() => {
    const rosterThreads: SharedThread[] = [];
    const closedThreads: SharedThread[] = [];
    for (const thread of people.threads) {
      if (thread.closed) closedThreads.push(thread);
      else rosterThreads.push(thread);
    }
    return { rosterThreads, closedThreads };
  }, [people.threads]);
  const admin = canAdminister(people.api);
  const peoplePane = people.active || people.room !== null;
  const friends = route === "people";
  const contactDetail =
    friends && people.api !== null && people.contactPage !== "home";
  const directReview = people.local !== null && isDirectReview(people.local);
  // An archived chat can already have a replacement while the old URL is
  // still current. Don't cover the replacement or a missing room's notice.
  const hasDetails =
    people.room !== null
      ? people.local !== null &&
        !directReview &&
        people.local.room.status !== "open"
      : active !== null &&
        route === String(active.room.id) &&
        active.room.members.length > 0;
  /** The chat of the page is archived, so it is only to be read. */
  const readOnly = people.room !== null ? people.archived : archived;
  const detailsOpen = hasDetails && details.open;
  const exposed = uncovered && !detailsOpen;
  /** The Inbox stands in the chat list's place. */
  const inboxRail = wide && (inInbox || fromInbox);
  const reviewSource = fromInbox ? "inbox" : "people";
  // The last decision removes the owner's review, not a chat. Leave only
  // a review that actually opened here; a late poll must not take over a
  // different page or dismiss an overlay.
  const reviewedPage = useRef<string | null>(null);
  useLayoutEffect(() => {
    if (!directReview && route !== null && reviewedPage.current === route) {
      if (!exposed) return;
      if (currentRoute().chat === route)
        navigate("chat", reviewSource, "replace");
    }
    reviewedPage.current = directReview ? route : null;
  }, [directReview, exposed, reviewSource, route]);
  const hasFriends =
    people.api?.contacts.some(({ relation }) => relation === "friend") === true;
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
  // Outlives each chat: a model picked for one stays while others are open.
  const models = useChatModels(engine.key, ai.state);
  // One list of open questions, for the chat shown and the chat list.
  const asking = useAsking(engine);
  /** The bots with an open question, by chat. */
  const askingChats = useMemo(() => {
    const asks = new Map<number, Set<number>>();
    for (const { session_id, bot_id } of asking.requests) {
      const chat = Number(session_id);
      asks.set(chat, (asks.get(chat) ?? new Set()).add(Number(bot_id)));
    }
    for (const { session_id, state } of asking.cards) {
      const chat = Number(session_id);
      if (state === "open") asks.set(chat, asks.get(chat) ?? new Set());
    }
    return asks;
  }, [asking.requests, asking.cards]);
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
  // A future first bot must not inherit the previous last bot's draft.
  const empty = tree !== null && bots.length === 0;
  useLayoutEffect(() => {
    if (empty && !newChat.sending && newChat.to !== null) {
      attachmentsOf(drafts.texts).clear(NEW_SESSION);
    }
  }, [empty, drafts, newChat.sending, newChat.to]);
  // A file can still be loading, or have finished after the composer
  // unmounted, before the text map records its draft.
  function hasNewDraft() {
    if (drafts.texts.has(NEW_SESSION)) return true;
    if (newChat.to === null) return false;
    const { reading, images, files } = attachmentsOf(drafts.texts).get(
      NEW_SESSION,
    );
    return reading + images.length + files.length > 0;
  }
  // Who the unsent new chat is to now, for a choice of its model that had to
  // wait; null while there is none or its message is on its way.
  const unsentTo = useRef<Recipients | null>(null);
  useEffect(() => {
    unsentTo.current = newChat.sending ? null : newChat.to;
  }, [newChat.sending, newChat.to]);
  const last = lastBot(active, tree, bots);
  const canStart =
    engine.changeTree !== undefined && tree !== null && last !== undefined;
  const named = useNewChatRecipients();
  // The chat of the message or screen the address names, if it names one with
  // bots: `people` has the others.
  const routeId = people.room === null ? parseRouteId(route) : null;
  const routeSession = BigInt(routeId ?? 0);
  const cursor = useMessageCursor(routeSession);
  const viewer = useViewerRoute(routeSession);
  const decision = destination?.kind === "question";
  const linked =
    cursor === null && viewer === null && !decision && !fromInbox
      ? null
      : routeId;
  // That chat once it showed: when it goes while open, another takes its
  // place as for any chat, and only a link opened later is unavailable.
  const [visited, setVisited] = useState<number | null>(null);
  const reached = linked === roomId || linked === visited ? linked : null;
  if (visited !== reached) {
    setVisited(reached);
  }
  const missing = tree !== null && linked !== reached;
  const leftChat = deleted && (routeId !== null || route === "list");
  const page =
    tree === null || missing || people.active || inInbox
      ? route
      : wide && people.room !== null
        ? `shared/${people.room}`
        : leftChat
          ? "list"
          : pageFor(route, active, canStart || hasFriends, wide);
  if (created !== null && page !== String(created)) {
    setCreated(null);
  }
  // Without a chat to show, the new chat also waits behind the list.
  const fresh =
    canStart &&
    !leftChat &&
    !missing &&
    !peoplePane &&
    !inInbox &&
    !creatingBot &&
    (page === "new" || active === null);
  // A message on its way keeps who it is to, whatever page is opened then.
  const fixed = newChat.sending ? newChat.to : named;
  const requested = fixed ?? newChat.to;
  const left = present(requested, bots);
  // A partial link can still open the remaining bots, but never silently
  // change the recipients of an unsent message, even behind another chat.
  const nobody =
    fresh &&
    ((fixed !== null && left === null) ||
      (left !== requested && (newChat.sending || hasNewDraft())));
  const to = fresh && !nobody ? (left ?? [last.id]) : null;
  if (to !== null && !newChat.sending && !sameRecipients(to, newChat.to)) {
    // As the address says. Opened without a name, it stays to this bot,
    // whichever is used elsewhere meanwhile.
    newChat.choose(to);
  }
  const lead = bots.find((entry) => entry.id === to?.[0]);
  const composing =
    (to !== null && lead !== undefined) ||
    (page === "new" && hasFriends && last === undefined);
  const shown: View =
    inInbox ||
    people.active ||
    creatingBot ||
    page === "new" ||
    parseRouteId(page) !== null
      ? "chat"
      : "list";
  const focusView = surfaceOf(route, settingsTab, shown);
  const chatPaneRoot = inInbox || (friends && !contactDetail);
  const rootActive = !wide && chatPaneRoot;
  const inboxActive = rootActive && inInbox;
  const friendsActive = rootActive && !inInbox;
  const bar =
    !wide &&
    (settingsTab
      ? !phone || settings === "list"
      : shown === "list" || chatPaneRoot);
  // Tabs are destinations, not details that a finger can pull away. Android
  // also reads this before system Back, to leave the app rather than walk
  // through the tab history. A covered tab is not the active destination.
  const tabRoot = bar && !covered && profileBot === null && !detailsOpen;
  useLayoutEffect(() => {
    const root = document.documentElement;
    root.toggleAttribute("data-croffle-tab-root", tabRoot);
    return () => {
      root.removeAttribute("data-croffle-tab-root");
    };
  }, [tabRoot]);
  const pageShown = usePageShown();
  // A contact detail shares the Friends URL and search, but is a push,
  // not another tab. The heading in Contacts takes its own focus.
  const surface = focusView === "friends" && contactDetail ? "chat" : focusView;
  const [settledArrival, setArrival] = useState<Arrival>({
    page,
    surface,
    wide,
    inboxRail,
    archived: readOnly,
    slide: null,
    sweep: null,
  });
  // Decided before anything below that holds on to the page before it.
  let arrival = settledArrival;
  if (
    arrival.page !== page ||
    arrival.wide !== wide ||
    arrival.surface !== surface ||
    arrival.inboxRail !== inboxRail
  ) {
    arrival = arrive(
      arrival,
      { page, surface, wide, inboxRail, archived: readOnly },
      pageShown,
    );
    setArrival(arrival);
  }
  const entering = arrival.slide?.leaves === false;
  const leaving = arrival.slide?.leaves === true;
  const sliding = arrival.slide !== null;
  const sweeping = arrival.sweep !== null;
  /** The Inbox is closed, but still to be seen on its way out. */
  const inboxLeaving = arrival.sweep?.leaves === true;
  const activePane = inboxActive
    ? inboxPane
    : friendsActive
      ? friendsPane
      : chatPane;
  useLayoutEffect(() => {
    if (!inInbox || wide) return;
    const pane = activePane.current;
    // A retained row (or the pane on Forward) can still have focus when
    // the linked message checks whether it may take it in its layout effect.
    return () => {
      const focused = document.activeElement;
      if (focused instanceof HTMLElement && pane?.contains(focused)) {
        focused.blur();
      }
    };
  }, [activePane, inInbox, wide]);
  // The heading of Friends takes the focus only as the list mounts, which it
  // did before the contact over it.
  const contactOpen = useRef(false);
  useLayoutEffect(() => {
    const before = contactOpen.current;
    contactOpen.current = !wide && contactDetail;
    if (before && !wide && friends && !contactDetail) {
      friendsPane.current?.querySelector("h2")?.focus({ preventScroll: true });
    }
  }, [wide, friends, contactDetail]);
  // Behind the list of a narrow screen the chat stays mounted, only hidden.
  const chatVisible = !settingsOpen && (wide || shown === "chat");
  const chatOpen = chatVisible && !rootActive;
  // The chat in the pane, unless something else stands in its place.
  const selectedId =
    composing || missing || nobody || peoplePane || inInbox || creatingBot
      ? null
      : roomId;
  // Under Friends and the Inbox the chat stays as it was behind the list, so
  // that neither they nor the list wait for it to go or to come back.
  const [keptId, setKeptId] = useState<number | null>(null);
  const paneId = rootActive ? keptId : selectedId;
  if (keptId !== paneId) setKeptId(paneId);
  const chatKept = paneId !== null && paneId === roomId;
  // The chat behind a list or overlay stays mounted but doesn't name the tab.
  const t = useT();
  const overlayTitle = useMemo(() => {
    if (profileBot !== null)
      return t("shell.title.profile", { name: profileBot.name });
    if (detailsOpen) return t("shell.title.details");
    return !settingsOpen || settings === null
      ? null
      : settingsPageTitle(settings, bots, admin, t);
  }, [admin, profileBot, settings, settingsOpen, bots, detailsOpen, t]);
  const pageTitle =
    overlayTitle ??
    (!chatVisible
      ? t("shell.title.chats")
      : directReview
        ? t("shell.title.requests")
        : selectedId !== null && active !== null
          ? chatTitle(
              active.room,
              new Map([[active.room.botId, active.bot.name]]),
            )
          : chatPageLabel(page, people.threads));
  const documentTitle = t("shell.title", { page: pageTitle });
  useLayoutEffect(() => {
    document.title = documentTitle;
  }, [documentTitle]);
  useLayoutEffect(
    () => () => {
      document.title = "Croffle";
    },
    [],
  );

  const reading = chatVisible && exposed;
  /** The open room among the chats, where its posts are in the log. */
  const openRoom = people.chat?.id;
  const view = !reading
    ? null
    : people.local !== null && people.local.room.status !== "open"
      ? `room:${people.local.room.id}`
      : selectedId !== null
        ? `chat:${String(selectedId)}`
        : null;
  const reviewingBot =
    reading && selectedId !== null && active?.room.members.length === 0
      ? active.bot.id
      : null;
  const reviewingRoom = reading && people.inbox ? people.local : null;
  const requests = useMemo(() => {
    const data = people.data;
    if (
      !data?.pending.length ||
      (reviewingBot === null && reviewingRoom === null)
    )
      return [];
    return data.pending
      .filter((item) =>
        reviewingRoom !== null
          ? pendingForBot(reviewingRoom, item)
          : data.rooms.some((local) =>
              pendingForBot(local, item, reviewingBot ?? undefined),
            ),
      )
      .map(({ room, request }) => `${room}:${request}`);
  }, [people.data, reviewingBot, reviewingRoom]);
  const inbox = useInbox(
    engine,
    view,
    requests,
    uncovered && (inboxRail || (reading && inInbox)),
  );
  const [revisit, setRevisit] = useState(0);
  const problem = useWorkspaceProblem(engine, tree, view);
  const banner = useRef<HTMLDivElement>(null);

  // Leave the normal tab order intact. A report can also arrive while a
  // covered control already has focus; uncover it on the next key then.
  function uncover(event: React.SyntheticEvent<HTMLDivElement>) {
    if (settingsOpen) return;
    const strip = banner.current;
    const target = event.target;
    if (
      !strip ||
      !(target instanceof HTMLElement) ||
      target.tabIndex < 0 ||
      strip.contains(target) ||
      !event.currentTarget.contains(target)
    )
      return;
    if (
      target === search.current ||
      target.getBoundingClientRect().top < strip.getBoundingClientRect().bottom
    ) {
      problem.dismiss();
    }
  }

  useEffect(() => {
    drafting.current = page === "new";
  }, [page]);

  // What stands in for the address takes its place there, and so stays. With
  // the commit, so it never replaces a page the user opened after it. A chat
  // that shows keeps the message or screen its address names.
  const here = named === null ? route : newChatPage(named);
  let settled = page === route ? here : page;
  if (page === "new" && to !== null) {
    settled = newChatPage(to);
  } else if (page === "new" && empty) {
    settled = "new";
  }
  useLayoutEffect(() => {
    if (settled !== here) {
      // The first bot can turn an empty workspace into a draft before the
      // create response arrives. This isn't the user opening another page.
      if (
        botLanding.current !== undefined &&
        botLanding.current === currentRoute().chat
      ) {
        botLanding.current = settled;
      }
      navigate("chat", settled, "replace");
    }
  }, [settled, here]);

  // Consume a mouse selection on the next navigation, even if the chat
  // disappeared or has no writable field. A Settings exit first unparks it.
  useLayoutEffect(() => {
    if (settingsOpen) return;
    const target = composerTarget.current;
    composerTarget.current = null;
    if (target === null || target !== route || target !== page) return;
    const field = writableField(chatPane.current);
    if (field) {
      const end = field.value.length;
      field.setSelectionRange(end, end);
      field.focus({ preventScroll: true });
    }
  }, [page, route, settingsOpen]);

  // Otherwise focus follows a change of the narrow view, never the first one.
  useEffect(() => {
    if (page !== route) {
      return;
    }
    const before = viewed.current;
    viewed.current = focusView;
    if (
      wide ||
      focusView === "settings" ||
      (before === "settings" && !searching.current) ||
      before === null ||
      before === focusView
    ) {
      return;
    }
    if (shown === "list") {
      if (searching.current) {
        focusSearch(search.current);
      } else {
        focusQuietly(selectedRow.current ?? rail.current);
      }
      searching.current = false;
    } else if (activePane.current?.contains(document.activeElement) !== true) {
      // Don't dismiss a report by automatically focusing Back underneath it.
      // Nor the Back of a chat on its way out.
      const button =
        banner.current === null && !rootActive ? chatBack.current : null;
      focusQuietly(button ?? activePane.current);
    }
  }, [activePane, page, route, shown, focusView, wide, rootActive]);

  // On a wide screen the chat list and the Inbox take each other's place in
  // the rail, and the focus with it, unless that is in the pane beside them.
  const listed = useRef({ wide, inboxRail });
  useEffect(() => {
    const before = listed.current;
    listed.current = { wide, inboxRail };
    if (settingsOpen || !wide || !before.wide || before.inboxRail === inboxRail)
      return;
    const searched = searching.current;
    searching.current = false;
    if (searched) focusSearch(search.current);
    else if (chatPane.current?.contains(document.activeElement) !== true) {
      const target = inboxRail
        ? inboxList.current
        : (selectedRow.current ?? rail.current);
      target?.focus({ preventScroll: true });
    }
  }, [wide, inboxRail, settingsOpen]);

  // Inbox and Friends move to another pane as the layout changes. What had the
  // focus is gone or hidden then, so their new pane takes it.
  const laidOut = useRef(wide);
  useEffect(() => {
    if (laidOut.current === wide) return;
    laidOut.current = wide;
    const pane = wide && inInbox ? inboxList.current : activePane.current;
    const focused = document.activeElement;
    if (
      (chatPaneRoot || fromInbox) &&
      settings === null &&
      pane?.contains(focused) === false &&
      (focused === document.body || chatPane.current?.contains(focused))
    ) {
      pane.focus({ preventScroll: true });
    }
  }, [activePane, chatPaneRoot, fromInbox, inInbox, settings, wide]);

  // The empty-state button remounts on return, and the rail button can
  // change between an icon and a label while setup is open.
  useEffect(() => {
    if (creatingBot) return;
    const trigger = botTrigger.current;
    botTrigger.current = null;
    if (
      trigger === null ||
      settings !== null ||
      currentRoute().chat !== trigger.chat ||
      (!wide && shown !== "list")
    )
      return;
    const pane = trigger.empty && wide ? chatPane : rail;
    pane.current
      ?.querySelector<HTMLButtonElement>("[data-new-bot]")
      ?.focus({ preventScroll: true });
  }, [creatingBot, settings, shown, wide]);

  // The same destination for the button and edge swipe. A chat-list
  // shortcut can target exactly the same decision as an Inbox row.
  const backToInbox =
    !wide && fromInbox && !friends && !inInbox && !directReview;
  // An archived chat is in no list but that in Settings.
  const backToArchive = readOnly && shown === "chat" && !backToInbox;
  // On a wide screen the Inbox is beside a review anyway.
  const backTo = backToArchive
    ? {
        label: t("shell.back.archive"),
        open: () => {
          // On a phone Settings is a page like the chat, not over it.
          if (!wide) navigate("chat", "list", "replace");
          openArchive();
        },
      }
    : !directReview || inboxRail
      ? null
      : {
          label: t(
            reviewSource === "inbox"
              ? "shell.back.inbox"
              : "shell.back.friends",
          ),
          open: () => {
            navigate("chat", reviewSource, "replace");
          },
        };
  const goBack = () => {
    if (creatingBot) leaveNewBot("replace");
    else if (contactDetail) people.showContact("home");
    else if (backTo !== null) backTo.open();
    else navigate("chat", backToInbox ? "inbox" : "list");
  };

  // Only uncover the actual destination. A contact has its own Back action,
  // not the Chats list.
  const revealInbox = backToInbox || (directReview && reviewSource === "inbox");
  const revealChats = !contactDetail && backTo === null && !revealInbox;
  // On narrow screens Inbox and Friends have a pane of their own, which the
  // detail opened from them slides over. Friends stays there under a contact,
  // with its search and place. The Inbox does so only where a finger can
  // uncover it; elsewhere its place is kept without it.
  const rootTab = useHeld(
    wide
      ? null
      : friends
        ? "friends"
        : inInbox || (revealInbox && inIosApp())
          ? "inbox"
          : null,
    entering,
  );
  const friendsShown = rootTab === "friends";
  const railCovered = !wide && focusView !== "list";
  const railHidden = railCovered || inboxRail || settingsOpen;
  /** The chat pane is off to the side, under no other. */
  const chatAside = !wide && (shown !== "chat" || rootActive);
  const chatCovered = chatAside || settingsOpen;
  useParked(rail, railHidden);
  useParked(friendsPane, friendsShown && (!friendsActive || settingsOpen));
  useParked(inboxPane, settingsOpen || (rootTab === "inbox" && !inboxActive));
  useParked(chatPane, chatCovered);
  // A detail covers the bar, one of the tabs does not.
  const beneath = () =>
    (rootActive && !leaving
      ? [rail.current]
      : [rail.current, tabs.current, friendsPane.current, inboxPane.current]
    ).filter((pane) => pane !== null);
  usePaneSlide(chatPane, beneath, arrival.slide, () => {
    setArrival((current) =>
      current.slide === null ? current : { ...current, slide: null },
    );
  });
  usePaneSlide(
    inboxPane,
    () => [rail.current].filter((pane) => pane !== null),
    arrival.sweep,
    () => {
      setArrival((current) =>
        current.sweep === null ? current : { ...current, sweep: null },
      );
    },
  );
  useEdgeBack(
    activePane,
    !wide && chatVisible && exposed && !tabRoot,
    () => {
      flushSync(() => {
        goBack();
        // The finger has already revealed the destination.
        const next = currentRoute();
        const nextSurface = surfaceOf(
          next.chat,
          next.settings !== null,
          next.chat === "list" ? "list" : "chat",
        );
        setArrival({
          page: next.chat,
          surface: nextSurface,
          wide,
          inboxRail,
          archived: readOnly,
          slide: null,
          sweep: null,
        });
      });
    },
    beneath,
  );

  // On a phone the profile is a page of its own, over all of this one.
  const profileOpen = profileBot !== null;
  const profileSwiped = useRef(false);
  const drift = useRef<Animation | null>(null);
  const followProfile = useEffectEvent((open: boolean) => {
    const still = pageShown || profileSwiped.current;
    profileSwiped.current = false;
    drift.current?.cancel();
    drift.current =
      phone && !still && workspace.current !== null && paneSlide(!open) !== null
        ? driftBeneath(workspace.current, !open)
        : null;
  });
  const profileWas = useRef(profileOpen);
  useLayoutEffect(() => {
    if (profileWas.current === profileOpen) return;
    profileWas.current = profileOpen;
    followProfile(profileOpen);
  }, [profileOpen]);

  useLayoutEffect(() => {
    if (
      routeId !== null ||
      people.room !== null ||
      (!wide && route === "list")
    ) {
      lastChat.current = route;
    }
  }, [routeId, people.room, route, wide]);
  // The chat its item opened stays open. The Inbox alone gives way to the
  // one before it.
  const closeInbox = () => {
    if (inInbox) leave(lastChat.current ?? "list");
    else leave();
  };

  useWorkspaceShortcut("searchChats", () => {
    problem.dismiss();
    if (inboxRail) {
      // The field is hidden with its list; the effect above focuses it.
      searching.current = true;
      closeInbox();
    } else if (wide || focusView === "list") {
      // Escape can close the desktop results without blurring the field.
      // Focusing that same field again would not fire another focus event.
      if (wide && search.current === document.activeElement)
        search.current?.click();
      focusSearch(search.current);
    } else {
      // Hidden, the field takes no focus yet; the effect above gives it.
      searching.current = true;
      navigate("workspace", "list");
    }
  });

  // The caret stays where it was in the draft.
  useBackspaceToWrite(() => {
    if (chatOpen) {
      writableField(chatPane.current)?.focus({ preventScroll: true });
    }
  });

  /** Makes the new chat to `next`, on a page of its own unless it replaces. */
  const chooseNew = (next: Recipients, mode?: "replace") => {
    newChat.choose(next);
    navigate("chat", newChatPage(next), mode);
  };
  /**
   * Who a new chat is to unless something chose already: everyone in the chat
   * shown, of which there is none behind a link to what is missing.
   */
  const usual = (): Recipients | null =>
    (active === null || missing || nobody
      ? null
      : present(leadFirst(active.bot.id, active.room.members), bots)) ??
    (last === undefined ? null : [last.id]);
  const openBot = (fromEmpty: boolean) => {
    const { chat } = currentRoute();
    if (chat === "new-bot") {
      chatPane.current?.querySelector("h1")?.focus();
      return;
    }
    botTrigger.current = { chat, empty: fromEmpty };
    navigate("workspace", "new-bot");
  };
  // The bot and its list update can arrive in either order, including
  // before an import finishes. Only a submitted form may redirect its caller.
  const newBot = useCreateBot(
    engine,
    !creatingBot && canStart && !newChat.sending,
    (id) => {
      if (botLanding.current !== currentRoute().chat) return;
      botLanding.current = undefined;
      setAsked((count) => count + 1);
      const next = [id];
      newChat.choose(next);
      navigate("chat", newChatPage(next), "replace");
    },
  );
  const startNew = () => {
    newBot.forget();
    setAsked((count) => count + 1);
    // The one on its way, shown, or whose text waits stays to the same bots.
    let kept = newChat.sending ? newChat.to : to;
    if (kept === null && !nobody && hasNewDraft()) {
      kept = newChat.to;
    }
    const everyone = kept ?? usual();
    if (everyone !== null) {
      if (kept === null) newChat.choose(everyone);
      navigate("workspace", newChatPage(everyone));
    } else if (hasFriends) {
      navigate("workspace", "new");
    }
  };
  const openInbox = () => {
    newBot.forget();
    navigate("workspace", "inbox");
  };
  useWorkspaceShortcut(
    "inbox",
    inboxRail || (inInbox && !settingsTab)
      ? () => {
          // Back to writing, not to a row: Alt with an arrow would move that.
          if (inInbox) composerTarget.current = lastChat.current;
          else writableField(chatPane.current)?.focus({ preventScroll: true });
          closeInbox();
        }
      : openInbox,
  );
  const forgetBot = useEffectEvent(newBot.forget);
  useLayoutEffect(() => {
    if (!creatingBot) return;
    botLanding.current = undefined;
    forgetBot();
  }, [creatingBot, engine.key]);
  // Another tab or history entry leaves the pending bot where it started.
  useEffect(() => {
    if (settingsTab || (!wide && friends)) forgetBot();
  }, [settingsTab, wide, friends]);
  useEffect(() => {
    const onTravel = () => {
      forgetBot();
    };
    window.addEventListener("popstate", onTravel);
    return () => {
      window.removeEventListener("popstate", onTravel);
    };
  }, []);
  const openInboxItem = (item: Item, source: "inbox" | "chats") => {
    newBot.forget();
    if (!item.read) inbox.markRead([item.id]);
    // Its message may be open already but scrolled away, as in `openMessage`.
    if (
      cursor !== null &&
      item.cursor === String(cursor) &&
      item.session === route
    ) {
      setRevisit((count) => count + 1);
    }
    open(item, source);
  };
  const openChat = (id: number | string, focusComposer = false) => {
    newBot.forget();
    botTrigger.current = null;
    const room =
      typeof id === "string"
        ? id
        : tree?.chats.find((entry) => entry.id === id)?.room;
    const target = room === undefined ? String(id) : `shared/${room}`;
    composerTarget.current = focusComposer && target !== page ? target : null;
    // Also from the Settings tab, by a shortcut.
    navigate("workspace", target);
  };
  const openMessage = (id: number, message: bigint) => {
    newBot.forget();
    botTrigger.current = null;
    composerTarget.current = null;
    // Its link may be open already but scrolled away, as in `onSource`.
    if (routeSession === BigInt(id) && cursor === message) {
      setRevisit((count) => count + 1);
    }
    if (id === openRoom && people.stream?.cursor === message) people.revisit();
    navigate("chat", messagePage(BigInt(id), message));
  };

  // What a bot may do here once this device's user approved it.
  const revealList = () => {
    navigate("settings", null, "replace");
    if (!wide) {
      navigate("chat", "list");
    } else if (inboxRail) {
      closeInbox();
    }
  };
  /** The chat `id` while it can be used or, with `toRead`, shown; throws
   * otherwise. */
  const showable = (id: number, toRead = false): ActiveRoom => {
    const found = pickRoom(
      tree,
      engine.changeTree !== undefined,
      bots,
      id,
      toRead || tree === null || !isArchived(tree, id) ? null : id,
    );
    if (found?.room.id !== id) {
      throw new Error(t("shell.act.archivedChat"));
    }
    return found;
  };
  const showPage = (page: string) => {
    newBot.forget();
    navigate("settings", null, "replace");
    navigate("chat", page);
  };
  useLocalAction("open_chats", revealList);
  useLocalAction("open_chat", (action) => {
    const id = showable(action.chat_id, true).room.id;
    showPage(
      action.cursor === undefined
        ? String(id)
        : messagePage(BigInt(id), BigInt(action.cursor)),
    );
  });
  useLocalAction("open_screen", (action) => {
    const { room, bot: leader } = showable(action.chat_id);
    const node = engine.nodes.find(({ id }) => id === action.node_id);
    if (
      node?.online !== true ||
      ((node.effective ?? node.scopes) & SCREEN) === 0
    ) {
      throw new Error(t("shell.act.noScreen"));
    }
    const sessionId = BigInt(room.id);
    const target = { nodeId: action.node_id, botId: null };
    raiseScreen(sessionId, target);
    showPage(viewerPage(sessionId, target, leader.id));
  });
  useLocalAction("open_browser", (action) => {
    const { room, bot: leader } = showable(action.chat_id);
    const nodeId = action.node_id ?? null;
    const node = engine.nodes.find(({ id }) => id === nodeId);
    const offered =
      nodeId === null
        ? engine.defaultBrowser
        : ((node?.effective ?? 0) & BROWSER) !== 0;
    if (!offered) {
      throw new Error(t("shell.act.noBrowser"));
    }
    const botId = action.bot_id ?? leader.id;
    const sessionId = BigInt(room.id);
    // A guest counts once it answered there, also in a chat not opened yet.
    if (
      botId !== leader.id &&
      !room.members.includes(botId) &&
      !drafts.guests.get(sessionId).includes(botId) &&
      !answering(buildTimeline(engine.events, sessionId)).has(botId)
    ) {
      throw new Error(t("shell.act.botNotHere"));
    }
    if (node !== undefined && !openTo(node, botId)) {
      throw new Error(t("shell.act.botWithoutNode"));
    }
    raiseScreen(sessionId, { nodeId, botId });
    showPage(viewerPage(sessionId, { nodeId, botId }, leader.id));
  });
  useLocalAction("new_chat", (action) => {
    const wanted = action.bot_ids;
    if (!canStart) {
      throw new Error(t("shell.act.noStart"));
    }
    if (wanted !== undefined && present(wanted, bots) !== wanted) {
      throw new Error(t("shell.act.botGone"));
    }
    if (wanted !== undefined && newChat.sending) {
      throw new Error(t("shell.act.sending"));
    }
    newBot.forget();
    navigate("settings", null, "replace");
    if (wanted === undefined) {
      startNew();
    } else {
      setAsked((count) => count + 1);
      chooseNew(wanted);
    }
  });
  useLocalAction("draft", (action) => {
    const room =
      action.chat_id === undefined ? null : showable(action.chat_id).room;
    let recipients: Recipients | null = null;
    if (room !== null) {
      recipients = leadFirst(room.botId, room.members);
    } else if (canStart && !newChat.sending) {
      recipients = present(newChat.to, bots) ?? usual();
    }
    const leaderId = recipients?.[0];
    if (recipients === null || leaderId === undefined) {
      throw new Error(t("shell.act.noDraft"));
    }
    const sessionId = room === null ? NEW_SESSION : BigInt(room.id);
    if (drafts.texts.has(sessionId)) {
      throw new Error(t("shell.act.keptDraft"));
    }
    const participants = participantsOf(leaderId, recipients, bots);
    const shown = shownMentions(action.text, participants);
    const { tokens, end, valid } = draftAddresses(shown, participants);
    const said = valid && tokens.length > 0 ? shown.slice(end) : shown;
    // Automated drafts conservatively forbid commands behind references,
    // even when a manually sent direct reference would remain AI prose.
    if (said.trimStart().startsWith("/")) {
      throw new Error(t("shell.act.command"));
    }
    if (reveal(action.text).some((segment) => segment.hidden)) {
      throw new Error(t("shell.act.hiddenCharacters"));
    }
    drafts.texts.set(sessionId, action.text);
    if (room === null) {
      newBot.forget();
      navigate("settings", null, "replace");
      setAsked((count) => count + 1);
      chooseNew(recipients);
      return;
    }
    setPrefills((count) => count + 1);
    setUnsent((id) => (id === room.id ? null : id));
    // The chat already open keeps the message or screen it is at.
    if (page === String(room.id)) {
      navigate("settings", null, "replace");
    } else {
      showPage(String(room.id));
    }
  });
  useLocalAction("chat_model", async (action) => {
    const wanted = {
      model: action.model,
      accountId: action.account_id,
      effort: action.effort,
      fast: action.fast,
    };
    if (action.chat_id !== undefined) {
      const { room, bot: answering } = showable(action.chat_id);
      if (room.members.length > 0) {
        throw new Error(t("shell.act.groupModel"));
      }
      models.set(
        { ...answering, sessionId: BigInt(room.id) },
        await pickFor(engine.key, ai.state, answering.id, wanted),
      );
      return;
    }
    const kept = newChat.sending ? null : present(newChat.to, bots);
    const answering = bots.find((entry) => entry.id === kept?.[0]);
    if (kept === null || kept !== newChat.to || answering === undefined) {
      throw new Error(t("shell.act.noNewChat"));
    }
    if (kept.length > 1) {
      throw new Error(t("shell.act.groupModel"));
    }
    const pick = await pickFor(engine.key, ai.state, answering.id, wanted);
    // Meanwhile it may have been sent, or be to someone else.
    if (!sameRecipients(kept, unsentTo.current)) {
      throw new Error(t("shell.act.newChatChanged"));
    }
    models.set({ ...answering, sessionId: NEW_SESSION }, pick);
    showPage(newChatPage(kept));
  });
  const back =
    backToArchive && wide ? (
      <Button
        ref={chatBack}
        variant="ghost"
        size="sm"
        className="gap-1 rounded-full bg-input whitespace-nowrap"
        onClick={goBack}
      >
        <ChevronLeft aria-hidden="true" className="size-4" />
        {t("shell.back.archive")}
      </Button>
    ) : (
      <Button
        ref={chatBack}
        variant="ghost"
        size="icon"
        aria-label={
          backTo?.label ??
          t(backToInbox ? "shell.back.inbox" : "shell.back.chats")
        }
        onClick={goBack}
        className={cn(
          `
            max-lg:pane-back
            lg:-ml-2
          `,
          backTo === null && "lg:hidden",
        )}
      >
        <ChevronLeft aria-hidden="true" className="size-5" />
      </Button>
    );

  // The macOS app's window buttons lie over the page's top left. Its wide
  // workspace keeps them clear by a strip above the rail alone, and the window
  // is dragged by that, by the top row of the pane and by the gaps around it.
  const macWindow = wide && inMacApp();
  const navigation = wide ? (
    <div
      ref={setNavigationBar}
      role="group"
      aria-label={t("shell.nav.workspace")}
      data-slot={macWindow ? "window-strip" : undefined}
      data-tauri-drag-region={macWindow ? "" : undefined}
      className={cn(
        "flex items-center quiet-icons",
        macWindow
          ? "rail-strip shrink-0"
          : `
            z-sticky col-start-1 row-start-1 mt-4 ml-2 self-start
            justify-self-start
          `,
      )}
    />
  ) : null;
  // Reserve the bar's real row even under a full-height detail. A swipe
  // reveals the list and bar without resizing them on release.
  const coveredBar = !wide && !bar;
  // A shortcut can open Settings over a full-height conversation. Keep
  // that conversation laid out to the bottom even while the tabs show.
  const fullHeight = !wide && shown === "chat" && !chatPaneRoot;
  const sidebarTone = useHeld(!wide && friends, leaving);
  const underChat = fullHeight && !settingsTab;
  const inboxButton = (
    <InboxButton
      state={inbox}
      active={
        inboxRail || (inInbox && !settingsTab) || (underChat && revealInbox)
      }
      onOpen={openInbox}
      onClose={closeInbox}
    />
  );
  // Keep the same mobile Inbox under a conversation opened from it.
  // Starting, cancelling and completing a swipe don't rebuild its rows.
  const inboxContent =
    inboxRail || rootTab === "inbox" ? (
      <Inbox
        state={inbox}
        engine={engine}
        asking={asking}
        people={people.api}
        threads={people.threads}
        view={inboxView}
        onView={setInboxView}
        listRef={inboxList}
        placeRef={inboxPlace}
        preview={!wide && !inInbox}
        onBack={wide ? closeInbox : undefined}
        chosen={
          inboxRail ? chosenItem(inbox.items, route, cursor, destination) : null
        }
        openChat={
          !inboxRail
            ? null
            : people.room !== null
              ? route
              : selectedId === null
                ? null
                : String(selectedId)
        }
        onOpen={(item) => {
          openInboxItem(item, "inbox");
        }}
      />
    ) : null;
  /** What the chat pane holds, as the key of its page. */
  const pageId = (() => {
    if (rootActive) return chatKept ? String(paneId) : "none";
    if (inInbox) return "inbox";
    if (peoplePane) {
      return `people:${people.room ?? page ?? ""}`;
    }
    if (creatingBot) return "new-bot";
    if (composing) return "new";
    return selectedId === null || chatBot === null
      ? "none"
      : String(selectedId);
  })();
  const conversation =
    active === null || chatBot === null ? null : (
      <PaneContent key={String(active.room.id)} floating>
        {people.notice}
        {active.room.members.length === 0 && !archived ? (
          <PrivateRequests people={people} bot={active.bot} />
        ) : null}
        <AfterFirstFrame
          wait={entering || !chatOpen}
          navigation={back}
          backButton={chatBack}
        >
          <Conversation
            key={revisit}
            engine={engine}
            room={active.room}
            bot={chatBot}
            drafts={drafts.texts}
            histories={drafts.histories}
            guests={drafts.guests}
            asking={asking}
            destination={destination}
            ai={ai}
            models={models}
            archived={
              archived ? (
                <ArchivedBar engine={engine} chat={active.room} />
              ) : undefined
            }
            compose={created === active.room.id}
            prefills={prefills}
            unsent={
              unsent === active.room.id && drafts.texts.has(chatBot.sessionId)
            }
            visible={chatOpen}
            onListed={(hidden) => {
              setRelisted({ id: active.room.id, hidden });
            }}
            navigation={back}
            // A screen floats outside the chat, even if its header is inert.
            actions={
              chatOpen && !detailsOpen
                ? (guests) => (
                    <>
                      {archived ? null : (
                        <ChatNotifications
                          engineKey={engine.key}
                          chat={`chat:${String(chatBot.sessionId)}`}
                        />
                      )}
                      <ScreenPanel
                        engine={engine}
                        sessionId={chatBot.sessionId}
                        bot={active.bot}
                        members={active.room.members}
                        guests={guests}
                        views={leftViews}
                      />
                    </>
                  )
                : undefined
            }
          />
        </AfterFirstFrame>
      </PaneContent>
    );
  const content = (
    <div
      ref={workspace}
      data-slot={macWindow ? "window-workspace" : undefined}
      className="relative flex min-h-0 flex-1 flex-col"
      onFocusCapture={uncover}
      onKeyDownCapture={uncover}
    >
      {!settingsOpen && (problem.message !== null || problem.showServer) ? (
        <div
          ref={banner}
          data-slot="workspace-problem"
          data-tauri-drag-region={macWindow ? "" : undefined}
          className={cn(
            `
              workspace-banner absolute inset-x-0 top-0 z-overlay grid
              items-center overflow-y-auto edge-top edge-right edge-left
              text-center text-sm wrap-anywhere
              max-lg:text-base
            `,
            problem.warning ? "text-warning" : "text-destructive",
          )}
        >
          <div
            className="
              col-start-2 min-w-0 py-1
              max-lg:py-2
            "
          >
            {problem.message !== null && (
              <p
                key={engine.errorId}
                role={problem.warning ? "status" : "alert"}
                className="font-medium"
              >
                {problem.message}
              </p>
            )}
            {problem.showServer && <OfflineServer />}
          </div>
          <Button
            variant="ghost"
            size="icon"
            aria-label={t("shell.banner.dismiss")}
            className="mr-1 justify-self-end text-foreground"
            onClick={problem.dismiss}
          >
            <X aria-hidden="true" className="size-4" />
          </Button>
        </div>
      ) : null}
      <ConnectionStatus status={status} />
      <PaneColumns
        wide={wide}
        inbox={inboxRail}
        slides={sweeping}
        covered={settingsOpen}
        conversation={chatPane}
        rosterId={rosterId}
      >
        {/* On phones the rail and footer are separate grid rows. The footer
            stays put when either pane scrolls or slides over the other. */}
        <div
          data-slot="workspace-list"
          inert={wide && settingsOpen}
          aria-hidden={(wide && settingsOpen) || undefined}
          data-full-height={settingsTab && fullHeight ? "" : undefined}
          className="
            col-start-1 row-span-full flex min-h-0 min-w-0 flex-col edge-top
            edge-bottom edge-left bg-sidebar
            max-lg:contents
          "
        >
          {macWindow ? navigation : null}
          {/* The chat list and the Inbox share one cell on a wide screen. */}
          <div
            id={rosterId}
            className="
              max-lg:contents
              lg:grid lg:min-h-0 lg:flex-1 lg:grid-cols-1 lg:grid-rows-1
            "
          >
            <div
              ref={rail}
              aria-hidden={railHidden || undefined}
              // Takes the focus when it shows again without an open chat's row.
              tabIndex={-1}
              className={cn(
                inboxRail && !sweeping && "invisible",
                `
                  col-start-1 row-start-1 flex min-h-0 min-w-0 flex-1 flex-col
                  focus-visible:outline-none
                  max-lg:isolate max-lg:overflow-x-hidden max-lg:overflow-y-auto
                  max-lg:overscroll-contain max-lg:edge-top max-lg:edge-right
                  max-lg:edge-left max-lg:bg-sidebar max-lg:pane-layer
                  lg:rail-list
                `,
                railCovered &&
                  rootTab === null &&
                  !revealChats &&
                  !entering &&
                  "invisible",
              )}
            >
              {/* The search stays put; the rest scrolls as one
              column, so nothing is cut off on a short screen. The list keeps
              its full height and the open questions follow it, at the bottom
              when the list is short. Where a phone's keyboard leaves no room
              for a row or two between them, the rail scrolls as a whole. */}
              <Roster
                key={engine.key}
                engine={engine}
                critical={
                  <CriticalCard
                    items={inbox.items}
                    bots={bots}
                    tree={engine.tree}
                    onOpen={(item) => {
                      openInboxItem(item, "chats");
                    }}
                  />
                }
                tree={tree ?? NO_TREE}
                selectedId={openRoom ?? selectedId}
                shared={{
                  threads: rosterThreads,
                  // One in the log is a chat like any other there.
                  selected: openRoom === undefined ? people.room : null,
                  hasFriends,
                  admin,
                  open: openChat,
                  rename: people.rename,
                }}
                readingId={reading ? (openRoom ?? selectedId) : null}
                appBadge={appBadge}
                asking={askingChats}
                selectedRef={selectedRow}
                searchRef={search}
                navigationBar={wide ? navigationBar : undefined}
                optionsBar={wide && !inboxRail ? optionsBar : undefined}
                drafts={{
                  has: (id) => drafts.texts.has(BigInt(id)),
                  newChat: () =>
                    canStart &&
                    !newChat.sending &&
                    hasNewDraft() &&
                    present(newChat.to, bots) === newChat.to
                      ? newChat.to
                      : null,
                }}
                unsent={unsentDrafts}
                relisted={relisted}
                onSelect={openChat}
                onSelectMessage={openMessage}
                onNewChat={startNew}
                onCreateBot={() => {
                  openBot(false);
                }}
                onReveal={revealList}
                above={
                  offer.needsConsent ? (
                    <div className="px-3 pb-2">
                      <Notice
                        label={t("shell.pairing.label")}
                        lead={t("shell.pairing.lead")}
                        actions={
                          <>
                            <Button
                              variant="secondary"
                              size="sm"
                              onClick={offer.dismiss}
                            >
                              {t("shell.pairing.ignore")}
                            </Button>
                            <Button size="sm" onClick={offer.accept}>
                              {t("shell.pairing.accept")}
                            </Button>
                          </>
                        }
                      >
                        {t(
                          canChangeServer()
                            ? "shell.pairing.app"
                            : "shell.pairing.browser",
                        )}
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
                    {prompt}
                  </div>
                }
              />
            </div>
            {/* It slides inside a box that ends where the rail does, over the
                list with its search. It keeps its own width there while the
                column already has the list's. */}
            {wide && (inboxRail || inboxLeaving) ? (
              <div
                className="
                  pointer-events-none z-overlay col-start-1 row-start-1 grid
                  min-h-0 min-w-0 grid-cols-1 grid-rows-1 overflow-clip
                "
              >
                <div
                  ref={inboxPane}
                  inert={settingsOpen}
                  aria-hidden={settingsOpen || inboxLeaving || undefined}
                  className="
                    pointer-events-auto inbox-over flex min-h-0 rail-inbox
                    flex-col bg-sidebar
                    data-edge-back:shadow-md
                  "
                >
                  <Hold still={inboxLeaving}>{inboxContent}</Hold>
                </div>
              </div>
            ) : null}
          </div>
          <div
            ref={tabs}
            data-slot="workspace-tabs"
            className={cn(
              `
                col-start-1 row-start-2 edge-bottom
                max-lg:isolate max-lg:pane-layer
                lg:contents
              `,
              settingsTab && fullHeight && "z-sticky",
            )}
          >
            <div
              role={wide ? "group" : "navigation"}
              aria-label={t(wide ? "shell.nav.app" : "shell.nav.main")}
              inert={coveredBar}
              aria-hidden={coveredBar || undefined}
              className={cn(
                wide
                  ? `
                    group/footer flex rail-foot rail-controls shrink-0
                    items-center quiet-icons
                  `
                  : `
                    workspace-tabs grid-cols-4 border-t edge-right edge-left
                    border-t-border/60 bg-sidebar nav-bottom
                  `,
              )}
            >
              <MobileNavigation value={!wide}>
                {wide ? inboxButton : people.entry}
                {wide ? (
                  people.entry
                ) : (
                  <NavigationButton
                    icon={MessageCircle}
                    label={t("shell.nav.chats")}
                    current={
                      focusView === "list" ||
                      (underChat && !revealInbox && !friends)
                    }
                    onClick={() => {
                      newBot.forget();
                      navigate("workspace", "list");
                    }}
                  />
                )}
                {wide ? null : inboxButton}
                <SettingsPane
                  value={(body, open) =>
                    settingsPane === null
                      ? null
                      : createPortal(
                          <SettingsPresence
                            open={open}
                            onOpenChange={setSettingsOpen}
                          >
                            {body}
                          </SettingsPresence>,
                          settingsPane,
                        )
                  }
                >
                  <ClosedChats value={closedThreads}>
                    {/* Settings is closed during a slide, and would be the
                        largest part of what the tap has to render. */}
                    <Hold still={sliding || (sweeping && settings === null)}>
                      {controls(
                        peoplePane || inInbox || creatingBot
                          ? undefined
                          : composing
                            ? lead?.id
                            : bot?.id,
                        people.api,
                        people.membersNotice,
                      )}
                    </Hold>
                  </ClosedChats>
                </SettingsPane>
              </MobileNavigation>
              {wide ? <div ref={setOptionsBar} className="ml-auto" /> : null}
            </div>
          </div>
        </div>
        {friendsShown ? (
          <div
            ref={friendsPane}
            role={friendsActive ? "main" : undefined}
            inert={settingsOpen}
            aria-hidden={!friendsActive || settingsOpen || undefined}
            tabIndex={-1}
            className="
              isolate col-start-1 row-start-1 flex min-h-0 min-w-0 flex-col
              edge-top edge-right edge-left bg-sidebar pane-layer
              focus:outline-none
              data-edge-back:shadow-md
            "
          >
            <Hold still={entering}>
              <PaneContent>
                <PeoplePane
                  people={{ ...people, contactPage: "home" }}
                  engine={engine}
                  navigation={null}
                />
              </PaneContent>
            </Hold>
          </div>
        ) : null}
        {rootTab === "inbox" ? (
          <div
            ref={inboxPane}
            role={inboxActive ? "main" : undefined}
            inert={settingsOpen}
            aria-hidden={!inboxActive || settingsOpen || undefined}
            tabIndex={-1}
            className="
              isolate col-start-1 row-start-1 flex min-h-0 min-w-0 flex-col
              edge-top edge-right edge-left bg-sidebar pane-layer
              focus:outline-none
            "
          >
            <Hold still={entering}>
              <PaneContent>{inboxContent}</PaneContent>
            </Hold>
          </div>
        ) : null}
        <main
          ref={chatPane}
          inert={settingsOpen}
          aria-hidden={chatCovered || leaving || undefined}
          tabIndex={-1}
          className={cn(
            `
              edge-back-over col-start-1 row-start-1 grid min-h-0 min-w-0
              grid-cols-1 grid-rows-1 edge-top edge-right edge-bottom
              bg-background
              focus:outline-none
              data-edge-back:shadow-md
              max-lg:row-span-2 max-lg:row-start-1 max-lg:edge-left
              max-lg:pane-layer
              lg:col-start-2 lg:bg-sidebar
            `,
            sidebarTone && "max-lg:bg-sidebar",
            inboxRail && "inbox-chat",
            settingsTab && "isolate",
            chatAside && !leaving && "pane-away",
          )}
          data-tauri-drag-region={macWindow ? "" : undefined}
        >
          {macWindow ? null : navigation}
          <Hold still={leaving}>
            <PanePages id={pageId} slides={sliding}>
              {rootActive ? (
                chatKept ? (
                  conversation
                ) : null
              ) : inInbox ? (
                <PaneContent key={pageId}>
                  <NothingChosen state={inbox} />
                </PaneContent>
              ) : peoplePane ? (
                <PaneContent
                  key={pageId}
                  // Friends, a review and what still loads have no such header.
                  floating={people.local !== null && !directReview}
                >
                  <PeoplePane
                    people={people}
                    engine={engine}
                    navigation={friends && !wide ? null : back}
                    onListed={(id, hidden) => {
                      setRelisted({ id, hidden });
                    }}
                  />
                </PaneContent>
              ) : creatingBot ? (
                <PaneContent key={pageId}>
                  <CreateBotPage
                    engineKey={engine.key}
                    ai={ai}
                    disabled={status !== "online"}
                    onCreate={newBot.create}
                    onCancel={() => {
                      leaveNewBot("back");
                    }}
                    onDone={() => {
                      botTrigger.current = null;
                      leaveNewBot("replace");
                      botLanding.current = currentRoute().chat;
                    }}
                  />
                </PaneContent>
              ) : composing ? (
                <PaneContent key={pageId} floating>
                  {people.notice}
                  <NewChat
                    key={asked}
                    engine={engine}
                    people={people.api}
                    draft={newChat}
                    to={to ?? []}
                    lead={lead}
                    drafts={drafts.texts}
                    ai={ai}
                    models={models}
                    navigation={back}
                    wide={wide}
                    visible={chatOpen}
                    autoFocus={asked > 0}
                    onChoose={(next, mode) => {
                      newBot.forget();
                      chooseNew(next, mode);
                    }}
                  />
                </PaneContent>
              ) : missing || nobody || conversation === null ? (
                <div
                  key={pageId}
                  className="
                    col-start-1 row-start-1 flex min-h-0 min-w-0 flex-col
                  "
                >
                  {/* A link opened on a phone, still loading or to what is
                  gone. */}
                  {wide || shown === "list" ? null : (
                    <div className="flex shrink-0 items-center pane-header">
                      {back}
                    </div>
                  )}
                  {missing ? (
                    <Unavailable
                      title={t(
                        decision
                          ? "shell.unavailable.request"
                          : viewer !== null
                            ? "shell.unavailable.screen"
                            : "shell.unavailable.message",
                      )}
                    >
                      <p className="text-center text-sm text-muted-foreground">
                        {t("shell.unavailable.notFound")}
                      </p>
                    </Unavailable>
                  ) : leftChat && !empty ? (
                    <Unavailable title={t("shell.unavailable.chat")}>
                      <p className="text-center text-sm text-muted-foreground">
                        {t("shell.unavailable.chat.why")}
                      </p>
                    </Unavailable>
                  ) : nobody ? (
                    <Unavailable title={t("shell.unavailable.bot")}>
                      <p className="text-center text-sm text-muted-foreground">
                        {t("shell.unavailable.bot.why")}
                      </p>
                      <Button disabled={newChat.sending} onClick={startNew}>
                        {t("shell.unavailable.bot.choose")}
                      </Button>
                    </Unavailable>
                  ) : (
                    <EmptyConversation
                      engine={engine}
                      loaded={tree !== null}
                      onCreateBot={() => {
                        openBot(true);
                      }}
                    />
                  )}
                </div>
              ) : (
                conversation
              )}
            </PanePages>
          </Hold>
        </main>
        {/* Outside every parked pane, so the portal remains interactive. */}
        <div
          ref={setSettingsPane}
          data-slot="workspace-settings"
          data-workspace-settings-tab={!wide ? "" : undefined}
          hidden={!settingsOpen}
          className={cn(
            settingsOpen && "isolate col-start-1 row-start-1 min-h-0 min-w-0",
            wide &&
              settingsOpen &&
              "z-overlay col-span-full row-span-full flex flex-col bg-sidebar",
            settingsTab && fullHeight && "z-sticky",
            settingsTab &&
              (bar ? "flex flex-col" : "row-span-2 grid grid-rows-subgrid"),
            settingsTab &&
              bar &&
              `
                bg-sidebar
                has-data-edge-back:bg-transparent
                pane-leaves:pointer-events-none pane-leaves:row-span-2
                pane-leaves:row-start-1 pane-leaves:grid
                pane-leaves:grid-rows-subgrid
              `,
          )}
        >
          {/* Settings covers the strip above the rail, so it brings its own.
              First by order: its page arrives through a portal. */}
          {macWindow ? (
            <div
              data-tauri-drag-region=""
              className="order-first rail-strip shrink-0"
            />
          ) : null}
        </div>
      </PaneColumns>
      <ChannelApprovals
        engine={engine}
        asking={asking}
        inbox={inInbox || inboxRail || settingsOpen}
        opened={!settingsOpen && inInbox ? destination : null}
      />
    </div>
  );

  const chatLinks = useChatLinksOf(engine, openLinkedChat);
  // Replace only the overlay, leaving its caller as the previous page.
  const leaveForChat = (target: string) => {
    newBot.forget();
    navigate("settings", null, "replace");
    navigate("chat", target, "replace");
  };
  return (
    <ProfileContext value={profiles}>
      <ChatDetailsContext value={hasDetails ? details.history : null}>
        <AskingContext value={asking}>
          <ChatLinksContext value={chatLinks}>
            <JobsProvider engine={engine}>
              <WorkProvider engine={engine}>{content}</WorkProvider>
            </JobsProvider>
          </ChatLinksContext>
        </AskingContext>
      </ChatDetailsContext>
      <DialogExit>
        {profileBot === null ? null : (
          <BotProfile
            key={profileBot.id}
            bot={profileBot}
            engine={engine}
            canStart={canStart && !newChat.sending && status === "online"}
            under={workspace}
            onSwiped={() => {
              profileSwiped.current = true;
            }}
            onClose={profiles.close}
            onSettings={() => {
              if (currentRoute().settings !== null) {
                profiles.close();
              } else {
                navigate(
                  "settings",
                  `bot-settings/${String(profileBot.id)}`,
                  "replace",
                );
              }
            }}
            onNewChat={() => {
              const next = [profileBot.id];
              newChat.choose(next);
              setAsked((count) => count + 1);
              leaveForChat(newChatPage(next));
            }}
            onSource={(sessionId, message) => {
              // A link already in the address might have scrolled out of sight.
              // Reopen it so the reader seeks and highlights it again.
              if (routeSession === sessionId && cursor === message) {
                setRevisit((count) => count + 1);
              }
              leaveForChat(messagePage(sessionId, message));
            }}
          />
        )}
      </DialogExit>
    </ProfileContext>
  );
}
