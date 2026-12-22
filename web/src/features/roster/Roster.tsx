import {
  Archive,
  CircleAlert,
  Folder,
  FolderOpen,
  FolderPlus,
  LoaderCircle,
  MessageSquare,
  MessageSquarePlus,
  Pencil,
  Pin,
  PinOff,
  Sparkles,
  X,
} from "lucide-react";
import {
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
  type Ref,
} from "react";

import type {
  ChatFolder,
  ChatRoom,
  ChatRoot,
  ChatTree,
  Engine,
  TreeChange,
} from "../connection";
import { CreateBotDialog } from "../bots/CreateBotDialog";
import { CroffleMark } from "../shell/CroffleMark";
import { Button, cn, Input, useQuickActions, type QuickAction } from "../../ui";
import { ChatAvatar } from "./ChatAvatar";
import {
  explore,
  folderKey,
  itemKey,
  keyItem,
  recipients,
  search,
  type ChatState,
  type RowKey,
  type Section,
} from "./explorer";
import { summarize } from "./summary";
import { changeProblem, organizeProblem, undoProblem } from "./TreeDialogModel";
import { TreeDialogs, type TreeDialog } from "./TreeDialogs";
import { TreeRow, type QuickEvent } from "./TreeRow";
import { useTreeDrag } from "./useTreeDrag";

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

type ChangeTree = (change: TreeChange) => Promise<number>;

/** Makes changes one after another, up to the first that fails. */
async function applyAll(
  changeTree: ChangeTree,
  changes: readonly TreeChange[],
): Promise<void> {
  for (const change of changes) await changeTree(change);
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
      else if (expanded === "true") next = rows[index + 1];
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

/**
 * The chat list, shared by every device and used like vertical browser
 * tabs: chats with any bots side by side, pinned ones first, the rest in
 * one hand-made order with optional folders among them. Each chat shows
 * the bots it talks to and its own session's state; it is in one place
 * only. Archived chats and folders, and primary chats nobody used, stay out.
 *
 * "New chat" asks the caller to open a draft, and "New bot" to create a bot;
 * nothing is created here.
 * "Organize" lets the engine's helper model sort loose chats into folders by
 * their titles. It and archiving, as with a chat's archive button, can be
 * undone from the notice they leave, which floats over the bottom of the list.
 * Rows open chats; their actions rename, pin, and archive.
 * Dragging reorders rows and moves chats between folders and in and out of
 * the pinned ones; see `useTreeDrag`. Which folders are collapsed lives in
 * this page only.
 *
 * The header, led by the app's mark and name, stays put while everything
 * under it scrolls: `above` and `below` scroll with the list, so a short
 * screen cuts nothing off. A new query shows its results from the first.
 */
export function Roster({
  engine,
  tree,
  selectedId,
  selectedRef,
  onSelect,
  onNewChat,
  onCreateBot,
  above,
  below,
}: {
  readonly engine: Engine;
  readonly tree: ChatTree;
  /** The open chat. */
  readonly selectedId: number | null;
  /** Receives the open chat's row, to return focus to it. */
  readonly selectedRef: Ref<HTMLButtonElement>;
  readonly onSelect: (id: number) => void;
  /** Opens the draft of a new chat. */
  readonly onNewChat: () => void;
  /** Creates a bot of that name. */
  readonly onCreateBot: (name: string) => void;
  /** Scrolls in above the list, under the header. */
  readonly above?: ReactNode;
  /** Scrolls in below the list, at the bottom when the list is short. */
  readonly below?: ReactNode;
}) {
  const { bots, events, deviceId, changeTree } = engine;
  const online = engine.status === "online";
  const canChange = online && changeTree !== undefined;
  /** Without a tree yet, an empty list says nothing. */
  const loaded = engine.tree !== undefined || changeTree === undefined;
  const quick = useQuickActions();
  const [query, setQuery] = useState("");
  const scroller = useRef<HTMLDivElement>(null);
  const [dialog, setDialog] = useState<TreeDialog | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [outcome, setOutcome] = useState<Outcome | null>(null);
  const [organizing, setOrganizing] = useState(false);
  const [undoing, setUndoing] = useState(false);
  const [closed, setClosed] = useState<ReadonlySet<number>>(() => new Set());

  const summaries = useMemo(
    () => summarize(events, tree.chats, bots, { deviceId }),
    [events, tree.chats, bots, deviceId],
  );
  const explorer = useMemo(() => {
    const states = new Map<number, ChatState>();
    for (const [id, summary] of summaries) states.set(id, summary.state);
    return explore(tree, bots, states);
  }, [tree, bots, summaries]);
  const names = useMemo(
    () => new Map(bots.map((bot) => [bot.id, bot.name])),
    [bots],
  );

  const toggle = (folderId: number, open: boolean) => {
    setClosed((now) => {
      if (now.has(folderId) !== open) return now;
      const next = new Set(now);
      if (open) next.delete(folderId);
      else next.add(folderId);
      return next;
    });
  };

  // A newly opened chat shows where it lies: its folder expands again.
  const [revealed, setRevealed] = useState(selectedId);
  if (revealed !== selectedId) {
    setRevealed(selectedId);
    const folder =
      selectedId === null
        ? null
        : explorer.sectionOf({ kind: "chat", id: selectedId });
    if (typeof folder === "number") toggle(folder, true);
  }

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
    if (changeTree === undefined) return;
    setProblem(null);
    void applyAll(changeTree, changes).then(
      () => {
        if (then !== undefined) setOutcome(then);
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
        setOutcome(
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
        setOutcome({ text: done });
      },
      (error: unknown) => {
        setUndoing(false);
        setProblem(explain(error));
      },
    );
  };

  /** Archives an item shown at row `key`, `title`, offering to undo it. */
  const archive = (item: ChatRoot, title: string, key: RowKey) => {
    const rows = scroller.current === null ? [] : rowsIn(scroller.current);
    const at = rows.findIndex((row) => row.dataset["treeRow"] === key);
    // Past the archived folder's own chats, which go with it.
    const next =
      rows.slice(at + 1).find((row) => row.dataset["treeParent"] !== key) ??
      rows[at - 1];
    leaving.current = { key, next: next?.dataset["treeRow"] };
    const change = { op: "archive", kind: item.kind, id: item.id } as const;
    run([{ ...change, archived: true }], {
      text: `Archived ${title}`,
      undo: {
        change: { ...change, archived: false },
        done: `Restored ${title}`,
        problem: changeProblem,
      },
    });
  };

  const rename = (kind: ChatRoot["kind"], id: number) => {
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
            archive({ kind: "chat", id: chat.id }, chat.title, key);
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
              archive(
                { kind: "folder", id: folder.id },
                folder.title,
                folderKey(folder.id),
              );
            },
          },
        ]
      : [];

  const drag = useTreeDrag({
    explorer,
    canChange,
    isOpen: (folderId) => !closed.has(folderId),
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
      drag: drag.bind(item),
    };
  };

  const openQuick = (
    event: QuickEvent,
    actions: () => readonly QuickAction[],
  ) => {
    quick.open(event, actions);
  };

  /** A chat's row, in its section or, without one, as a search result. */
  const chatRow = (chat: ChatRoom, section: Section | null) => {
    const item: ChatRoot = { kind: "chat", id: chat.id };
    const key = section === null ? `r:${String(chat.id)}` : itemKey(item);
    const summary = summaries.get(chat.id);
    const talksTo = recipients(chat, names);
    const folder =
      section === null && chat.folderId !== null
        ? explorer.folders.get(chat.folderId)
        : undefined;
    return (
      <TreeRow
        key={key}
        rowKey={key}
        parentKey={typeof section === "number" ? folderKey(section) : undefined}
        title={chat.title}
        owner={talksTo.join(", ")}
        state={summary?.state}
        icon={<ChatAvatar names={talksTo} />}
        current={chat.id === selectedId}
        selectedRef={selectedRef}
        description={[
          summary?.preview ?? "No messages yet",
          ...(chat.members.length === 0 ? [] : [`With ${talksTo.join(", ")}`]),
          ...(folder === undefined ? [] : [`In ${folder.title}`]),
        ].join(". ")}
        {...(section === null ? {} : dragOf(item))}
        actions={chatActions(chat, key)}
        onActivate={() => {
          onSelect(chat.id);
        }}
        onQuick={openQuick}
        onRename={
          canChange
            ? () => {
                rename("chat", chat.id);
              }
            : undefined
        }
        onClose={
          canChange
            ? () => {
                archive(item, chat.title, key);
              }
            : undefined
        }
      />
    );
  };

  const folderRow = (folder: ChatFolder) => {
    const key = folderKey(folder.id);
    const open = !closed.has(folder.id);
    const FolderIcon = open ? FolderOpen : Folder;
    return (
      <TreeRow
        key={key}
        rowKey={key}
        title={folder.title}
        icon={
          <span className="flex h-6 w-6 shrink-0 items-center justify-center">
            <FolderIcon
              aria-hidden="true"
              className="size-4 shrink-0 text-muted-foreground"
            />
          </span>
        }
        expanded={open}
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
          explorer.items(folder.id).length === 0 ? (
            <li className="p-2 text-xs text-muted-foreground">
              {tree.chats.some(
                (chat) =>
                  chat.folderId === folder.id && explorer.chats.has(chat.id),
              )
                ? "Its chats are pinned"
                : "Empty folder"}
            </li>
          ) : (
            rowsOf(folder.id)
          )
        ) : null}
      </TreeRow>
    );
  };

  /** The rows of a section, in their order. */
  const rowsOf = (section: Section): ReactNode[] =>
    explorer.items(section).map((item) => {
      if (item.kind === "folder") {
        const folder = explorer.folders.get(item.id);
        return folder === undefined ? null : folderRow(folder);
      }
      const chat = explorer.chats.get(item.id);
      return chat === undefined ? null : chatRow(chat, section);
    });

  const results = query.trim() === "" ? null : search(explorer, names, query);
  const pinned = rowsOf("pinned");
  const loose = rowsOf("loose");

  return (
    <nav aria-label="Chats" className="relative flex min-h-0 flex-1 flex-col">
      {/* Outside the scrolling part, with room for its focus outline. */}
      <div
        className="
          flex shrink-0 flex-col gap-2 px-3 pt-1 pb-2
          lg:pt-4
          sm:pointer-fine:pt-4
        "
      >
        {/* As tall as the chat header's row, so both stand level. */}
        <div
          className="
            flex min-h-12 items-center
            lg:min-h-10
            sm:pointer-fine:min-h-10
          "
        >
          <div className="flex flex-1 items-center gap-2 pl-2">
            <CroffleMark size="sm" />
            <span className="text-lg font-semibold tracking-tight">
              croffle
            </span>
            <h2 className="sr-only">Chats</h2>
          </div>
          <Button
            variant="ghost"
            size="icon"
            aria-label={organizing ? "Organizing…" : "Organize"}
            title={
              organizing
                ? "Organizing…"
                : "Organize: sort loose chats into folders by their titles"
            }
            disabled={!canChange}
            // At work it stays focusable, so keyboard use keeps its place.
            aria-disabled={organizing || undefined}
            aria-busy={organizing || undefined}
            onClick={organize}
            className="
              rounded-md
              aria-disabled:cursor-not-allowed aria-disabled:opacity-50
              aria-disabled:hover:bg-transparent
              aria-disabled:hover:text-muted-foreground
              aria-disabled:active:bg-transparent
              aria-disabled:active:text-muted-foreground
            "
          >
            {organizing ? (
              <LoaderCircle
                aria-hidden="true"
                className="size-4 sign-in-spinner"
              />
            ) : (
              <Sparkles aria-hidden="true" className="size-4" />
            )}
          </Button>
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
        </div>
        <div className="flex min-w-0 gap-2">
          <Button
            variant="secondary"
            size="sm"
            disabled={!canChange || bots.length === 0}
            onClick={onNewChat}
            className="min-w-0 flex-1 px-2"
          >
            <MessageSquarePlus aria-hidden="true" className="size-4" />
            New chat
          </Button>
          <CreateBotDialog onCreate={onCreateBot} disabled={!online} />
        </div>
        <Input
          type="search"
          aria-label="Search chats"
          placeholder="Search chats"
          autoComplete="off"
          value={query}
          onChange={(event) => {
            setQuery(event.target.value);
            if (scroller.current !== null) scroller.current.scrollTop = 0;
          }}
        />
        {problem === null ? null : (
          <div
            className="
              flex min-w-0 items-start gap-2 rounded-xl bg-accent py-1 pr-1 pl-3
              text-xs text-foreground shadow-sm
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
      {/* Rows keep their focus outline in view at either edge. Under the
          floating notice, room to scroll everything clear of it: the rows
          stay in place, and `below` moves up where the list is short. */}
      <div
        ref={scroller}
        className={cn(
          "flex min-h-0 flex-1 scroll-pt-1 flex-col overflow-y-auto",
          outcome === null ? "scroll-pb-1" : "scroll-pb-16 pb-16",
        )}
      >
        {above}
        <div
          className="flex flex-1 flex-col gap-2 px-2 pt-1 pb-3"
          onKeyDown={(event) => {
            treeKeys(event, toggle);
          }}
        >
          {results !== null ? (
            results.length === 0 ? (
              <p className="px-3 py-2 text-sm text-muted-foreground">
                No matching chats
              </p>
            ) : (
              <ul aria-label="Search results" className="flex flex-col">
                {results.map((chat) => chatRow(chat, null))}
              </ul>
            )
          ) : (
            <>
              {pinned.length === 0 ? null : (
                <section aria-label="Pinned">
                  <h3
                    className="
                      px-2 py-1 text-xs font-medium text-muted-foreground
                    "
                  >
                    Pinned
                  </h3>
                  <ul aria-label="Pinned chats" className="flex flex-col">
                    {pinned}
                  </ul>
                </section>
              )}
              {loose.length > 0 ? (
                <ul aria-label="Open chats" className="flex flex-col">
                  {loose}
                </ul>
              ) : pinned.length > 0 || !online || !loaded ? null : (
                <p className="px-3 py-2 text-sm text-muted-foreground">
                  {bots.length === 0 ? "No bots yet" : "No chats yet"}
                </p>
              )}
            </>
          )}
        </div>
        {below}
      </div>
      {/* Floats over the list. Always there, so its next text is announced;
          a row dragged over the list passes through it. */}
      <div
        className={cn(
          outcome === null
            ? "sr-only"
            : `
              absolute inset-x-3 bottom-2 z-sticky flex items-center gap-1
              rounded-full bg-sidebar-raised py-0.5 pr-0.5 pl-3 text-xs
              text-foreground shadow-md
            `,
          drag.over !== null && "pointer-events-none",
        )}
      >
        <p role="status" className="min-w-0 flex-1 truncate">
          {outcome === null ? null : (
            <span title={outcome.text}>{outcome.text}</span>
          )}
        </p>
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
                className="rounded-full px-2 text-foreground"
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
      {quick.menu}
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
    </nav>
  );
}
