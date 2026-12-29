import {
  Archive,
  BotPlus,
  CircleAlert,
  Folder,
  FolderOpen,
  FolderPlus,
  MessageSquare,
  MessageSquarePlus,
  Pencil,
  Pin,
  PinOff,
  Plus,
  Search,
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
  type ReactElement,
  type ReactNode,
  type Ref,
} from "react";

import { Kept } from "../chat/kept";
import { useLocalAction } from "../chat/manageLocal";
import { namesOf, type Recipients } from "../chat/recipients";
import {
  NEW_CHAT_TITLE,
  type ChatFolder,
  type ChatRoom,
  type ChatRoot,
  type ChatTree,
  type Engine,
  type TreeChange,
} from "../connection";
import { ThreadAvatar } from "../people/ThreadAvatar";
import type { SharedThread } from "../people/threads";
import { CroffleMark } from "../shell/CroffleMark";
import { newChatPage } from "../shell/navigation";
import {
  Button,
  cn,
  DialogExit,
  LiveSearchInput,
  shortcutAria,
  shortcutLabel,
  Tooltip,
  useQuickActions,
  useWorkspaceShortcut,
  type QuickAction,
} from "../../ui";
import { ChatAvatar } from "./ChatAvatar";
import { ChatListOptions } from "./ChatListOptions";
import { OrganizeButton } from "./OrganizeButton";
import { RowGlide } from "./RowGlide";
import {
  explore,
  folderChain,
  folderKey,
  itemKey,
  keyItem,
  recipients,
  search,
  type ChatState,
  type RowKey,
  type Section,
} from "./explorer";
import { summarize, Summaries, type ChatSummary } from "./summary";
import {
  changeProblem,
  organizeProblem,
  searchKey,
  undoProblem,
} from "./TreeDialogModel";
import { TreeDialogs, type TreeDialog } from "./TreeDialogs";
import { LiftedRow, TreeRow, type QuickEvent } from "./TreeRow";
import { useCompactChats } from "./useCompactChats";
import { useTreeDrag, type Mark, type TreeDragProps } from "./useTreeDrag";
import { useUnread, useUnreadBadge } from "./useUnread";
import { WorkspaceHistory } from "./WorkspaceHistory";
import type { SearchPlace } from "./WorkspaceSearch";

/** How long a notice stays that leaves nothing to do. */
const BRIEF_MS = 3000;
/** How long one with "Undo" stays; matches its strip in tokens.css. */
const UNDO_MS = 6000;

const NO_CHATS: ReadonlySet<number> = new Set();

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

/** What the last change did, and how to take it back. */
interface Outcome {
  readonly text: string;
  readonly undo?: {
    readonly change: TreeChange;
    /** What to say once it is undone. */
    readonly done: string;
    readonly problem: (error: unknown) => string;
  };
}

/** The rows under `list`, in the order shown. */
function rowsIn(list: HTMLElement): HTMLElement[] {
  return Array.from(list.querySelectorAll<HTMLElement>("[data-tree-row]"));
}

/** Moves focus between rows the way a file tree does. */
function treeKeys(
  event: KeyboardEvent<HTMLElement>,
  toggle: (folderId: number, open: boolean) => void,
) {
  // A key the row already used, such as a reorder, moves no focus.
  if (event.defaultPrevented) return;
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
      if (expanded === "false" && item !== null) toggle(item.id, true);
      else if (
        expanded === "true" &&
        rows[index + 1]?.dataset["treeParent"] === row.dataset["treeRow"]
      )
        next = rows[index + 1];
      break;
    case "ArrowLeft":
      if (expanded === "true" && item !== null) toggle(item.id, false);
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

interface RosterRooms {
  readonly threads: readonly SharedThread[];
  readonly selected: string | null;
  readonly hasFriends: boolean;
  readonly admin: boolean;
  readonly open: (id: string, focusComposer?: boolean) => void;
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
  /** The chats where a bot's question waits for an answer. */
  readonly asking?: ReadonlySet<number> | undefined;
  /** Receives the open chat's row, to return focus to it. */
  readonly selectedRef: Ref<HTMLButtonElement>;
  /** Receives the search field, for the shortcut that focuses it. */
  readonly searchRef: Ref<HTMLInputElement>;
  /** Absent on narrow screens; null until the desktop bar has mounted. */
  readonly navigationBar?: HTMLDivElement | null | undefined;
  /** Read at search time, without exposing unsent messages to the list. */
  readonly drafts?: {
    readonly has: (id: number) => boolean;
    readonly newChat: () => Recipients | null;
  };
  readonly onSelect: (id: number, focusComposer?: boolean) => void;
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
type ListEngine = Pick<Engine, "status" | "bots" | "changeTree" | "refresh"> & {
  /** The chat tree has loaded. */
  readonly hasTree: boolean;
};

/** What the list shows of the log, and nothing else that comes with it. */
interface ListProps extends Omit<
  RosterProps,
  "engine" | "readingId" | "asking" | "above" | "critical" | "below"
> {
  readonly engine: ListEngine;
  readonly unread: ReadonlyMap<number, number>;
  readonly summaries: ReadonlyMap<number, ChatSummary>;
  readonly states: ReadonlyMap<number, ChatState>;
}

/** What the caller scrolls along with the list, new with each event. */
type Slots = Pick<RosterProps, "above" | "critical" | "below">;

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
 *
 * "New chat", also by its shortcut, asks the caller to open a draft, and
 * "New bot" to create a bot; nothing is created here.
 * "Organize", pressed again to confirm, lets the engine sort loose chats into
 * folders by topic and put folders first at every level. It and archiving
 * can be undone from the notice they leave at the bottom of the list;
 * that no chats were related goes away by itself.
 * Rows open chats; their actions rename, pin, and archive.
 * Dragging reorders rows and moves chats, shared rooms and folders.
 * Only private chats can be pinned or unpinned. See `useTreeDrag`.
 * A line ends the pinned chats: a chat
 * dropped just above it or on their heading is pinned, one dropped just
 * below it or on the free space under the list unpinned, and neither moves
 * otherwise. With nothing pinned, the heading and line show only during a
 * chat's drag, over the search field so that no row shifts under the
 * pointer. Which folders are collapsed lives in this page only.
 *
 * Compact Mode, in the menu beside the top actions, keeps every chat on one
 * line.
 * Off, a chat's row also shows its latest message and when it came. Both
 * count the messages that arrived unread since the page loaded.
 *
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
  asking = NO_CHATS,
  drafts,
  onSelect,
  onNewChat,
  onCreateBot,
  onReveal,
  above,
  critical,
  below,
  ...rest
}: RosterProps) {
  const { status, bots, events, deviceId, changeTree, refresh } = engine;
  const hasTree = engine.tree !== undefined;
  const unread = useUnread(engine, readingId);
  const [last] = useState(() => ({
    summaries: new Summaries(),
    states: new Kept<ReadonlyMap<number, ChatState>>(),
  }));
  const summaries = useMemo(
    () => summarize(events, tree.chats, bots, { deviceId }, last.summaries),
    [events, tree.chats, bots, deviceId, last],
  );
  const states = useMemo(() => {
    const shown = new Map<number, ChatState>();
    for (const [id, { state }] of summaries) {
      shown.set(id, asking.has(id) && state !== "waiting" ? "asking" : state);
    }
    return last.states.of(shown);
  }, [summaries, asking, last]);

  // The caller renders with each event and makes these anew. They act as it
  // last rendered, without the list having to render for that.
  const latest = useRef({
    drafts,
    open: shared?.open,
    onSelect,
    onNewChat,
    onCreateBot,
    onReveal,
  });
  useLayoutEffect(() => {
    latest.current = {
      drafts,
      open: shared?.open,
      onSelect,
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
    onSelect: (...to: Parameters<RosterProps["onSelect"]>) => {
      latest.current.onSelect(...to);
    },
    onNewChat: () => {
      latest.current.onNewChat();
    },
    onCreateBot: () => {
      latest.current.onCreateBot();
    },
    onReveal: () => latest.current.onReveal?.(),
  }));
  const { open, ...actions } = handlers;
  const known = shared !== undefined;
  const threads = shared?.threads ?? NO_THREADS;
  const selected = shared?.selected ?? null;
  const hasFriends = shared?.hasFriends === true;
  const admin = shared?.admin === true;
  const rooms = useMemo(
    () => (known ? { threads, selected, hasFriends, admin, open } : undefined),
    [known, threads, selected, hasFriends, admin, open],
  );
  const source = useMemo<ListEngine>(
    () => ({
      status,
      bots,
      refresh,
      hasTree,
      ...(changeTree === undefined ? {} : { changeTree }),
    }),
    [status, bots, refresh, hasTree, changeTree],
  );
  return (
    <SlotsContext value={{ above, critical, below }}>
      <RosterList
        {...rest}
        {...actions}
        engine={source}
        tree={tree}
        selectedId={selectedId}
        shared={rooms}
        unread={unread}
        summaries={summaries}
        states={states}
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
  readonly quick: (
    event: QuickEvent,
    actions: () => readonly QuickAction[],
  ) => void;
  readonly actions: (chat: ChatRoom, key: RowKey) => readonly QuickAction[];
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
  section,
  folder,
  names,
  compact,
  canChange,
  summary,
  state,
  unread,
  current,
  mark,
  source,
  lifted,
  selectedRef,
  acts,
}: {
  readonly chat: ChatRoom;
  readonly section: Section | null;
  /** The title of its folder, for a search result. */
  readonly folder: string | undefined;
  readonly names: ReadonlyMap<number, string>;
  readonly compact: boolean;
  readonly canChange: boolean;
  readonly summary: ChatSummary | undefined;
  readonly state: ChatState | undefined;
  readonly unread: number | undefined;
  readonly current: boolean;
  readonly mark: Mark | undefined;
  readonly source: boolean;
  readonly lifted: boolean;
  readonly selectedRef: Ref<HTMLButtonElement>;
  readonly acts: RowActs;
}) {
  const item: ChatRoot = { kind: "chat", id: chat.id };
  const key: RowKey = section === null ? `r:${String(chat.id)}` : itemKey(item);
  const talksTo = recipients(chat, names);
  const owner = talksTo.names.join(", ");
  return (
    <TreeRow
      rowKey={key}
      parentKey={typeof section === "number" ? folderKey(section) : undefined}
      title={chat.title}
      owner={owner}
      state={state}
      details={compact ? undefined : summary}
      unread={unread}
      icon={<ChatAvatar {...talksTo} large={!compact} />}
      current={current}
      selectedRef={selectedRef}
      description={[
        summary?.preview ?? "No messages yet",
        ...(chat.members.length === 0 ? [] : [`With ${owner}`]),
        ...(folder === undefined ? [] : [`In ${folder}`]),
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
      actions={() => acts.actions(chat, key)}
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
  shared,
  unread,
  summaries,
  states,
  appBadge,
  selectedRef,
  searchRef,
  navigationBar,
  drafts,
  onSelect,
  onNewChat,
  onCreateBot,
  onReveal,
}: ListProps) {
  const { bots, changeTree } = engine;
  const online = engine.status === "online";
  const canChange = online && changeTree !== undefined;
  const canStart =
    canChange && (bots.length > 0 || shared?.hasFriends === true);
  useWorkspaceShortcut("newChat", canStart ? onNewChat : null);
  /** Without a tree yet, an empty list says nothing. */
  const loaded = engine.hasTree || changeTree === undefined;
  const quick = useQuickActions();
  const wide = navigationBar !== undefined;
  const { compact, setCompact } = useCompactChats(wide);
  const [query, setQuery] = useState("");
  const [request, setRequest] = useState<{ readonly query: string }>();
  // The two search surfaces do not inherit one another's query on resize.
  if (!wide && request !== undefined) setRequest(undefined);
  if (wide && query !== "") setQuery("");
  const scroller = useRef<HTMLDivElement>(null);
  const firstPin = useRef<HTMLHeadingElement>(null);
  const [dialog, setDialog] = useState<TreeDialog | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [outcome, setOutcome] = useState<Outcome | null>(null);
  /** Counts the notices: a new one starts its strip from the beginning. */
  const [noticeId, setNoticeId] = useState(0);
  const noticeClock = useRef<{
    readonly outcome: Outcome;
    remaining: number;
    startedAt: number;
  } | null>(null);
  const [hoveredNotice, setHoveredNotice] = useState<Outcome | null>(null);
  const [focusedNotice, setFocusedNotice] = useState<Outcome | null>(null);
  const [organizing, setOrganizing] = useState(false);
  const [undoing, setUndoing] = useState(false);
  const noticePaused =
    outcome !== null &&
    (hoveredNotice === outcome || focusedNotice === outcome || undoing);
  const [closed, setClosed] = useState<ReadonlySet<number>>(() => new Set());

  const notify = (next: Outcome) => {
    setOutcome(next);
    setNoticeId((id) => id + 1);
  };

  useEffect(() => {
    if (outcome === null) return;
    let clock = noticeClock.current;
    if (clock?.outcome !== outcome) {
      const remaining = outcome.undo === undefined ? BRIEF_MS : UNDO_MS;
      clock = { outcome, remaining, startedAt: 0 };
      noticeClock.current = clock;
    }
    if (noticePaused) return;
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
  const {
    byThread,
    visible: threads,
    missing: unmapped,
  } = useRosterRooms(
    engine,
    shared?.threads ?? NO_THREADS,
    tree.rooms,
    explorer.rooms,
  );
  useUnreadBadge(appBadge, explorer.chats, unread, threads);
  const folderUnread = useMemo(() => {
    const totals = new Map<number, number>();
    const add = (folderId: number | null | undefined, count: number) => {
      for (const { id } of folderChain(explorer.folders, folderId)) {
        totals.set(id, (totals.get(id) ?? 0) + count);
      }
    };
    for (const [chatId, count] of unread) {
      const chat = explorer.chats.get(chatId);
      if (chat !== undefined && !chat.pinned) add(chat.folderId, count);
    }
    for (const thread of explorer.rooms.values()) {
      if (thread.unread > 0)
        add(byThread.get(thread.id)?.folderId, thread.unread);
    }
    return totals;
  }, [explorer, unread, byThread]);
  const names = useMemo(
    () => new Map(bots.map((bot) => [bot.id, bot.name])),
    [bots],
  );

  const toggle = (folderId: number, open: boolean) => {
    setClosed((now) => {
      if (!open) return now.has(folderId) ? now : new Set(now).add(folderId);
      if (now.size === 0) return now;
      let next: Set<number> | undefined;
      for (const { id } of folderChain(explorer.folders, folderId)) {
        if (!now.has(id)) continue;
        next ??= new Set(now);
        next.delete(id);
      }
      return next ?? now;
    });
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
      throw new Error("That folder is archived or gone.");
    }
    toggle(action.folder_id, action.open);
    onReveal?.();
  });

  const roomFolder = (id: string) => {
    const folderId = byThread.get(id)?.folderId;
    return folderId === undefined ? undefined : explorer.folders.get(folderId);
  };

  // Reveal the whole path, including when a room's mapping arrives after
  // the user has opened it. Closing a folder by hand still sticks.
  const selected = shared?.selected ?? selectedId;
  const section =
    typeof selected === "string"
      ? roomFolder(selected)?.id
      : selected === null
        ? null
        : explorer.sectionOf({ kind: "chat", id: selected });
  const [revealed, setRevealed] = useState({ selected, section });
  if (revealed.selected !== selected || revealed.section !== section) {
    setRevealed({ selected, section });
    if (typeof section === "number") toggle(section, true);
  }

  const openRoom = (id: string, focusComposer = false) => {
    if (shared === undefined) return;
    if (selected === id && typeof section === "number") toggle(section, true);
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

  /** Makes `changes`; `then` is what to say once all of them are made. */
  const run = (changes: readonly TreeChange[], then?: Outcome) => {
    const [first, ...rest] = changes;
    if (changeTree === undefined || first === undefined) return;
    setProblem(null);
    void changeTree(first, ...rest).then(
      () => {
        if (then !== undefined) notify(then);
      },
      (error: unknown) => {
        leaving.current = null;
        setProblem(changeProblem(error));
      },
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
            ? { text: "No related chats found" }
            : {
                text: "Organized chats",
                undo: {
                  change: { op: "undo_organize", id },
                  done: "Organizing undone",
                  problem: undoProblem,
                },
              },
        );
      },
      (error: unknown) => {
        setOrganizing(false);
        setProblem(organizeProblem(error));
      },
    );
  };

  const undo = ({
    change,
    done,
    problem: explain,
  }: NonNullable<Outcome["undo"]>) => {
    if (changeTree === undefined || undoing) return;
    setUndoing(true);
    setProblem(null);
    void changeTree(change).then(
      () => {
        setUndoing(false);
        notify({ text: done });
      },
      (error: unknown) => {
        setUndoing(false);
        setProblem(explain(error));
      },
    );
  };

  /** Archives an item shown at row `key`, `title`, offering to undo it. */
  const archive = (
    kind: "chat" | "folder",
    { id, title }: ChatRoom | ChatFolder,
    key: RowKey,
  ) => {
    const rows = scroller.current === null ? [] : rowsIn(scroller.current);
    const at = rows.findIndex((row) => row.dataset["treeRow"] === key);
    // The folder's list item contains its entire subtree.
    const branch = rows[at]?.closest("li");
    let after = at + 1;
    while (branch?.contains(rows[after] ?? null)) after += 1;
    const next = rows[after] ?? rows[at - 1];
    leaving.current = { key, next: next?.dataset["treeRow"] };
    const change = { op: "archive", kind, id } as const;
    run([{ ...change, archived: true }], {
      text: `Archived ${title}`,
      undo: {
        change: { ...change, archived: false },
        done: `Restored ${title}`,
        problem: changeProblem,
      },
    });
  };

  const rename = (kind: "chat" | "folder", id: number) => {
    setDialog({ op: "rename", kind, id });
  };

  const chatActions =
    (chat: ChatRoom, key: RowKey) => (): readonly QuickAction[] => {
      const open: QuickAction = {
        label: "Open chat",
        icon: MessageSquare,
        onSelect: () => {
          onSelect(chat.id);
        },
      };
      if (!canChange) return [open];
      return [
        open,
        {
          label: "Rename",
          icon: Pencil,
          onSelect: () => {
            rename("chat", chat.id);
          },
        },
        {
          label: chat.pinned ? "Unpin" : "Pin",
          icon: chat.pinned ? PinOff : Pin,
          onSelect: () => {
            run([{ op: "pin", id: chat.id, pinned: !chat.pinned }]);
          },
        },
        {
          label: "Archive",
          icon: Archive,
          onSelect: () => {
            archive("chat", chat, key);
          },
        },
      ];
    };

  const folderActions = (folder: ChatFolder) => (): readonly QuickAction[] =>
    canChange
      ? [
          {
            label: "Rename",
            icon: Pencil,
            onSelect: () => {
              rename("folder", folder.id);
            },
          },
          {
            label: "Archive",
            icon: Archive,
            onSelect: () => {
              archive("folder", folder, folderKey(folder.id));
            },
          },
        ]
      : [];

  const results = query.trim() === "" ? null : search(explorer, names, query);
  const drag = useTreeDrag({
    list: scroller,
    firstPin,
    explorer,
    canChange: canChange && results === null,
    closed,
    expand: (folderId) => {
      toggle(folderId, true);
    },
    apply: run,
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

  const openQuick = (
    event: QuickEvent,
    actions: () => readonly QuickAction[],
  ) => {
    quick.open(event, actions);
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
        toggle(chat.folderId, true);
      if (mouseClick) onSelect(chat.id, true);
      else onSelect(chat.id);
    },
    quick: openQuick,
    actions: (chat, key) => chatActions(chat, key)(),
    rename: ({ id }) => {
      rename("chat", id);
    },
    archive: (chat, key) => {
      archive("chat", chat, key);
    },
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
    const key = itemKey({ kind: "chat", id: chat.id });
    const listed = section !== null;
    return (
      <ChatRow
        key={key}
        chat={chat}
        section={section}
        folder={
          listed || chat.folderId === null
            ? undefined
            : explorer.folders.get(chat.folderId)?.title
        }
        names={names}
        compact={compact}
        canChange={canChange}
        summary={summaries.get(chat.id)}
        state={states.get(chat.id)}
        unread={unread.get(chat.id)}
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
    const { id, title, summary, unread, pending } = thread;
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
        owner={compact ? summary : undefined}
        current={shared.selected === id}
        selectedRef={selectedRef}
        unread={unread}
        state={pending ? "asking" : "idle"}
        description={
          item === undefined && folder !== undefined
            ? `${summary}. In ${folder.title}`
            : summary
        }
        details={
          compact
            ? undefined
            : { state: "idle", preview: summary, createdAtMs: 0 }
        }
        icon={<ThreadAvatar thread={thread} large={!compact} />}
        {...(item === undefined ? {} : dragOf(item))}
        onActivate={(mouseClick) => {
          openRoom(id, mouseClick);
        }}
        onQuick={openQuick}
        actions={() => [
          {
            label: "Open chat",
            icon: MessageSquare,
            onSelect: () => {
              openRoom(id);
            },
          },
        ]}
      />
    );
  };

  const folderIcon = (folder: ChatFolder) => {
    const FolderIcon = closed.has(folder.id) ? Folder : FolderOpen;
    return (
      <span className="flex h-6 w-6 shrink-0 items-center justify-center">
        <FolderIcon
          aria-hidden="true"
          className="size-4 shrink-0 text-muted-foreground"
        />
      </span>
    );
  };

  /** The copy of an item's row that follows the pointer or finger. */
  const liftedRow = (item: ChatRoot) => {
    if (item.kind === "folder") {
      const folder = explorer.folders.get(item.id);
      return folder === undefined ? null : (
        <LiftedRow
          ref={drag.cardRef}
          icon={folderIcon(folder)}
          title={folder.title}
        />
      );
    }
    if (item.kind === "room") {
      const thread = explorer.rooms.get(item.id);
      return thread === undefined ? null : (
        <LiftedRow
          ref={drag.cardRef}
          icon={<ThreadAvatar thread={thread} large={!compact} />}
          title={thread.title}
          detail={thread.summary}
        />
      );
    }
    const chat = explorer.chats.get(item.id);
    if (chat === undefined) return null;
    const talksTo = recipients(chat, names);
    const details = compact ? undefined : summaries.get(chat.id);
    return (
      <LiftedRow
        ref={drag.cardRef}
        icon={<ChatAvatar {...talksTo} large={!compact} />}
        title={chat.title}
        detail={
          details === undefined
            ? talksTo.names.join(", ")
            : (details.preview ?? "No messages yet")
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
        icon={folderIcon(folder)}
        expanded={open}
        unread={folderUnread.get(folder.id)}
        busy={open ? undefined : explorer.busy.get(folder.id)}
        {...dragOf({ kind: "folder", id: folder.id })}
        actions={folderActions(folder)}
        groupLabel={`${folder.title} contents`}
        onActivate={() => {
          toggle(folder.id, !open);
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
                p-2 text-xs text-muted-foreground
                max-lg:text-base
              "
            >
              {tree.chats.some(
                (chat) =>
                  chat.folderId === folder.id && explorer.chats.has(chat.id),
              )
                ? "Its chats are pinned"
                : "Empty folder"}
            </li>
          ) : (
            rowsOf(folder.id, children)
          )
        ) : null}
      </TreeRow>
    );
  };

  /** The rows of a section, in their order. */
  const rowsOf = (
    section: Section,
    items: readonly ChatRoot[] = explorer.items(section),
  ): (ReactElement | null)[] =>
    items.map((item) => {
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
    });

  // The desktop panel owns its query. Opening it reads the latest drafts,
  // including edits that did not need to render the workspace or this list.
  const find = (text: string): readonly SearchPlace[] => {
    const places: SearchPlace[] = [];
    const to = drafts?.newChat() ?? null;
    if (to !== null) {
      const detail = namesOf(to, names);
      const label = searchKey(`${NEW_CHAT_TITLE}\n${detail}`);
      if (
        searchKey(text)
          .split(/\s+/u)
          .every((word) => label.includes(word))
      ) {
        places.push({
          key: `chat:${newChatPage(to)}`,
          kind: "draft",
          title: NEW_CHAT_TITLE,
          detail,
          unread: 0,
          draft: true,
          open: onNewChat,
        });
      }
    }
    for (const thread of matchingThreads(text)) {
      const folder = roomFolder(thread.id);
      places.push({
        key: `chat:shared/${thread.id}`,
        title: thread.title,
        ...(folder === undefined ? {} : { detail: folder.title }),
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
      const owner = recipients(chat, names).names.join(", ");
      const folder =
        chat.folderId === null
          ? undefined
          : explorer.folders.get(chat.folderId);
      places.push({
        key: `chat:${String(chat.id)}`,
        kind: chat.members.length === 0 ? "chat" : "group",
        title: chat.title,
        detail: folder === undefined ? owner : `${owner} · ${folder.title}`,
        unread: unread.get(chat.id) ?? 0,
        draft: drafts?.has(chat.id) ?? false,
        open: (mouseClick) => {
          if (chat.id === selectedId && folder !== undefined && !chat.pinned)
            toggle(folder.id, true);
          onSelect(chat.id, mouseClick);
        },
      });
    }
    return places;
  };

  const sharedResults = results === null ? NO_THREADS : matchingThreads(query);
  const pinned = results === null ? rowsOf("pinned") : [];
  const roots = explorer.items("loose");
  const loose = results === null ? rowsOf("loose", roots) : [];
  if (results === null && unmapped !== undefined) {
    // Until the tree catches up, show new rooms after leading folders.
    const firstChat = roots.findIndex((item) => item.kind !== "folder");
    loose.splice(
      firstChat < 0 ? loose.length : firstChat,
      0,
      ...Array.from(unmapped.values(), (thread) => roomRow(thread)),
    );
  }
  const pinning = drag.pinTarget === true;
  const unpinning = drag.pinTarget === false;
  /** Ends the pinned chats. Drags pass through to the area it lies in. */
  const pinDivider = (
    <div
      role="separator"
      aria-label="Pinned chats"
      className={cn(
        `
          pointer-events-none absolute inset-x-2 bottom-0 border-t
          transition-colors duration-100 ease-standard
        `,
        drag.pinTarget === null ? "border-border" : "border-ring",
      )}
    />
  );

  // In the rail, cover the last row of controls while dragging a first pin.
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
          Pinned
        </h3>
        {pinDivider}
      </div>
    ) : null;

  // On phones keep the trigger early in the tab order, but lay it over the
  // last 4rem of the scroller. A notice below it takes its own height.
  const newChat = (
    <Tooltip
      label="New chat"
      shortcut={shortcutLabel("newChat")}
      align={wide ? "start" : "end"}
      placement={wide ? "below" : "above"}
      stacked
      className={cn(
        wide
          ? "min-w-0 flex-1"
          : "z-sticky order-1 -mt-16 mr-4 mb-4 h-12 shrink-0 self-end",
        !wide && drag.dragging && "pointer-events-none",
      )}
    >
      {(trigger) => (
        <Button
          {...trigger}
          variant={wide ? "secondary" : "default"}
          size={wide ? "sm" : "md"}
          aria-keyshortcuts={shortcutAria("newChat")}
          disabled={!canStart}
          onClick={onNewChat}
          className={cn(
            wide ? "w-full min-w-0 px-2" : "rounded-full text-base shadow-md",
          )}
        >
          <MessageSquarePlus aria-hidden="true" className="size-4" />
          New chat
        </Button>
      )}
    </Tooltip>
  );

  const header = (
    <>
      <div
        className="
          flex min-h-12 items-center pl-1
          lg:min-h-10 lg:pl-2
          sm:max-lg:pointer-coarse:phone-stage:w-3/5
        "
      >
        {wide ? (
          <>
            <CroffleMark size="sm" />
            {/* Wrap the brand out of sight when Organize needs the room. */}
            <span
              className="
                flex h-6 min-w-0 flex-1 flex-wrap content-start gap-x-2
                overflow-hidden text-lg font-semibold tracking-tight
                before:h-6 before:w-0
              "
            >
              Croffle
            </span>
            <h2 className="sr-only">Chats</h2>
          </>
        ) : (
          // As with the brand, let Organize borrow the title's space.
          <h2
            className="
              flex h-8 min-w-0 flex-1 flex-wrap content-start overflow-hidden
              text-2xl font-semibold tracking-tight
              before:h-8 before:w-0
            "
          >
            <span className="pr-2">Chats</span>
          </h2>
        )}
        <div className="relative flex shrink-0 items-center">
          <OrganizeButton
            busy={organizing}
            disabled={!canChange}
            onOrganize={organize}
          />
          {!wide && (
            <Button
              variant="ghost"
              size="icon"
              aria-label="New bot"
              title="New bot"
              data-new-bot=""
              disabled={!online}
              onClick={onCreateBot}
              className="rounded-md"
            >
              <BotPlus aria-hidden="true" className="size-4" />
            </Button>
          )}
          <Button
            variant="ghost"
            size="icon"
            aria-label="New folder"
            title="New folder"
            disabled={!canChange}
            onClick={() => {
              setDialog({ op: "folder" });
            }}
            className="rounded-md"
          >
            <FolderPlus aria-hidden="true" className="size-4" />
          </Button>
          <ChatListOptions compact={compact} onCompactChange={setCompact} />
        </div>
      </div>
      {wide ? (
        <div
          className="
            relative z-sticky flex min-w-0 items-center justify-between gap-2
          "
        >
          {newChat}
          <Button
            variant="outline"
            size="sm"
            data-new-bot=""
            disabled={!online}
            onClick={onCreateBot}
          >
            <Plus aria-hidden="true" className="size-4" />
            New bot
          </Button>
          {pinDrop}
        </div>
      ) : null}
    </>
  );

  return (
    <nav
      aria-label="Chats"
      className="
        relative flex flex-1 flex-col
        lg:min-h-0
      "
    >
      {/* Outside the scrolling part, with room for its focus outline. */}
      <div
        className="
          flex shrink-0 flex-col gap-1 px-3 titlebar-pt-2 pb-2
          lg:gap-2 lg:pt-3
          sm:max-lg:pointer-coarse:phone-stage:flex-row
          sm:max-lg:pointer-coarse:phone-stage:flex-wrap
          sm:max-lg:pointer-coarse:phone-stage:items-center
        "
      >
        {header}
        <WorkspaceHistory
          admin={shared?.admin === true}
          bar={navigationBar}
          chats={explorer.chats}
          threads={threads}
          names={names}
          searchRef={searchRef}
          find={find}
          request={request}
        >
          {!wide ? (
            <div
              className="
                relative flex min-w-0 items-center
                lg:flex-1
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
                aria-label="Search chats"
                aria-keyshortcuts={shortcutAria("searchChats")}
                data-workspace-shortcuts=""
                placeholder="Search chats"
                value={query}
                onChange={(event) => {
                  searchFor(event.target.value);
                }}
                className={cn(
                  "rounded-xl pl-10",
                  query === "" &&
                    `
                      pr-12
                      pointer-coarse:pr-3
                    `,
                )}
              />
              {query === "" ? (
                <kbd
                  aria-hidden="true"
                  className="
                    pointer-events-none absolute right-2 font-sans text-xs
                    text-muted-foreground
                    lg:right-4
                    pointer-coarse:hidden
                  "
                >
                  {shortcutLabel("searchChats")}
                </kbd>
              ) : null}
              {pinDrop}
            </div>
          ) : null}
        </WorkspaceHistory>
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
              {problem}
            </p>
            <Button
              variant="ghost"
              size="icon"
              aria-label="Dismiss error"
              title="Dismiss error"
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
              ? "scroll-pb-1"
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
            treeKeys(event, toggle);
          }}
        >
          {results !== null ? (
            results.length === 0 && sharedResults.length === 0 ? (
              <p
                className="
                  px-3 py-2 text-sm text-muted-foreground
                  max-lg:text-lg
                "
              >
                No matching chats
              </p>
            ) : (
              <ul aria-label="Search results" className="flex flex-col">
                {sharedResults.map((thread) => roomRow(thread))}
                {results.map((chat) => chatRow(chat, null))}
              </ul>
            )
          ) : (
            <>
              {/* Each side of the line lights up as a whole. The areas that
                  take a drop by the line touch the rows and each other. */}
              {pinned.length === 0 ? null : (
                <div
                  className={cn(
                    `
                      -mt-1 shrink-0 rounded-t-md transition-colors duration-100
                      ease-standard
                    `,
                    pinning && "bg-muted",
                  )}
                >
                  <section aria-label="Pinned">
                    <h3
                      {...drag.bindPin(true)}
                      className={cn(
                        `
                          px-2 pt-2 pb-1 text-xs font-medium
                          max-lg:text-base
                        `,
                        pinning ? "text-foreground" : "text-muted-foreground",
                      )}
                    >
                      Pinned
                    </h3>
                    <ul aria-label="Pinned chats" className="flex flex-col">
                      {pinned}
                    </ul>
                  </section>
                  <div {...drag.bindPin(true)} className="relative h-3">
                    {pinDivider}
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
                  <div {...drag.bindPin(false)} className="h-3 shrink-0" />
                )}
                {loose.length > 0 ? (
                  <ul aria-label="Open chats" className="flex flex-col">
                    {loose}
                  </ul>
                ) : pinned.length > 0 || !online || !loaded ? null : (
                  <p
                    className="
                      px-3 py-2 text-sm text-muted-foreground
                      max-lg:text-lg
                    "
                  >
                    {bots.length === 0 ? "No bots yet" : "No chats yet"}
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
      {/* Always mounted so its next text is announced. Only the desktop
          notice floats over rows; a dragged row passes through it. */}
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
              bg-sidebar-raised py-0.5 pr-0.5 pl-3 text-xs text-foreground
              shadow-md
              motion-safe:animate-rise-in
              max-lg:relative max-lg:order-2 max-lg:mx-3 max-lg:mb-2
              max-lg:shrink-0 max-lg:text-base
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
            <span title={outcome.text}>{outcome.text}</span>
          )}
        </p>
        {outcome?.undo === undefined ? null : (
          <span
            key={noticeId}
            aria-hidden="true"
            data-paused={noticePaused || undefined}
            className="
              absolute inset-x-0 bottom-0 h-0.5 undo-notice-progress bg-primary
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
                Undo
              </Button>
            )}
            <Button
              variant="ghost"
              size="icon"
              aria-label="Dismiss"
              title="Dismiss"
              onClick={() => {
                setOutcome(null);
              }}
            >
              <X aria-hidden="true" className="size-4" />
            </Button>
          </>
        )}
      </div>
      <p role="status" className="sr-only">
        {drag.announcement}
      </p>
      <RowGlide
        list={scroller}
        explorer={explorer}
        lifted={drag.lifted === null ? null : itemKey(drag.lifted)}
      />
      {drag.lifted === null ? null : liftedRow(drag.lifted)}
      {quick.menu}
      <DialogExit>
        {dialog === null ? null : (
          <TreeDialogs
            dialog={dialog}
            engine={engine}
            tree={tree}
            onClose={() => {
              setDialog(null);
            }}
          />
        )}
      </DialogExit>
    </nav>
  );
});
