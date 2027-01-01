import {
  Archive,
  BotPlus,
  CircleAlert,
  Folder,
  FolderPlus,
  MessageCirclePlus,
  MessageSquarePlus,
  Pencil,
  Search,
  Sparkles,
  X,
} from "lucide-react";
import {
  createContext,
  memo,
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
  type Ref,
} from "react";
import { createPortal } from "react-dom";

import { startWithChatTitles } from "../chat/chatReferences";
import { Kept } from "../chat/kept";
import { localError, useLocalAction } from "../chat/manageLocal";
import { namesOf, type Recipients } from "../chat/recipients";
import { useSettled } from "../chat/useMoods";
import { useRunningCounts, useWaitingChats } from "../work/useWork";
import type {
  ChatFolder,
  ChatRoom,
  ChatRoot,
  ChatTree,
  Engine,
  MessageHit,
  TreeChange,
} from "../connection";
import { isPlacement } from "../connection/tree";
import { ThreadAvatar } from "../people/ThreadAvatar";
import { renameBlocked } from "../people/roomLog";
import { postSpeaker, type SharedThread } from "../people/threads";
import { newChatPage } from "../shell/navigation";
import type { Unsent } from "../shell/unsent";
import { t, useLocale, useT } from "../../i18n";
import {
  Button,
  cn,
  DialogExit,
  LiveSearchInput,
  Tooltip,
  useQuickActions,
  useShortcuts,
  useWorkspaceShortcut,
} from "../../ui";
import { chatActions } from "./chatActions";
import { ChatAvatar } from "./ChatAvatar";
import { ChatListOptions, ListOption } from "./ChatListOptions";
import { FolderFaces } from "./FolderHead";
import { MessageRows } from "./MessageResults";
import {
  queryWords,
  searchNote,
  useMessageSearch,
  type FoundMessage,
} from "./messageSearch";
import { OrganizeButton, OrganizeOption } from "./OrganizeButton";
import { RowGlide } from "./RowGlide";
import {
  chatKey,
  chatLabel,
  chatsAmong,
  chatTitle,
  explore,
  folderChain,
  folderFaces,
  folderKey,
  itemKey,
  keyItem,
  recipients,
  search,
  landingChanges,
  type ChatState,
  type RowKey,
  type Section,
} from "./explorer";
import {
  NO_MOODS,
  plainPreview,
  rowFaces,
  summarize,
  Summaries,
  type ChatSummary,
} from "./summary";
import {
  changeProblem,
  organizeProblem,
  searchKey,
  undoProblem,
} from "./TreeDialogModel";
import {
  MoveDialog,
  TreeDialogs,
  type MoveTarget,
  type TreeDialog,
} from "./TreeDialogs";
import {
  isWork,
  LiftedRow,
  TreeRow,
  type QuickEvent,
  type RowActions,
} from "./TreeRow";
import { useCompactChats } from "./useCompactChats";
import { UpdateNotice } from "./UpdateNotice";
import { useTreeDrag, type Mark, type TreeDragProps } from "./useTreeDrag";
import {
  roomSeats,
  useUnread,
  useUnreadBadge,
  type RoomSeats,
} from "./useUnread";
import { WorkspaceHistory } from "./WorkspaceHistory";
import type { SearchPlace } from "./WorkspaceSearch";

/** How long a notice stays that leaves nothing to do. */
const BRIEF_MS = 3000;
/** How long the one of Organize stays, with "Undo". */
const ORGANIZED_MS = 6000;
/** How long the one of a chat or folder put away stays, with "Undo". */
const ARCHIVED_MS = 2500;

const REDUCED_MOTION = "(prefers-reduced-motion: reduce)";

/** Runs the strip of a notice down in `duration` ms; null without motion. */
function runDown(strip: HTMLElement | null, duration: number) {
  if (
    strip === null ||
    typeof strip.animate !== "function" ||
    window.matchMedia(REDUCED_MOTION).matches
  ) {
    return null;
  }
  return strip.animate({ transform: ["scaleX(1)", "scaleX(0)"] }, { duration });
}

/** The bots whose question waits for an answer, by chat. */
type Asking = ReadonlyMap<number, ReadonlySet<number>>;

const NO_ASKING: Asking = new Map();
const NO_FOLDERS: ReadonlySet<number> = new Set();
const NO_FOLDS: ReadonlyMap<number, boolean> = new Map();

const NO_THREADS: readonly SharedThread[] = [];

/**
 * A people poll can see a new room before the tree has its ordering ID.
 * Show it immediately, and request one refresh for each new batch. An older
 * engine may never supply IDs, even as the threads and tree keep updating.
 */
function useRosterRooms(
  engine: ListEngine,
  threads: readonly SharedThread[],
  mappings: ChatTree["rooms"],
  rooms: ReadonlyMap<number, SharedThread>,
) {
  // A room under an archived folder is mapped but absent from the explorer.
  // It must not come back as a new room at the root or in search.
  const byThread = useMemo(() => {
    const index = new Map<string, NonNullable<ChatTree["rooms"]>[number]>();
    if (mappings !== undefined) {
      for (const room of mappings) index.set(room.roomId, room);
    }
    return index;
  }, [mappings]);
  const { visible, missing } = useMemo(() => {
    if (threads.length === rooms.size) return { visible: threads };
    const missing = new Map<string, SharedThread>();
    const visible = threads.filter((thread) => {
      const room = byThread.get(thread.id);
      if (room !== undefined) return rooms.has(room.id);
      missing.set(thread.id, thread);
      return true;
    });
    return { visible, missing: missing.size === 0 ? undefined : missing };
  }, [threads, rooms, byThread]);
  const requested = useRef<typeof missing>(undefined);
  const ready = engine.status === "online" && engine.hasTree;
  const { refresh } = engine;
  useEffect(() => {
    if (!ready) return;
    const previous = requested.current;
    requested.current = missing;
    if (missing === undefined) return;
    for (const id of missing.keys()) {
      if (!previous?.has(id)) {
        refresh();
        break;
      }
    }
  }, [ready, missing, refresh]);
  return { byThread, visible, missing };
}

/** What went wrong last, worded by `explain` as it is rendered. */
interface Problem {
  readonly error: unknown;
  readonly explain: (error: unknown) => string;
}

/**
 * What the last change did, and how to take it back. The texts are functions,
 * called as they are rendered, to follow a change of the language.
 */
interface Outcome {
  readonly text: () => string;
  readonly undo?: {
    readonly change: TreeChange;
    /** How long it is offered, in ms, not counting pauses. */
    readonly shownMs: number;
    /** What to say once it is undone. */
    readonly done: () => string;
    readonly problem: Problem["explain"];
  };
}

/** The rows under `list`, in the order shown. */
function rowsIn(list: HTMLElement): HTMLElement[] {
  return Array.from(list.querySelectorAll<HTMLElement>("[data-tree-row]"));
}

/** Moves focus between rows the way a file tree does. */
function treeKeys(
  event: KeyboardEvent<HTMLElement>,
  fold: (folderId: number, open: boolean) => void,
) {
  // A key the row already used, such as a reorder, moves no focus, nor does
  // one of a shortcut.
  if (
    event.defaultPrevented ||
    event.altKey ||
    event.ctrlKey ||
    event.metaKey
  ) {
    return;
  }
  const row = event.target;
  if (!(row instanceof HTMLElement) || row.dataset["treeRow"] === undefined) {
    return;
  }
  const rows = rowsIn(event.currentTarget);
  const index = rows.indexOf(row);
  const item = keyItem(row.dataset["treeRow"]);
  const expanded = row.getAttribute("aria-expanded");
  let next: HTMLElement | undefined;
  switch (event.key) {
    case "ArrowDown":
      next = rows[index + 1];
      break;
    case "ArrowUp":
      next = rows[index - 1];
      break;
    case "Home":
      next = rows[0];
      break;
    case "End":
      next = rows.at(-1);
      break;
    case "ArrowRight":
      if (expanded === "false" && item !== null) fold(item.id, true);
      else if (
        expanded === "true" &&
        rows[index + 1]?.dataset["treeParent"] === row.dataset["treeRow"]
      )
        next = rows[index + 1];
      break;
    case "ArrowLeft":
      if (expanded === "true" && item !== null) fold(item.id, false);
      else {
        next = rows.find(
          (other) => other.dataset["treeRow"] === row.dataset["treeParent"],
        );
      }
      break;
    default:
      return;
  }
  event.preventDefault();
  next?.focus();
}

/** A chat that was hidden from the list or shown in it again. */
export interface Relisted {
  readonly id: number;
  readonly hidden: boolean;
}

interface RosterRooms {
  readonly threads: readonly SharedThread[];
  readonly selected: string | null;
  readonly hasFriends: boolean;
  readonly admin: boolean;
  readonly open: (id: string, focusComposer?: boolean) => void;
  /** Names a room for everyone in it. */
  readonly rename?: ((id: string, title: string) => Promise<void>) | undefined;
}

interface RosterProps {
  readonly engine: Engine;
  readonly tree: ChatTree;
  /** The open chat. */
  readonly selectedId: number | null;
  /** Rooms open by their shared IDs and reorder by their private tree IDs. */
  readonly shared?: RosterRooms | undefined;
  /** The chat whose messages are on screen, by default the open one. */
  readonly readingId?: number | null | undefined;
  readonly appBadge?: boolean | undefined;
  readonly asking?: Asking | undefined;
  /** Receives the open chat's row, to return focus to it. */
  readonly selectedRef: Ref<HTMLButtonElement>;
  /** Receives the search field, for the shortcut that focuses it. */
  readonly searchRef: Ref<HTMLInputElement>;
  /**
   * Where a wide screen has room for Back and Forward; null until it has
   * mounted, and absent on narrow screens.
   */
  readonly navigationBar?: HTMLDivElement | null | undefined;
  /** Where a wide screen has room for the list options, at its foot. */
  readonly optionsBar?: HTMLDivElement | null | undefined;
  /** Read at search time, without exposing unsent messages to the list. */
  readonly drafts?: {
    readonly has: (id: number) => boolean;
    readonly newChat: () => Recipients | null;
  };
  /** Whether a reload would lose something written here; by default not. */
  readonly unsent?: Unsent | undefined;
  /** What a chat's own page just did, to say so here; new each time. */
  readonly relisted?: Relisted | undefined;
  readonly onSelect: (id: number, focusComposer?: boolean) => void;
  /** Opens a chat at one of its messages. */
  readonly onSelectMessage: (id: number, cursor: bigint) => void;
  /** Opens the draft of a new chat. */
  readonly onNewChat: () => void;
  /** Opens the New bot page. */
  readonly onCreateBot: () => void;
  /** Brings the list into view for a change a bot was allowed to make in it. */
  readonly onReveal?: (() => void) | undefined;
  /** Scrolls in above the list, under the header. */
  readonly above?: ReactNode;
  /** One pending decision above the chats, outside search results. */
  readonly critical?: ReactNode;
  /** Scrolls in below the list, at the bottom when the list is short. */
  readonly below?: ReactNode;
}

/** The parts of the engine the list shows, none of which an event changes. */
type ListEngine = Pick<
  Engine,
  "status" | "bots" | "changeTree" | "refresh" | "searchMessages" | "branches"
> & {
  /** The chat tree has loaded. */
  readonly hasTree: boolean;
};

/** What the list shows of the log, and nothing else that comes with it. */
interface ListProps extends Omit<
  RosterProps,
  "engine" | "readingId" | "asking" | "unsent" | "above" | "critical" | "below"
> {
  readonly engine: ListEngine;
  readonly readingId: number | null;
  readonly unread: ReadonlyMap<number, number>;
  readonly summaries: ReadonlyMap<number, ChatSummary>;
  readonly states: ReadonlyMap<number, ChatState>;
  readonly asking: Asking;
}

/** What the caller scrolls along with the list, new with each event. */
interface Slots extends Pick<RosterProps, "above" | "critical" | "below"> {
  /** Stays at the bottom, among the list's own notices. */
  readonly update?: ReactNode;
}

const SlotsContext = createContext<Slots>({});

function Slot({ name }: { readonly name: keyof Slots }) {
  return useContext(SlotsContext)[name];
}

/**
 * The chat list, shared by every device and used like vertical browser
 * tabs: chats with any bots side by side, pinned ones first, the rest in
 * one hand-made order with optional folders among them. Each chat shows
 * the bots it talks to and its own session's state; it is in one place
 * only. Archived chats and folders, and primary chats nobody used, stay out.
 * So do hidden chats, but a search finds them, marked as hidden.
 *
 * "New chat", also by its shortcut, asks the caller to open a draft, and
 * "New bot" to create a bot; nothing is created here.
 * "Organize", pressed again to confirm, lets the engine sort loose chats into
 * folders by topic and put folders first at every level. It, archiving and
 * hiding can be undone from the notice they leave at the bottom of the list;
 * that no chats were related goes away by itself.
 * Rows open chats; their actions rename, move, pin, hide, and archive. A chat
 * is forked from the menu of its name.
 * A fork stands right under the chat it was copied from while both are in
 * the same place, and moves with it.
 * Dragging reorders rows and moves chats, shared rooms and folders.
 * Only private chats can be pinned or unpinned. See `useTreeDrag`.
 * A line, shown during a chat's drag, ends the pinned chats: a chat
 * dropped just above it or on their heading is pinned, one dropped just
 * below it or on the free space under the list unpinned, and neither moves
 * otherwise. With nothing pinned, the heading and line show only during a
 * chat's drag, over the search field so that no row shifts under the
 * pointer. Which folders are closed is the same on all of the account's
 * devices, but one that opens to show a chat in it does so here only.
 *
 * A direct chat goes by its own title, then by whom it is with; without one,
 * by that name alone.
 * Compact Mode, among the list options, keeps every chat on one line.
 * Off, a chat's row also shows its latest message. Both
 * count the messages that arrived unread since the page loaded.
 *
 * On wide screens the search and the two ways to start something share the
 * first row, and the other actions are among the list options at the foot.
 * The header stays put while `above` and `below` scroll with the list.
 * On narrow screens New chat floats over the list above any Undo notice.
 * The list keeps room for a row or two, and the pane around it scrolls
 * when that does not fit. A new query shows its results from the first.
 */
export function Roster({
  engine,
  tree,
  selectedId,
  shared,
  readingId = selectedId,
  asking: asks = NO_ASKING,
  drafts,
  unsent,
  onSelect,
  onSelectMessage,
  onNewChat,
  onCreateBot,
  onReveal,
  above,
  critical,
  below,
  ...rest
}: RosterProps) {
  const say = useT();
  const { status, bots, events, deviceId, changeTree, refresh } = engine;
  const { searchMessages, branches = null } = engine;
  const hasTree = engine.tree !== undefined;
  const known = shared !== undefined;
  const threads = shared?.threads ?? NO_THREADS;
  const [last] = useState(() => ({
    seats: new Kept<RoomSeats>(),
    summaries: new Summaries(),
    states: new Kept<ReadonlyMap<number, ChatState>>(),
    asking: new Kept<Asking>(),
  }));
  const seats = useMemo(
    () => last.seats.of(roomSeats(threads)),
    [threads, last],
  );
  const unread = useUnread(engine, readingId, seats);
  const asking = useMemo(() => last.asking.of(asks), [asks, last]);
  const summaries = useMemo(
    () =>
      summarize(
        events,
        tree.chats,
        bots,
        { deviceId },
        last.summaries,
        say,
        threads,
      ),
    [events, tree.chats, bots, deviceId, last, say, threads],
  );
  const waiting = useWaitingChats();
  const states = useMemo(() => {
    const shown = new Map<number, ChatState>();
    for (const [id, { state }] of summaries) {
      // Its coding work may wait while the bot itself has nothing to do.
      const work = waiting.get(id);
      shown.set(
        id,
        state === "waiting" || work === "waiting"
          ? "waiting"
          : asking.has(id) || work === "asking"
            ? "asking"
            : state,
      );
    }
    return last.states.of(shown);
  }, [summaries, asking, waiting, last]);

  // The caller renders with each event and makes these anew. They act as it
  // last rendered, without the list having to render for that.
  const latest = useRef({
    drafts,
    open: shared?.open,
    rename: shared?.rename,
    onSelect,
    onSelectMessage,
    onNewChat,
    onCreateBot,
    onReveal,
  });
  useLayoutEffect(() => {
    latest.current = {
      drafts,
      open: shared?.open,
      rename: shared?.rename,
      onSelect,
      onSelectMessage,
      onNewChat,
      onCreateBot,
      onReveal,
    };
  });
  const [handlers] = useState(() => ({
    drafts: {
      has: (id: number) => latest.current.drafts?.has(id) ?? false,
      newChat: () => latest.current.drafts?.newChat() ?? null,
    },
    // As many arguments as were given: the second is not merely optional.
    open: (...to: Parameters<RosterRooms["open"]>) =>
      latest.current.open?.(...to),
    rename: async (id: string, title: string) => {
      await latest.current.rename?.(id, title);
    },
    onSelect: (...to: Parameters<RosterProps["onSelect"]>) => {
      latest.current.onSelect(...to);
    },
    onSelectMessage: (id: number, cursor: bigint) => {
      latest.current.onSelectMessage(id, cursor);
    },
    onNewChat: () => {
      latest.current.onNewChat();
    },
    onCreateBot: () => {
      latest.current.onCreateBot();
    },
    onReveal: () => latest.current.onReveal?.(),
  }));
  const { open, rename, ...actions } = handlers;
  const selected = shared?.selected ?? null;
  const hasFriends = shared?.hasFriends === true;
  const admin = shared?.admin === true;
  const rooms = useMemo(
    () =>
      known
        ? { threads, selected, hasFriends, admin, open, rename }
        : undefined,
    [known, threads, selected, hasFriends, admin, open, rename],
  );
  const source = useMemo<ListEngine>(
    () => ({
      status,
      bots,
      refresh,
      hasTree,
      branches,
      ...(changeTree === undefined ? {} : { changeTree }),
      ...(searchMessages === undefined ? {} : { searchMessages }),
    }),
    [status, bots, refresh, hasTree, branches, changeTree, searchMessages],
  );
  return (
    <SlotsContext
      value={{
        above,
        critical,
        below,
        update: (
          <UpdateNotice
            online={status === "online"}
            mismatches={engine.mismatches}
            unsent={unsent}
            sending={(engine.pending?.length ?? 0) > 0}
          />
        ),
      }}
    >
      <RosterList
        {...rest}
        {...actions}
        engine={source}
        tree={tree}
        selectedId={selectedId}
        readingId={readingId}
        shared={rooms}
        unread={unread}
        summaries={summaries}
        states={states}
        asking={asking}
      />
    </SlotsContext>
  );
}

/** What a chat's row asks of the list, one object that acts as of now. */
interface RowActs {
  readonly activate: (
    chat: ChatRoom,
    section: Section | null,
    mouseClick: boolean,
  ) => void;
  readonly quick: (event: QuickEvent, actions: RowActions) => void;
  readonly actions: (
    chat: ChatRoom,
    key: RowKey,
    touch: boolean,
  ) => ReturnType<RowActions>;
  readonly rename: (chat: ChatRoom) => void;
  readonly archive: (chat: ChatRoom, key: RowKey) => void;
  readonly bind: (item: ChatRoot) => TreeDragProps;
}

/**
 * A chat's row, in its `section` or, without one, as a search result. With
 * many chats their rows are most of what opening one would render, so each
 * renders only when something it shows changes.
 */
const ChatRow = memo(function ChatRow({
  chat,
  thread,
  section,
  under,
  folder,
  names,
  compact,
  canChange,
  offline,
  summary,
  state,
  asking,
  unread,
  jobs,
  current,
  mark,
  source,
  lifted,
  selectedRef,
  acts,
}: {
  readonly chat: ChatRoom;
  /** Who is in a chat with friends, once that is known. */
  readonly thread: SharedThread | undefined;
  readonly section: Section | null;
  /** Whether it is a fork that stands under its source. */
  readonly under: boolean;
  /** The title of its folder, for a search result. */
  readonly folder: string | undefined;
  readonly names: ReadonlyMap<number, string>;
  readonly compact: boolean;
  readonly canChange: boolean;
  readonly offline: boolean;
  readonly summary: ChatSummary | undefined;
  readonly state: ChatState | undefined;
  readonly asking: ReadonlySet<number> | undefined;
  readonly unread: number | undefined;
  /** How many background commands run in it. */
  readonly jobs: number | undefined;
  readonly current: boolean;
  readonly mark: Mark | undefined;
  readonly source: boolean;
  readonly lifted: boolean;
  readonly selectedRef: Ref<HTMLButtonElement>;
  readonly acts: RowActs;
}) {
  useLocale();
  const item: ChatRoot = { kind: "chat", id: chat.id };
  const key: RowKey = section === null ? `r:${String(chat.id)}` : itemKey(item);
  const label =
    thread === undefined
      ? chatLabel(chat, names)
      : { heading: thread.title, aside: thread.aside };
  const log = summary?.moods ?? NO_MOODS;
  const settled = useSettled({ chat: chat.id, log, offline });
  const work = isWork(state)
    ? state
    : jobs === undefined
      ? undefined
      : "working";
  return (
    <TreeRow
      rowKey={key}
      parentKey={typeof section === "number" ? folderKey(section) : undefined}
      title={label.heading}
      aside={label.aside}
      fork={chat.fork !== undefined}
      under={under}
      state={state}
      details={compact ? undefined : summary}
      tag={chat.hidden ? t("chat.hidden") : undefined}
      unread={unread}
      jobs={jobs}
      icon={
        thread === undefined ? (
          <ChatAvatar
            {...recipients(chat, names)}
            list
            large={!compact && !under}
            {...rowFaces(log, asking, settled, offline)}
            work={work}
          />
        ) : (
          <ThreadAvatar thread={thread} list large={!compact} work={work} />
        )
      }
      current={current}
      selectedRef={selectedRef}
      description={[
        summary?.preview ?? t("roster.noMessages"),
        ...(chat.members.length === 0
          ? []
          : [t("roster.with", { bots: label.aside ?? "" })]),
        ...(folder === undefined ? [] : [t("roster.folder.in", { folder })]),
      ].join(". ")}
      mark={mark}
      source={source}
      lifted={lifted}
      drag={
        section === null
          ? undefined
          : {
              onPointerDown: (event) => {
                acts.bind(item).onPointerDown?.(event);
              },
              onTouchStart: (event) => {
                acts.bind(item).onTouchStart?.(event);
              },
              onKeyDown: (event) => {
                acts.bind(item).onKeyDown(event);
              },
              "data-drop-key": key,
            }
      }
      actions={
        canChange ? (touch) => acts.actions(chat, key, touch) : undefined
      }
      onActivate={(mouseClick) => {
        acts.activate(chat, section, mouseClick);
      }}
      onQuick={acts.quick}
      onRename={
        canChange
          ? () => {
              acts.rename(chat);
            }
          : undefined
      }
      onClose={
        canChange
          ? () => {
              acts.archive(chat, key);
            }
          : undefined
      }
    />
  );
});

/** The list itself, apart from what each piece of a reply renders. */
const RosterList = memo(function RosterList({
  engine,
  tree,
  selectedId,
  readingId,
  shared,
  unread,
  summaries,
  states,
  asking,
  appBadge,
  selectedRef,
  searchRef,
  navigationBar,
  optionsBar,
  drafts,
  relisted,
  onSelect,
  onSelectMessage,
  onNewChat,
  onCreateBot,
  onReveal,
}: ListProps) {
  /** `t` for what is kept; what is worded later takes the latest `t` itself. */
  const say = useT();
  const { bots, changeTree } = engine;
  const online = engine.status === "online";
  const canChange = online && changeTree !== undefined;
  const canStart =
    canChange && (bots.length > 0 || shared?.hasFriends === true);
  useWorkspaceShortcut("newChat", canStart ? onNewChat : null);
  const shortcuts = useShortcuts();
  /** Without a tree yet, an empty list says nothing. */
  const loaded = engine.hasTree || changeTree === undefined;
  const quick = useQuickActions();
  const wide = navigationBar !== undefined;
  const { compact, setCompact } = useCompactChats();
  useWorkspaceShortcut("compactChats", () => {
    setCompact(!compact);
  });
  const [query, setQuery] = useState("");
  const [request, setRequest] = useState<{ readonly query: string }>();
  // The two search surfaces do not inherit one another's query on resize.
  if (!wide && request !== undefined) setRequest(undefined);
  if (wide && query !== "") setQuery("");
  const searchMessages = online ? engine.searchMessages : undefined;
  const messages = useMessageSearch(wide ? undefined : searchMessages, query);
  const scroller = useRef<HTMLDivElement>(null);
  const firstPin = useRef<HTMLHeadingElement>(null);
  const [dialog, setDialog] = useState<TreeDialog | null>(null);
  /** The chat whose folder is being chosen. */
  const [moving, setMoving] = useState<number | null>(null);
  const [problem, setProblem] = useState<Problem | null>(null);
  const [outcome, setOutcome] = useState<Outcome | null>(null);
  /** Counts the notices: a new one starts its strip from the beginning. */
  const [noticeId, setNoticeId] = useState(0);
  const noticeClock = useRef<{
    readonly outcome: Outcome;
    readonly strip: Animation | null;
    remaining: number;
    startedAt: number;
  } | null>(null);
  const noticeStrip = useRef<HTMLSpanElement>(null);
  const [hoveredNotice, setHoveredNotice] = useState<Outcome | null>(null);
  const [focusedNotice, setFocusedNotice] = useState<Outcome | null>(null);
  const [organizing, setOrganizing] = useState(false);
  const [undoing, setUndoing] = useState(false);
  const noticePaused =
    outcome !== null &&
    (hoveredNotice === outcome || focusedNotice === outcome || undoing);
  /**
   * Folders this device alone shows closed (`true`) or open, whatever the
   * account has: opened to show what is in them, folded by a bot in this app,
   * or pressed while the engine cannot keep it.
   */
  const [here, setHere] = useState(NO_FOLDS);
  // Once the account agrees, what it changes to later shows here too.
  if (tree.folders.some(({ id, closed = false }) => here.get(id) === closed)) {
    const left = new Map(here);
    for (const { id, closed = false } of tree.folders) {
      if (left.get(id) === closed) left.delete(id);
    }
    setHere(left);
  }
  const closed = useMemo<ReadonlySet<number>>(
    () =>
      new Set(
        tree.folders.flatMap(({ id, closed = false }) =>
          (here.get(id) ?? closed) ? id : [],
        ),
      ),
    [tree.folders, here],
  );

  const notify = (next: Outcome) => {
    setOutcome(next);
    setNoticeId((id) => id + 1);
  };

  useEffect(() => {
    if (outcome === null) return;
    let clock = noticeClock.current;
    if (clock?.outcome !== outcome) {
      const remaining = outcome.undo?.shownMs ?? BRIEF_MS;
      const strip = runDown(noticeStrip.current, remaining);
      clock = { outcome, strip, remaining, startedAt: 0 };
      noticeClock.current = clock;
    }
    if (noticePaused) {
      clock.strip?.pause();
      return;
    }
    clock.strip?.play();
    clock.startedAt = Date.now();
    const timer = setTimeout(() => {
      setOutcome((now) => (now === outcome ? null : now));
    }, clock.remaining);
    return () => {
      clearTimeout(timer);
      clock.remaining = Math.max(
        0,
        clock.remaining - (Date.now() - clock.startedAt),
      );
    };
  }, [outcome, noticePaused]);

  const explorer = useMemo(
    () => explore(tree, bots, states, shared?.threads),
    [tree, bots, states, shared?.threads],
  );
  // A room whose posts are in the log is among the chats, or soon will be.
  const heldApart = useMemo(() => {
    const logged = new Set(tree.chats.map(({ room }) => room));
    return (shared?.threads ?? NO_THREADS).filter(
      (thread) => !logged.has(thread.id),
    );
  }, [tree.chats, shared?.threads]);
  const {
    byThread,
    visible: threads,
    missing: unmapped,
  } = useRosterRooms(engine, heldApart, tree.rooms, explorer.rooms);
  useUnreadBadge(appBadge, explorer.chats, unread, threads);
  const jobs = useRunningCounts();
  /** What each folder holds at any depth, of the chats listed in it. */
  const totals = useMemo(() => {
    const unreadIn = new Map<number, number>();
    const jobsIn = new Map<number, number>();
    const add = (
      to: Map<number, number>,
      folderId: number | null | undefined,
      count: number,
    ) => {
      for (const { id } of folderChain(explorer.folders, folderId)) {
        to.set(id, (to.get(id) ?? 0) + count);
      }
    };
    for (const [chatId, count] of unread) {
      const chat = explorer.chats.get(chatId);
      if (chat !== undefined && !chat.pinned)
        add(unreadIn, chat.folderId, count);
    }
    for (const thread of explorer.rooms.values()) {
      if (thread.unread > 0)
        add(unreadIn, byThread.get(thread.id)?.folderId, thread.unread);
    }
    for (const [chatId, count] of jobs) {
      const chat = explorer.chats.get(Number(chatId));
      if (chat !== undefined && !chat.pinned) add(jobsIn, chat.folderId, count);
    }
    return { unread: unreadIn, jobs: jobsIn };
  }, [explorer, unread, jobs, byThread]);
  const names = useMemo(
    () => new Map(bots.map((bot) => [bot.id, bot.name])),
    [bots],
  );

  /** What to say once `chat` was hidden or shown again. */
  const relistedOutcome = (chat: ChatRoom, hidden: boolean): Outcome => {
    const shown = () => t("roster.shown", { title: chatTitle(chat, names) });
    return hidden
      ? {
          text: () => t("roster.hidden", { title: chatTitle(chat, names) }),
          undo: {
            change: { op: "hide", id: chat.id, hidden: false },
            shownMs: ARCHIVED_MS,
            done: shown,
            problem: changeProblem,
          },
        }
      : { text: shown };
  };
  const [told, setTold] = useState(relisted);
  if (told !== relisted) {
    setTold(relisted);
    const chat = tree.chats.find(({ id }) => id === relisted?.id);
    if (relisted !== undefined && chat !== undefined) {
      notify(relistedOutcome(chat, relisted.hidden));
    }
  }

  /** Folder `folderId` with those around it, as far as they are closed. */
  const closedAround = (folderId: number) =>
    Array.from(folderChain(explorer.folders, folderId)).filter(({ id }) =>
      closed.has(id),
    );

  /** Opens the way to what is in a folder, on this device alone. */
  const reveal = (folderId: number) => {
    const shut = closedAround(folderId);
    if (shut.length === 0) return;
    setHere((now) => {
      const next = new Map(now);
      for (const { id } of shut) next.set(id, false);
      return next;
    });
  };

  /** Opens or closes a folder on this device alone. */
  const foldHere = (folderId: number, open: boolean) => {
    if (open) reveal(folderId);
    else setHere((now) => new Map(now).set(folderId, true));
  };

  const searchFor = (text: string) => {
    setQuery(text);
    if (scroller.current !== null) scroller.current.scrollTop = 0;
  };

  useLocalAction("compact_chats", (action) => {
    setCompact(action.compact);
  });
  useLocalAction("search_chats", (action) => {
    if (!wide) searchFor(action.query);
    else setRequest({ query: action.query });
    onReveal?.();
  });
  useLocalAction("folder", (action) => {
    if (!explorer.folders.has(action.folder_id)) {
      throw localError("roster.folder.gone");
    }
    foldHere(action.folder_id, action.open);
    onReveal?.();
  });

  const faces = useMemo(
    () =>
      new Map(
        Array.from(closed, (id) => [id, folderFaces(explorer, names, id, say)]),
      ),
    [closed, explorer, names, say],
  );

  const roomFolder = (id: string) => {
    const folderId = byThread.get(id)?.folderId;
    return folderId === undefined ? undefined : explorer.folders.get(folderId);
  };

  // Reveal the whole path, including when a room's mapping arrives after
  // the user has opened it. Closing a folder by hand still sticks, and one
  // around the chat the page starts with stays closed.
  const selected = shared?.selected ?? selectedId;
  const section =
    typeof selected === "string"
      ? roomFolder(selected)?.id
      : selected === null
        ? null
        : explorer.sectionOf({ kind: "chat", id: selected });
  /** The folders the open chat lies in. */
  const around = new Set<number>();
  if (typeof section === "number")
    for (const { id } of folderChain(explorer.folders, section)) around.add(id);
  const [revealed, setRevealed] = useState({
    selected,
    section,
    loaded,
    opened: false,
  });
  if (
    revealed.selected !== selected ||
    revealed.section !== section ||
    revealed.loaded !== loaded
  ) {
    const opened =
      revealed.opened || (revealed.loaded && revealed.selected !== selected);
    setRevealed({ selected, section, loaded, opened });
    if (opened && typeof section === "number") reveal(section);
  }

  const openRoom = (id: string, focusComposer = false) => {
    if (shared === undefined) return;
    if (selected === id && typeof section === "number") reveal(section);
    if (focusComposer) shared.open(id, true);
    else shared.open(id);
  };

  const matchingThreads = (text: string) => {
    if (text.trim() === "") return threads;
    const words = searchKey(text).split(/\s+/u);
    return threads.filter((thread) => {
      let label = thread.search;
      const folderId = byThread.get(thread.id)?.folderId;
      if (folderId !== undefined) {
        for (const folder of folderChain(explorer.folders, folderId)) {
          label += `\n${searchKey(folder.title)}`;
        }
      }
      return words.every((word) => label.includes(word));
    });
  };

  /** The archived row and the one to focus in its place once it is gone. */
  const leaving = useRef<{
    readonly key: RowKey;
    readonly next: RowKey | undefined;
  } | null>(null);
  useLayoutEffect(() => {
    const gone = leaving.current;
    const list = scroller.current;
    if (gone === null || list === null) return;
    const rows = rowsIn(list);
    if (rows.some((row) => row.dataset["treeRow"] === gone.key)) return;
    leaving.current = null;
    const focused = document.activeElement;
    if (focused !== null && focused !== document.body) return;
    rows.find((row) => row.dataset["treeRow"] === gone.next)?.focus();
  }, [explorer]);

  /**
   * Makes `changes`; `then` is what to say once the list shows all of them,
   * which it does at once for placements. When these fail after all, the
   * notice `before` stands again in place of `then`.
   */
  const run = (
    changes: readonly TreeChange[],
    then?: Outcome,
    before: Outcome | null = null,
  ) => {
    const [first, ...rest] = changes;
    if (changeTree === undefined || first === undefined) return;
    setProblem(null);
    const placed = changes.every(isPlacement);
    if (placed && then !== undefined) notify(then);
    void changeTree(first, ...rest).then(
      () => {
        if (!placed && then !== undefined) notify(then);
      },
      (error: unknown) => {
        leaving.current = null;
        // Not the notice of a later change.
        setOutcome((now) => (now === then ? before : now));
        setProblem({ error, explain: changeProblem });
      },
    );
  };

  /** Opens or closes a folder on all of the account's devices. */
  const fold = (folderId: number, open: boolean) => {
    const folder = explorer.folders.get(folderId);
    if (folder === undefined || (!open && closed.has(folderId))) return;
    if (!canChange || folder.closed === undefined) {
      foldHere(folderId, open);
      return;
    }
    const pressed = open ? closedAround(folderId) : [folder];
    setHere((now) => {
      const next = new Map(now);
      for (const { id } of pressed) next.delete(id);
      return next;
    });
    // One that only shows otherwise here is so for the account already.
    run(
      pressed.flatMap((each) =>
        each.closed === open
          ? { op: "fold" as const, id: each.id, closed: !open }
          : [],
      ),
    );
  };

  const organize = () => {
    if (changeTree === undefined || organizing) return;
    setOrganizing(true);
    setProblem(null);
    setOutcome(null);
    void changeTree({ op: "organize" }).then(
      (id) => {
        setOrganizing(false);
        notify(
          id === 0
            ? { text: () => t("roster.organize.none") }
            : {
                text: () => t("roster.organize.done"),
                undo: {
                  change: { op: "undo_organize", id },
                  shownMs: ORGANIZED_MS,
                  done: () => t("roster.organize.undone"),
                  problem: undoProblem,
                },
              },
        );
      },
      (error: unknown) => {
        setOrganizing(false);
        setProblem({ error, explain: organizeProblem });
      },
    );
  };

  const undo = ({
    change,
    done,
    problem: explain,
  }: NonNullable<Outcome["undo"]>) => {
    if (changeTree === undefined || undoing) return;
    // Also before the change itself was answered: they are sent in order.
    if (isPlacement(change)) {
      run([change], { text: done }, outcome);
      return;
    }
    setUndoing(true);
    setProblem(null);
    void changeTree(change).then(
      () => {
        setUndoing(false);
        notify({ text: done });
      },
      (error: unknown) => {
        setUndoing(false);
        setProblem({ error, explain });
      },
    );
  };

  /** Row `key` is about to leave the list; the focus goes to the next one. */
  const leave = (key: RowKey) => {
    const rows = scroller.current === null ? [] : rowsIn(scroller.current);
    const at = rows.findIndex((row) => row.dataset["treeRow"] === key);
    // The folder's list item contains its entire subtree.
    const branch = rows[at]?.closest("li");
    let after = at + 1;
    while (branch?.contains(rows[after] ?? null)) after += 1;
    const next = rows[after] ?? rows[at - 1];
    leaving.current = { key, next: next?.dataset["treeRow"] };
  };

  /** Archives an item shown at row `key`, `titled`, offering to undo it. */
  const archive = (
    kind: "chat" | "folder",
    id: number,
    titled: () => string,
    key: RowKey,
  ) => {
    leave(key);
    const change = { op: "archive", kind, id } as const;
    run([{ ...change, archived: true }], {
      text: () =>
        t(kind === "chat" ? "roster.archived.chat" : "roster.archived.folder", {
          title: titled(),
        }),
      undo: {
        change: { ...change, archived: false },
        shownMs: ARCHIVED_MS,
        done: () =>
          t(
            kind === "chat" ? "roster.restored.chat" : "roster.restored.folder",
            { title: titled() },
          ),
        problem: changeProblem,
      },
    });
  };
  const archiveChat = (chat: ChatRoom, key: RowKey) => {
    archive("chat", chat.id, () => chatTitle(chat, names), key);
  };

  /** Hides the chat at row `key`, offering to undo it, or shows it again. */
  const relist = (chat: ChatRoom, hidden: boolean, key: RowKey) => {
    // A search still finds it, so its row there stays.
    if (hidden && key === chatKey(chat.id)) leave(key);
    run([{ op: "hide", id: chat.id, hidden }], relistedOutcome(chat, hidden));
  };

  const rename = (kind: "chat" | "folder", id: number) => {
    setDialog({ op: "rename", kind, id });
  };

  /** How the chat `dialog` renames gets its name, where that has friends. */
  const sharedRename = (dialog: TreeDialog) => {
    if (dialog.op !== "rename" || dialog.kind !== "chat") return undefined;
    const chat = tree.chats.find(({ id }) => id === dialog.id);
    const room = chat?.room;
    if (chat === undefined || room === undefined) return undefined;
    return {
      blocked: renameBlocked(explorer.threadOf(chat)?.log),
      rename: async (title: string) => {
        await shared?.rename?.(room, title);
      },
    };
  };

  const togglePin = ({ id, pinned }: ChatRoom) => {
    run([{ op: "pin", id, pinned: !pinned }]);
  };

  // Only the chat on screen.
  const reading =
    canChange && readingId !== null
      ? tree.chats.find(({ id }) => id === readingId)
      : undefined;
  // A pin would show nowhere on one without a row.
  const changing =
    reading === undefined ? undefined : explorer.chats.get(reading.id);
  useWorkspaceShortcut(
    "pinChat",
    changing === undefined
      ? null
      : () => {
          togglePin(changing);
        },
  );
  useWorkspaceShortcut(
    "archiveChat",
    reading === undefined
      ? null
      : () => {
          archiveChat(reading, chatKey(reading.id));
          // The focus was not on its row and does not go to the next, which
          // the keys for the next chat would then move.
          if (scroller.current?.contains(document.activeElement) !== true) {
            leaving.current = null;
          }
        },
  );

  /** Moves a chat to the end of a folder, or with null out of all of them. */
  const moveTo = (item: ChatRoot, folderId: number | null) => {
    const folder = folderId === null ? null : explorer.folders.get(folderId);
    const changes = landingChanges(explorer, item, {
      section: folderId ?? "loose",
      beside: null,
      after: true,
    });
    if (folder === undefined || changes.length === 0) return;
    run(changes, {
      text: () => {
        const title = explorer.titleOf(item) ?? t("roster.move.thisItem");
        return folder === null
          ? t("roster.move.out", { title })
          : t("roster.move.into", { title, place: folder.title });
      },
    });
    if (folderId !== null) reveal(folderId);
  };

  const movingFrom =
    moving === null ? null : explorer.sectionOf({ kind: "chat", id: moving });
  /** Every folder in the order of the list, after the place outside them. */
  const moveTargets = (): readonly MoveTarget[] => {
    const within = (section: Section, around: string): readonly MoveTarget[] =>
      explorer.items(section).flatMap(({ kind, id }) => {
        const folder = kind === "folder" ? explorer.folders.get(id) : undefined;
        if (folder === undefined) return [];
        const label = `${around}${folder.title}`;
        return [{ id, label }, ...within(id, `${label} / `)];
      });
    return [
      { id: null, label: t("roster.move.outside") },
      ...within("loose", ""),
    ];
  };

  const rowActions = (
    chat: ChatRoom,
    key: RowKey,
    touch: boolean,
  ): ReturnType<RowActions> => {
    const actions = chatActions(chat, {
      rename: () => {
        rename("chat", chat.id);
      },
      move:
        explorer.folders.size > 0 &&
        explorer.sectionOf({ kind: "chat", id: chat.id }) !== null
          ? () => {
              setMoving(chat.id);
            }
          : undefined,
      togglePin: () => {
        togglePin(chat);
      },
      relist: () => {
        relist(chat, chat.hidden !== true, key);
      },
      archive: () => {
        archiveChat(chat, key);
      },
    });
    const pin = touch ? actions.findIndex(({ id }) => id === "pin") : -1;
    // Under a finger the pin comes first and nothing stands apart.
    return touch
      ? [
          ...actions.slice(Math.max(pin, 0), pin + 1),
          ...actions.filter((_, at) => at !== pin),
        ]
      : actions.map((action) =>
          action.id === "archive" ? { ...action, apart: true } : action,
        );
  };

  const folderActions =
    (folder: ChatFolder): RowActions =>
    (touch) => [
      ...(canStart
        ? [
            {
              label: t("roster.newChat"),
              icon: MessageCirclePlus,
              onSelect: onNewChat,
            },
          ]
        : []),
      {
        label: t("menu.rename"),
        icon: Pencil,
        onSelect: () => {
          rename("folder", folder.id);
        },
      },
      { label: t("roster.organize"), icon: Sparkles, onSelect: organize },
      {
        label: t("menu.archive"),
        icon: Archive,
        apart: !touch,
        onSelect: () => {
          archive(
            "folder",
            folder.id,
            () => folder.title,
            folderKey(folder.id),
          );
        },
      },
    ];

  const results = query.trim() === "" ? null : search(explorer, names, query);
  const drag = useTreeDrag({
    list: scroller,
    firstPin,
    explorer,
    canChange: canChange && results === null,
    closed,
    expand: reveal,
    apply: run,
    hold: (item, row) => {
      const chat = item.kind === "chat" && explorer.chats.get(item.id);
      const folder = item.kind === "folder" && explorer.folders.get(item.id);
      if (chat) {
        return quick.hold(
          row,
          () => rowActions(chat, itemKey(item), true),
          "start",
        );
      }
      if (folder) {
        return quick.hold(row, () => folderActions(folder)(true), "start");
      }
      return null;
    },
  });
  /** A list row's drag state and props. */
  const dragOf = (item: ChatRoot) => {
    const key = itemKey(item);
    return {
      mark: drag.over?.key === key ? drag.over.mark : undefined,
      source: drag.source === key,
      lifted: drag.lifted !== null && itemKey(drag.lifted) === key,
      drag: drag.bind(item),
    };
  };

  const openQuick = (event: QuickEvent, actions: RowActions) => {
    quick.open(event, () => actions("touches" in event), { lift: "start" });
  };

  const now: RowActs = {
    activate: (chat, section, mouseClick) => {
      if (
        section === null &&
        chat.id === selectedId &&
        !chat.pinned &&
        chat.folderId !== null &&
        explorer.folders.has(chat.folderId)
      )
        reveal(chat.folderId);
      if (mouseClick) onSelect(chat.id, true);
      else onSelect(chat.id);
    },
    quick: openQuick,
    actions: rowActions,
    rename: ({ id }) => {
      rename("chat", id);
    },
    archive: archiveChat,
    bind: drag.bind,
  };
  const latest = useRef(now);
  useLayoutEffect(() => {
    latest.current = now;
  });
  const [acts] = useState<RowActs>(() => ({
    activate: (...to) => {
      latest.current.activate(...to);
    },
    quick: (...to) => {
      latest.current.quick(...to);
    },
    actions: (...to) => latest.current.actions(...to),
    rename: (...to) => {
      latest.current.rename(...to);
    },
    archive: (...to) => {
      latest.current.archive(...to);
    },
    bind: (item) => latest.current.bind(item),
  }));

  const chatRow = (chat: ChatRoom, section: Section | null) => {
    const item: ChatRoot = { kind: "chat", id: chat.id };
    const key = itemKey(item);
    const listed = section !== null;
    return (
      <ChatRow
        key={key}
        chat={chat}
        thread={explorer.threadOf(chat)}
        section={section}
        under={listed && itemKey(explorer.headOf(item)) !== key}
        folder={
          listed || chat.folderId === null
            ? undefined
            : explorer.folders.get(chat.folderId)?.title
        }
        names={names}
        compact={compact}
        canChange={canChange}
        offline={engine.status === "offline"}
        summary={summaries.get(chat.id)}
        state={states.get(chat.id)}
        asking={asking.get(chat.id)}
        unread={chat.hidden ? undefined : unread.get(chat.id)}
        jobs={jobs.get(BigInt(chat.id))}
        current={chat.id === selectedId}
        mark={listed && drag.over?.key === key ? drag.over.mark : undefined}
        source={listed && drag.source === key}
        lifted={listed && drag.lifted !== null && itemKey(drag.lifted) === key}
        selectedRef={selectedRef}
        acts={acts}
      />
    );
  };

  /** Only a room in the ordered list has a tree item, never a search hit. */
  const roomRow = (thread: SharedThread, item?: ChatRoot) => {
    if (shared === undefined) return null;
    const { id, title, aside, unread, pending } = thread;
    const summary = plainPreview(thread.summary);
    const folder = roomFolder(id);
    return (
      <TreeRow
        key={`shared:${id}`}
        rowKey={item === undefined ? `shared:${id}` : itemKey(item)}
        parentKey={
          item !== undefined && folder !== undefined
            ? folderKey(folder.id)
            : undefined
        }
        title={title}
        aside={aside ?? (compact ? summary : undefined)}
        current={shared.selected === id}
        selectedRef={selectedRef}
        unread={unread}
        state={pending ? "asking" : "idle"}
        description={
          item === undefined && folder !== undefined
            ? `${summary}. ${t("roster.folder.in", { folder: folder.title })}`
            : summary
        }
        details={compact ? undefined : { preview: summary, createdAtMs: 0 }}
        icon={<ThreadAvatar thread={thread} list large={!compact} />}
        {...(item === undefined ? {} : dragOf(item))}
        onActivate={(mouseClick) => {
          openRoom(id, mouseClick);
        }}
        onQuick={openQuick}
      />
    );
  };

  /** The copy of an item's row that follows the pointer or finger. */
  const liftedRow = (item: ChatRoot) => {
    if (item.kind === "folder") {
      const folder = explorer.folders.get(item.id);
      return folder === undefined ? null : (
        <LiftedRow
          ref={drag.cardRef}
          icon={
            <span className="flex h-6 w-6 items-center justify-center">
              <Folder
                aria-hidden="true"
                className="size-4 text-muted-foreground"
              />
            </span>
          }
          title={folder.title}
        />
      );
    }
    if (item.kind === "room") {
      const thread = explorer.rooms.get(item.id);
      return thread === undefined ? null : (
        <LiftedRow
          ref={drag.cardRef}
          icon={<ThreadAvatar thread={thread} list large={!compact} />}
          title={thread.title}
          detail={(compact ? thread.aside : undefined) ?? thread.summary}
        />
      );
    }
    const chat = explorer.chats.get(item.id);
    if (chat === undefined) return null;
    const thread = explorer.threadOf(chat);
    const { heading, aside } =
      thread === undefined
        ? chatLabel(chat, names)
        : { heading: thread.title, aside: thread.aside };
    const details = compact ? undefined : summaries.get(chat.id);
    return (
      <LiftedRow
        ref={drag.cardRef}
        icon={
          thread === undefined ? (
            <ChatAvatar {...recipients(chat, names)} list large={!compact} />
          ) : (
            <ThreadAvatar thread={thread} list large={!compact} />
          )
        }
        title={heading}
        detail={
          details === undefined
            ? aside
            : (details.preview ?? t("roster.noMessages"))
        }
      />
    );
  };

  const folderRow = (folder: ChatFolder) => {
    const key = folderKey(folder.id);
    const open = !closed.has(folder.id);
    const children = explorer.items(folder.id);
    return (
      <TreeRow
        key={key}
        rowKey={key}
        parentKey={
          folder.parentId === undefined ? undefined : folderKey(folder.parentId)
        }
        title={folder.title}
        icon={open ? null : <FolderFaces faces={faces.get(folder.id) ?? []} />}
        compact={compact}
        expanded={open}
        holdsCurrent={!open && around.has(folder.id)}
        unread={totals.unread.get(folder.id)}
        jobs={open ? undefined : totals.jobs.get(folder.id)}
        busy={open ? undefined : explorer.busy.get(folder.id)}
        {...dragOf({ kind: "folder", id: folder.id })}
        actions={canChange ? folderActions(folder) : undefined}
        groupLabel={t("roster.folder.contents", { folder: folder.title })}
        onActivate={() => {
          fold(folder.id, !open);
        }}
        onQuick={openQuick}
        onRename={
          canChange
            ? () => {
                rename("folder", folder.id);
              }
            : undefined
        }
      >
        {open ? (
          children.length === 0 ? (
            <li
              data-drop-into={key}
              className="
                roster-note text-xs text-muted-foreground
                max-lg:text-base
              "
            >
              {tree.chats.some(
                (chat) =>
                  chat.folderId === folder.id && explorer.chats.has(chat.id),
              )
                ? t("roster.folder.pinned")
                : t("roster.folder.empty")}
            </li>
          ) : (
            rowsOf(folder.id, children)
          )
        ) : null}
      </TreeRow>
    );
  };

  const itemRow = (item: ChatRoot, section: Section) => {
    if (item.kind === "folder") {
      const folder = explorer.folders.get(item.id);
      return folder === undefined ? null : folderRow(folder);
    }
    if (item.kind === "room") {
      const thread = explorer.rooms.get(item.id);
      return thread === undefined ? null : roomRow(thread, item);
    }
    const chat = explorer.chats.get(item.id);
    return chat === undefined ? null : chatRow(chat, section);
  };

  /** The rows of a section, in their order. */
  const rowsOf = (section: Section, items = explorer.items(section)) =>
    items.map((item) => itemRow(item, section));

  /**
   * Where the `unmapped` rooms show among `roots` until the tree catches up:
   * before the first chat.
   */
  const unmappedAt = (roots: readonly ChatRoot[]) => {
    const firstChat = roots.findIndex((item) => item.kind !== "folder");
    return firstChat < 0 ? roots.length : firstChat;
  };

  /**
   * The rows outside any folder, chats and folders in the order the user gave
   * them.
   */
  const looseRows = (roots: readonly ChatRoot[]) => {
    const rows = rowsOf("loose", roots);
    if (unmapped !== undefined) {
      rows.splice(
        unmappedAt(roots),
        0,
        ...Array.from(unmapped.values(), (thread) => roomRow(thread)),
      );
    }
    return rows;
  };

  // The desktop panel owns its query. Opening it reads the latest drafts,
  // including edits that did not need to render the workspace or this list.
  const find = (text: string): readonly SearchPlace[] => {
    const places: SearchPlace[] = [];
    const to = drafts?.newChat() ?? null;
    if (to !== null) {
      const detail = namesOf(to, names);
      const title = t("roster.newChat");
      const label = searchKey(`${title}\n${detail}`);
      if (
        searchKey(text)
          .split(/\s+/u)
          .every((word) => label.includes(word))
      ) {
        places.push({
          key: `chat:${newChatPage(to)}`,
          kind: "draft",
          title,
          detail,
          unread: 0,
          draft: true,
          open: onNewChat,
        });
      }
    }
    for (const thread of matchingThreads(text)) {
      const folder = roomFolder(thread.id);
      const detail = [thread.aside, folder?.title].filter(Boolean).join(" · ");
      places.push({
        key: `chat:shared/${thread.id}`,
        title: thread.title,
        ...(detail === "" ? {} : { detail }),
        kind: "shared",
        thread,
        unread: thread.unread,
        draft: false,
        open: (mouseClick) => {
          openRoom(thread.id, mouseClick);
        },
      });
    }
    for (const chat of search(
      explorer,
      names,
      text.trim() === "" ? null : text,
    )) {
      const thread = explorer.threadOf(chat);
      const { heading, aside } =
        thread === undefined
          ? chatLabel(chat, names)
          : { heading: thread.title, aside: thread.aside };
      const folder =
        chat.folderId === null
          ? undefined
          : explorer.folders.get(chat.folderId);
      const detail = [aside, folder?.title].filter(Boolean).join(" · ");
      places.push({
        // As the address has it, which the recent pages go by.
        key: `chat:${chat.room === undefined ? String(chat.id) : `shared/${chat.room}`}`,
        ...(thread === undefined
          ? { kind: chat.members.length === 0 ? "chat" : "group" }
          : { kind: "shared", thread }),
        title: heading,
        ...(detail === "" ? {} : { detail }),
        unread: chat.hidden ? 0 : (unread.get(chat.id) ?? 0),
        draft: drafts?.has(chat.id) ?? false,
        hidden: chat.hidden === true,
        open: (mouseClick) => {
          if (chat.id === selectedId && folder !== undefined && !chat.pinned)
            reveal(folder.id);
          onSelect(chat.id, mouseClick);
        },
      });
    }
    return places;
  };

  /** A found message, or null when its chat cannot be opened from here. */
  const messageOf = (hit: MessageHit): FoundMessage | null => {
    const chat =
      explorer.chats.get(hit.sessionId) ?? explorer.hidden.get(hit.sessionId);
    if (chat === undefined) return null;
    const thread = explorer.threadOf(chat);
    return {
      key: `message:${String(hit.cursor)}`,
      title: thread?.title ?? chatTitle(chat, names),
      speaker:
        hit.role === "post"
          ? postSpeaker(thread?.log, hit)
          : hit.role === "user"
            ? t("roster.you")
            : (names.get(hit.botId) ?? t("roster.unknownBot")),
      hidden: chat.hidden === true,
      createdAtMs: hit.createdAtMs,
      snippet: startWithChatTitles(hit.snippet),
      open: () => {
        onSelectMessage(chat.id, hit.cursor);
      },
    };
  };
  const foundMessages = messages.hits.flatMap((hit) => messageOf(hit) ?? []);

  const sharedResults = results === null ? NO_THREADS : matchingThreads(query);

  /**
   * The IDs of the chats and shared rooms from the first row to the last,
   * without those in the `closed` folders.
   */
  const inOrder = (
    closed: ReadonlySet<number>,
  ): readonly (number | string)[] => {
    const ids = (items: readonly ChatRoot[]) =>
      Array.from(chatsAmong(explorer, items, closed)).flatMap(({ kind, id }) =>
        kind === "room" ? (explorer.rooms.get(id)?.id ?? []) : id,
      );
    const roots = explorer.items("loose");
    const at = unmappedAt(roots);
    return [
      ...ids(explorer.items("pinned")),
      ...ids(roots.slice(0, at)),
      ...(unmapped === undefined ? [] : unmapped.keys()),
      ...ids(roots.slice(at)),
    ];
  };
  /** The rows of chats that show now, also of a search on a narrow screen. */
  const listed = () =>
    results === null
      ? inOrder(closed)
      : [...sharedResults, ...results].map(({ id }) => id);
  /** As a mouse click on its row does, which puts the caret in the chat. */
  const openListed = (id: number | string) => {
    if (typeof id === "number") onSelect(id, true);
    else openRoom(id, true);
  };
  /**
   * Opens the nearest `wanted` one of `order` below the open chat, or with
   * `by` -1 above it, around the ends; without an open one from the end.
   */
  const openNext = (
    by: 1 | -1,
    order: readonly (number | string)[],
    wanted: (id: number | string) => boolean,
  ) => {
    const open = selected === null ? -1 : order.indexOf(selected);
    const from = open < 0 && by < 0 ? 0 : open;
    for (let step = 1; step <= order.length; step += 1) {
      const id = order.at((from + by * step) % order.length);
      if (id !== undefined && id !== selected && wanted(id)) {
        openListed(id);
        return;
      }
    }
  };
  const openBeside = (by: 1 | -1) => () => {
    const rows = new Set(listed());
    // From the place of an open chat whose folder is closed, too.
    openNext(by, results === null ? inOrder(NO_FOLDERS) : [...rows], (id) =>
      rows.has(id),
    );
  };
  const anyChat = explorer.chats.size + threads.length > 0;
  useWorkspaceShortcut("previousChat", anyChat ? openBeside(-1) : null);
  useWorkspaceShortcut("nextChat", anyChat ? openBeside(1) : null);
  useWorkspaceShortcut(
    "numberedChat",
    anyChat
      ? (digit) => {
          const id = listed()[digit - 1];
          if (id !== undefined) openListed(id);
        }
      : null,
  );
  const unreadRooms = threads.filter((thread) => thread.unread > 0);
  useWorkspaceShortcut(
    "nextUnread",
    unread.size + unreadRooms.length > 0
      ? () => {
          openNext(1, inOrder(NO_FOLDERS), (id) =>
            typeof id === "number"
              ? unread.has(id)
              : unreadRooms.some((thread) => thread.id === id),
          );
        }
      : null,
  );

  const titleHits = sharedResults.length > 0 || (results?.length ?? 0) > 0;
  const note = searchNote(messages, titleHits, foundMessages.length);
  const pinned = results === null ? rowsOf("pinned") : [];
  const roots = explorer.items("loose");
  const loose = results === null ? looseRows(roots) : [];
  const pinning = drag.pinTarget === true;
  const unpinning = drag.pinTarget === false;
  /**
   * Ends the pinned chats, from edge to edge of what the rows hold; stronger
   * while a chat is dragged. Drags pass through to the area it lies in.
   */
  const pinDivider = (
    <div
      role="separator"
      aria-label={t("roster.pinnedChats")}
      className={cn(
        `
          pointer-events-none absolute pin-divider bottom-0 border-t
          transition-colors duration-100 ease-standard
        `,
        drag.pinTarget !== null
          ? "border-ring"
          : drag.draggingChat
            ? "border-ring/50"
            : "border-border",
      )}
    />
  );

  // Cover the search while dragging a first pin.
  const pinDrop =
    drag.draggingChat && results === null && pinned.length === 0 ? (
      <div
        className="
          absolute -inset-x-1 -top-1 -bottom-2 flex bg-sidebar
          motion-safe:animate-fade-in
        "
      >
        <h3
          ref={firstPin}
          {...drag.bindPin(true)}
          className={cn(
            `
              flex flex-1 items-center rounded-t-md px-2 text-xs font-medium
              transition-colors duration-100 ease-standard
              max-lg:text-base
            `,
            pinning ? "bg-muted text-foreground" : "text-muted-foreground",
          )}
        >
          {t("roster.pinned")}
        </h3>
        {pinDivider}
      </div>
    ) : null;

  // On phones keep the trigger early in the tab order, but lay it over the
  // last 4rem of the scroller. A notice below it takes its own height.
  const newChat = (
    <Tooltip
      label={t("roster.newChat")}
      shortcut={shortcuts.label("newChat")}
      align={wide ? "start" : "end"}
      placement={wide ? "below" : "above"}
      stacked
      className={cn(
        wide
          ? "shrink-0"
          : "z-sticky order-1 -mt-16 mr-4 mb-4 h-12 shrink-0 self-end",
        !wide && drag.dragging && "pointer-events-none",
      )}
    >
      {(trigger) => (
        <Button
          {...trigger}
          variant={wide ? "ghost" : "default"}
          size={wide ? "icon" : "md"}
          aria-keyshortcuts={shortcuts.aria("newChat")}
          disabled={!canStart}
          onClick={onNewChat}
          className={cn(
            wide
              ? `
                bg-sidebar-raised
                hover:bg-secondary
              `
              : "rounded-full text-base shadow-md",
          )}
        >
          <MessageSquarePlus aria-hidden="true" className="size-4" />
          {wide ? null : t("roster.newChat")}
        </Button>
      )}
    </Tooltip>
  );

  const newFolder = () => {
    setDialog({ op: "folder" });
  };
  const searchKeys = shortcuts.label("searchChats");

  return (
    <nav
      aria-label={t("roster.chats")}
      className="
        relative flex flex-1 flex-col
        lg:min-h-0
      "
    >
      {/* Outside the scrolling part, with room for its focus outline. */}
      <div
        className="
          flex shrink-0 flex-col gap-1 px-3 titlebar-pt-2 pb-2
          lg:gap-2 lg:rail-gap
          sm:max-lg:pointer-coarse:phone-stage:flex-row
          sm:max-lg:pointer-coarse:phone-stage:flex-wrap
          sm:max-lg:pointer-coarse:phone-stage:items-center
        "
      >
        {wide ? null : (
          <div
            className="
              flex min-h-12 items-center pl-1
              sm:max-lg:pointer-coarse:phone-stage:w-3/5
            "
          >
            {/* Let Organize borrow the title's space. */}
            <h2
              className="
                flex h-8 min-w-0 flex-1 flex-wrap content-start overflow-hidden
                text-2xl font-semibold tracking-tight
                before:h-8 before:w-0
              "
            >
              <span className="pr-2">{t("roster.chats")}</span>
            </h2>
            <div className="relative flex shrink-0 items-center">
              <OrganizeButton
                busy={organizing}
                disabled={!canChange}
                onOrganize={organize}
              />
              <Button
                variant="ghost"
                size="icon"
                aria-label={t("roster.newBot")}
                title={t("roster.newBot")}
                data-new-bot=""
                disabled={!online}
                onClick={onCreateBot}
                className="rounded-md"
              >
                <BotPlus aria-hidden="true" className="size-4" />
              </Button>
              <Button
                variant="ghost"
                size="icon"
                aria-label={t("roster.folder.new")}
                title={t("roster.folder.new")}
                disabled={!canChange}
                onClick={newFolder}
                className="rounded-md"
              >
                <FolderPlus aria-hidden="true" className="size-4" />
              </Button>
              <ChatListOptions compact={compact} onCompactChange={setCompact} />
            </div>
          </div>
        )}
        {/* The search keeps its place in here on any screen, and with it the
            pages Back and Forward know of. */}
        <div
          className={cn(
            wide
              ? "relative z-overlay flex min-w-0 items-center rail-row"
              : "contents",
          )}
        >
          {wide ? <h2 className="sr-only">{t("roster.chats")}</h2> : null}
          <WorkspaceHistory
            admin={shared?.admin === true}
            bar={navigationBar}
            chats={explorer.chats}
            threads={shared?.threads}
            names={names}
            searchRef={searchRef}
            find={find}
            searchMessages={searchMessages}
            messageOf={messageOf}
            request={request}
          >
            <div
              className="
                relative flex min-w-0 items-center
                sm:max-lg:pointer-coarse:phone-stage:flex-1
              "
            >
              <Search
                aria-hidden="true"
                className="
                  pointer-events-none absolute left-3 size-5
                  text-muted-foreground
                "
              />
              <LiveSearchInput
                ref={searchRef}
                aria-label={t("roster.search")}
                aria-keyshortcuts={shortcuts.aria("searchChats")}
                data-workspace-shortcuts=""
                placeholder={t("roster.search")}
                value={query}
                onChange={(event) => {
                  searchFor(event.target.value);
                }}
                className={cn(
                  "rounded-xl bg-sidebar-raised pl-10",
                  query === "" &&
                    `
                      pr-12
                      pointer-coarse:pr-3
                    `,
                )}
              />
              {query === "" && searchKeys !== undefined ? (
                <kbd
                  aria-hidden="true"
                  className="
                    pointer-events-none absolute right-2 font-sans text-xs
                    text-muted-foreground
                    pointer-coarse:hidden
                  "
                >
                  {searchKeys}
                </kbd>
              ) : null}
              {pinDrop}
            </div>
          </WorkspaceHistory>
          {wide ? (
            <>
              {newChat}
              <Tooltip label={t("roster.newBot")} align="end" placement="below">
                {(trigger) => (
                  <Button
                    {...trigger}
                    variant="ghost"
                    size="icon"
                    data-new-bot=""
                    disabled={!online}
                    onClick={onCreateBot}
                    className="
                      bg-sidebar-raised
                      hover:bg-secondary
                    "
                  >
                    <BotPlus aria-hidden="true" className="size-4" />
                  </Button>
                )}
              </Tooltip>
              {pinDrop}
            </>
          ) : null}
        </div>
        {problem === null ? null : (
          <div
            className="
              flex w-full min-w-0 items-start gap-2 rounded-xl bg-accent py-1
              pr-1 pl-3 text-xs text-foreground shadow-sm
              motion-safe:animate-fade-in
              max-lg:text-base
            "
          >
            <CircleAlert
              aria-hidden="true"
              className="my-2 size-4 shrink-0 text-destructive"
            />
            <p role="alert" className="min-w-0 flex-1 py-2 wrap-break-word">
              {problem.explain(problem.error)}
            </p>
            <Button
              variant="ghost"
              size="icon"
              aria-label={t("roster.dismissError")}
              title={t("roster.dismissError")}
              onClick={() => {
                setProblem(null);
              }}
            >
              <X aria-hidden="true" className="size-4" />
            </Button>
          </div>
        )}
      </div>
      {wide ? null : newChat}
      {/* Count the floating button's clearance outside the minimum row
          space, even when the keyboard leaves the whole pane scrolling. */}
      <div
        ref={scroller}
        className={cn(
          `
            flex min-h-20 grow basis-0 roster-scroll flex-col overflow-y-auto
            lg:min-h-0
          `,
          !wide
            ? "box-content scroll-pb-20 pb-20"
            : outcome === null
              ? "rail-fade"
              : "scroll-pb-16 pb-16",
        )}
      >
        <Slot name="above" />
        {results === null && <Slot name="critical" />}
        <div
          className={cn(
            "flex flex-1 flex-col px-2 pt-1",
            // The tree's free space, which takes drops, stands in for it.
            results !== null && "pb-3",
          )}
          onKeyDown={(event) => {
            treeKeys(event, fold);
          }}
        >
          {results !== null ? (
            <>
              {titleHits ? (
                <ul
                  aria-label={t("roster.search.results")}
                  className="flex flex-col"
                >
                  {sharedResults.map((thread) => roomRow(thread))}
                  {results.map((chat) => chatRow(chat, null))}
                </ul>
              ) : null}
              <MessageRows
                search={messages}
                messages={foundMessages}
                words={queryWords(query)}
              />
              {note === null ? null : (
                <p
                  role="status"
                  className="
                    px-3 py-2 text-sm text-muted-foreground
                    max-lg:text-lg
                  "
                >
                  {note}
                </p>
              )}
            </>
          ) : (
            <>
              {/* Each side of the line lights up as a whole. The areas that
                  take a drop by the line touch the rows and each other. */}
              {pinned.length === 0 ? null : (
                <div
                  className={cn(
                    `
                      shrink-0 rounded-t-md transition-colors duration-100
                      ease-standard
                    `,
                    pinning && "bg-muted",
                  )}
                >
                  <section aria-label={t("roster.pinned")}>
                    <h3
                      {...drag.bindPin(true)}
                      className={cn(
                        `
                          roster-label text-xs font-medium
                          max-lg:text-base
                        `,
                        pinning ? "text-foreground" : "text-muted-foreground",
                      )}
                    >
                      {t("roster.pinned")}
                    </h3>
                    <ul
                      aria-label={t("roster.pinnedChats")}
                      className="flex flex-col"
                    >
                      {pinned}
                    </ul>
                  </section>
                  {/* This half and the next make the gap around the line.
                      With nothing below, only a drag needs it. */}
                  <div
                    {...drag.bindPin(true)}
                    data-pin-strip=""
                    className="relative pin-strip"
                  >
                    {loose.length > 0 || drag.draggingChat ? pinDivider : null}
                  </div>
                </div>
              )}
              <div
                className={cn(
                  `
                    flex shrink-0 grow flex-col rounded-b-md transition-colors
                    duration-100 ease-standard
                  `,
                  unpinning && "bg-muted",
                )}
              >
                {pinned.length === 0 ? null : (
                  <div
                    {...drag.bindPin(false)}
                    data-pin-strip=""
                    className="pin-strip shrink-0"
                  />
                )}
                {loose.length > 0 ? (
                  <ul
                    aria-label={t("roster.unpinnedChats")}
                    className="flex flex-col"
                  >
                    {loose}
                  </ul>
                ) : pinned.length > 0 || !online || !loaded ? null : (
                  <p
                    className="
                      px-3 py-2 text-sm text-muted-foreground
                      max-lg:text-lg
                    "
                  >
                    {t(bots.length === 0 ? "roster.noBots" : "roster.noChats")}
                  </p>
                )}
                {/* With no loose row to drop beside, a full list makes room
                    at its end, which shifts no row. */}
                <div
                  {...drag.bindPin(false)}
                  className={cn(
                    "grow",
                    drag.draggingChat && roots.length === 0
                      ? "min-h-12"
                      : "min-h-3",
                  )}
                />
              </div>
            </>
          )}
        </div>
        <Slot name="below" />
      </div>
      <div
        className="
          relative shrink-0
          max-lg:order-2
        "
      >
        {/* Always mounted so its next text is announced. Only the desktop
            notice floats over rows, above the one for an update; a dragged
            row passes through it. */}
        <div
          onPointerEnter={(event) => {
            if (event.pointerType !== "touch") setHoveredNotice(outcome);
          }}
          onPointerLeave={(event) => {
            if (event.pointerType !== "touch") setHoveredNotice(null);
          }}
          onFocus={(event) => {
            if (
              !(event.relatedTarget instanceof Node) ||
              !event.currentTarget.contains(event.relatedTarget)
            ) {
              setFocusedNotice(outcome);
            }
          }}
          onBlur={(event) => {
            if (
              !(event.relatedTarget instanceof Node) ||
              !event.currentTarget.contains(event.relatedTarget)
            ) {
              setFocusedNotice(null);
            }
          }}
          className={cn(
            outcome === null
              ? "sr-only"
              : `
                z-sticky flex items-center gap-1 overflow-hidden rounded-full
                bg-popover py-0.5 pr-0.5 pl-3 text-xs text-foreground shadow-md
                motion-safe:animate-rise-in
                max-lg:relative max-lg:mx-3 max-lg:mb-2 max-lg:text-base
                lg:absolute lg:inset-x-3 lg:bottom-2
              `,
            drag.dragging && "pointer-events-none",
          )}
        >
          <p
            role="status"
            className="
              min-w-0 flex-1
              max-lg:line-clamp-2 max-lg:wrap-anywhere
              lg:truncate
            "
          >
            {outcome === null ? null : (
              <span title={outcome.text()}>{outcome.text()}</span>
            )}
          </p>
          {outcome?.undo === undefined ? null : (
            <span
              key={noticeId}
              ref={noticeStrip}
              aria-hidden="true"
              className="
                absolute inset-x-0 bottom-0 h-0.5 undo-notice-progress
                bg-primary
              "
            />
          )}
          {outcome === null ? null : (
            <>
              {outcome.undo === undefined ? null : (
                <Button
                  variant="ghost"
                  size="sm"
                  disabled={!canChange || undoing}
                  onClick={() => {
                    if (outcome.undo !== undefined) undo(outcome.undo);
                  }}
                  className="
                    rounded-full px-2 text-foreground
                    max-lg:text-base
                  "
                >
                  {t("roster.undo")}
                </Button>
              )}
              <Button
                variant="ghost"
                size="icon"
                aria-label={t("roster.dismiss")}
                title={t("roster.dismiss")}
                onClick={() => {
                  setOutcome(null);
                }}
              >
                <X aria-hidden="true" className="size-4" />
              </Button>
            </>
          )}
        </div>
      </div>
      <Slot name="update" />
      <p role="status" className="sr-only">
        {drag.announcement}
      </p>
      <RowGlide
        list={scroller}
        explorer={explorer}
        lifted={drag.lifted === null ? null : itemKey(drag.lifted)}
      />
      {drag.lifted === null ? null : liftedRow(drag.lifted)}
      {optionsBar === undefined || optionsBar === null
        ? null
        : createPortal(
            <>
              <ChatListOptions
                compact={compact}
                onCompactChange={setCompact}
                busy={organizing}
                actions={(close) =>
                  canChange ? (
                    <>
                      {organizing ? null : (
                        <OrganizeOption
                          onOrganize={() => {
                            close();
                            organize();
                          }}
                        />
                      )}
                      <ListOption
                        icon={FolderPlus}
                        onClick={() => {
                          close();
                          newFolder();
                        }}
                      >
                        {t("roster.folder.new")}
                      </ListOption>
                    </>
                  ) : null
                }
              />
              <p role="status" className="sr-only">
                {organizing ? t("roster.organize.busy") : null}
              </p>
            </>,
            optionsBar,
          )}
      {quick.menu}
      <DialogExit>
        {dialog === null ? null : (
          <TreeDialogs
            dialog={dialog}
            engine={engine}
            tree={tree}
            shared={sharedRename(dialog)}
            onClose={() => {
              setDialog(null);
            }}
          />
        )}
      </DialogExit>
      <DialogExit>
        {movingFrom === null || moving === null ? null : (
          <MoveDialog
            targets={moveTargets()}
            current={
              movingFrom === "loose"
                ? null
                : movingFrom === "pinned"
                  ? undefined
                  : movingFrom
            }
            onMove={(folderId) => {
              moveTo({ kind: "chat", id: moving }, folderId);
            }}
            onClose={() => {
              setMoving(null);
            }}
          />
        )}
      </DialogExit>
    </nav>
  );
});
