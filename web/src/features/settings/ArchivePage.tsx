import { ArchiveRestore, History } from "lucide-react";
import {
  createContext,
  useContext,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { t } from "../../i18n";
import {
  Button,
  SettingsGroup,
  SettingsPage,
  SettingsSection,
  useQuickActions,
  type MenuEvent,
} from "../../ui";
import type { Bot, ChatTree, TreeChange } from "../connection";
import { botLabels } from "../labels";
import type { SharedThread } from "../people/threads";
import {
  archiveIndex,
  folderChain,
  isUnusedPrimary,
  recipients,
} from "../roster/explorer";
import { changeProblem } from "../roster/TreeDialogModel";
import { navigate } from "../shell/navigation";

/** The DOM id Settings search jumps to. */
export const ARCHIVE_ID = "archived-chats";

/** Closed history remains readable, not restorable with a folder. */
export const ClosedChats = createContext<
  readonly Pick<SharedThread, "id" | "title">[]
>([]);

/** One archived chat or folder as the archive lists it. */
interface Archived {
  readonly kind: "chat" | "folder";
  readonly id: number;
  readonly title: string;
  /**
   * What tells it apart from others with its title: whom a chat talks to
   * and the folder it is in, or how many chats return with a folder.
   */
  readonly detail: string;
}

/**
 * The archived folders by title, then the archived chats most recent first.
 * Only the outermost archived items show. Restoring a folder brings back
 * its contents except for archived items, which are then listed here.
 * Unused primary chats stay out of both lists.
 */
function archivedIn(
  tree: ChatTree,
  bots: readonly Bot[],
  closed: readonly Pick<SharedThread, "id">[],
): Archived[] {
  const folders = new Map(tree.folders.map((folder) => [folder.id, folder]));
  const { archivedBy, hiddenFolder } = archiveIndex(tree.folders);
  const location = (id: number | null | undefined) => {
    if (id === null || id === undefined) return "";
    const path = Array.from(folderChain(folders, id), (folder) => folder.title);
    return path.length === 0 ? "" : ` · In ${path.reverse().join(" › ")}`;
  };
  const names = botLabels(bots);
  /** How many chats return with each archived folder. */
  const returning = new Map<number, number>();
  // The people poll can report a closure before the next tree snapshot.
  for (const room of tree.rooms ?? []) {
    const folder = archivedBy(room.folderId ?? null);
    if (folder !== undefined && !closed.some(({ id }) => id === room.roomId)) {
      returning.set(folder, (returning.get(folder) ?? 0) + 1);
    }
  }
  const chats: Archived[] = [];
  const recent = tree.chats.toSorted(
    (a, b) => b.activity - a.activity || b.id - a.id,
  );
  for (const chat of recent) {
    if (isUnusedPrimary(chat, bots)) continue;
    const folder = archivedBy(chat.folderId);
    if (folder !== undefined) {
      if (!chat.archived) {
        returning.set(folder, (returning.get(folder) ?? 0) + 1);
      }
      continue;
    }
    if (!chat.archived) continue;
    chats.push({
      kind: "chat",
      id: chat.id,
      title: chat.title,
      detail: `Chat · ${recipients(chat, names).names.join(", ")}${location(chat.folderId)}`,
    });
  }
  const archivedFolders = tree.folders
    .filter(
      (folder) => folder.archived && !hiddenFolder(folder.parentId ?? null),
    )
    .sort((a, b) => a.title.localeCompare(b.title) || a.id - b.id)
    .map((folder): Archived => {
      const count = returning.get(folder.id) ?? 0;
      const detail =
        count === 0
          ? "Folder"
          : `Folder · ${count === 1 ? "1 chat" : `${String(count)} chats`}`;
      return {
        kind: "folder",
        id: folder.id,
        title: folder.title,
        detail: detail + location(folder.parentId),
      };
    });
  return [...archivedFolders, ...chats];
}

/**
 * The archived chats and folders of every bot, by their titles, bots, and
 * folders, never their messages. Restoring one puts it back in the chat
 * list where it was archived, a folder with its chats.
 */
export function ArchivePage({
  bots,
  tree,
  changeTree,
  online,
}: {
  readonly bots: readonly Bot[];
  /** The engine's chat tree; undefined until loaded. */
  readonly tree: ChatTree | undefined;
  readonly changeTree: ((change: TreeChange) => Promise<number>) | undefined;
  /** Whether the engine is reachable, so a restore can be sent. */
  readonly online: boolean;
}) {
  /** Restores in flight, by item key. */
  const [pending, setPending] = useState<ReadonlySet<string>>(new Set());
  /** The last failure of each item's restore, by item key. */
  const [problems, setProblems] = useState<ReadonlyMap<string, string>>(
    new Map(),
  );
  const [restored, setRestored] = useState("");
  const listRef = useRef<HTMLUListElement>(null);
  /** The row a restored item had, to move focus there once it is gone. */
  const refocus = useRef<number | null>(null);
  const detailId = useId();
  const closed = useContext(ClosedChats);
  const { open: openMenu, menu } = useQuickActions();

  const items = useMemo(
    () => (tree === undefined ? [] : archivedIn(tree, bots, closed)),
    [tree, bots, closed],
  );
  const canRestore = online && changeTree !== undefined;

  // A restored row leaves the list; its focus moves to the row now in its
  // place, else to this section where the row was, rather than being lost
  // or sent to the top of the page.
  useLayoutEffect(() => {
    const at = refocus.current;
    if (at === null) return;
    refocus.current = null;
    // Lost focus lands on the body or, inside a dialog, on its container.
    const focused = document.activeElement;
    const section = document.getElementById(ARCHIVE_ID);
    if (
      section === null ||
      (focused !== null &&
        (section.contains(focused) || !focused.contains(section)))
    ) {
      return;
    }
    const buttons =
      listRef.current?.querySelectorAll<HTMLElement>("button") ?? [];
    const next = buttons[Math.min(at, buttons.length - 1)];
    next?.focus();
    if (next === undefined || document.activeElement !== next) {
      section.tabIndex = -1;
      section.focus({ preventScroll: true });
    }
  });

  const restore = (item: Archived, at: number) => {
    if (changeTree === undefined) return;
    const key = `${item.kind}:${String(item.id)}`;
    setPending((now) => new Set(now).add(key));
    setProblems((now) => {
      const next = new Map(now);
      next.delete(key);
      return next;
    });
    changeTree({ op: "archive", kind: item.kind, id: item.id, archived: false })
      .then(
        () => {
          refocus.current = at;
          setRestored(`Restored ${item.title}.`);
        },
        (error: unknown) => {
          setProblems((now) =>
            new Map(now).set(
              key,
              `Couldn't restore ${item.title}. ${changeProblem(error)}`,
            ),
          );
        },
      )
      .finally(() => {
        setPending((now) => {
          const next = new Set(now);
          next.delete(key);
          return next;
        });
      });
  };

  let rows: ReactNode;
  if (items.length === 0 && closed.length === 0) {
    rows = (
      <p
        className="
          flex settings-row items-center rounded-xl bg-surface-raised px-3
          text-sm text-muted-foreground
        "
      >
        {tree === undefined ? "Loading…" : "No archived chats."}
      </p>
    );
  } else {
    rows = (
      <ul ref={listRef} aria-label="Archived" className="flex flex-col gap-2">
        {items.map((item, at) => {
          const key = `${item.kind}:${String(item.id)}`;
          const busy = pending.has(key);
          const problem = problems.get(key);
          const onMenu = (event: MenuEvent) => {
            openMenu(event, () =>
              canRestore && !busy
                ? [
                    {
                      label: t("menu.restore"),
                      icon: ArchiveRestore,
                      onSelect: () => {
                        restore(item, at);
                      },
                    },
                  ]
                : [],
            );
          };
          return (
            <li
              key={key}
              className="
                rounded-xl bg-surface-raised
                data-held:select-none
              "
              onContextMenu={onMenu}
              onKeyDown={onMenu}
              onTouchStart={onMenu}
            >
              <div
                className="
                  flex settings-row flex-wrap items-center gap-x-4 gap-y-2 px-3
                  py-1
                "
              >
                <div className="flex min-w-0 flex-1 basis-24 flex-col gap-0.5">
                  <span
                    className="
                      text-base font-medium wrap-break-word text-foreground
                    "
                  >
                    {item.title}
                  </span>
                  <span
                    id={`${detailId}-${key}`}
                    className="text-sm wrap-break-word text-muted-foreground"
                  >
                    {item.detail}
                  </span>
                </div>
                <Button
                  size="sm"
                  variant="secondary"
                  aria-label={`Restore ${item.title}`}
                  aria-describedby={`${detailId}-${key}`}
                  disabled={!canRestore || busy}
                  onClick={() => {
                    restore(item, at);
                  }}
                  className="ml-auto"
                >
                  {busy ? "Restoring…" : "Restore"}
                </Button>
              </div>
              {problem === undefined ? null : (
                <p role="alert" className="px-3 pb-2 text-sm text-destructive">
                  {problem}
                </p>
              )}
            </li>
          );
        })}
        {closed.map(({ id, title }) => {
          const view = () => {
            navigate("workspace", `shared/${id}`);
          };
          const onMenu = (event: MenuEvent) => {
            openMenu(event, () => [
              { label: t("menu.viewHistory"), icon: History, onSelect: view },
            ]);
          };
          return (
            <li
              key={id}
              className="
                flex settings-row flex-wrap items-center gap-x-4 gap-y-2
                rounded-xl bg-surface-raised px-3 py-1
                data-held:select-none
              "
              onContextMenu={onMenu}
              onKeyDown={onMenu}
              onTouchStart={onMenu}
            >
              <span
                className="
                  min-w-0 flex-1 basis-24 text-base font-medium wrap-break-word
                  text-foreground
                "
              >
                {title}
              </span>
              <Button
                size="sm"
                variant="secondary"
                aria-label={`View history: ${title}`}
                onClick={view}
                className="ml-auto"
              >
                View history
              </Button>
            </li>
          );
        })}
      </ul>
    );
  }

  return (
    <SettingsPage title="Archived chats">
      <SettingsSection
        id={ARCHIVE_ID}
        // Search waits for the list, unless it cannot load while offline.
        busy={tree === undefined && online && closed.length === 0}
        description={
          canRestore || items.length === 0 ? undefined : (
            <span role="status">Connect to the engine to restore chats.</span>
          )
        }
      >
        <SettingsGroup layout="list">
          {rows}
          <p role="status" className="sr-only">
            {restored}
          </p>
        </SettingsGroup>
      </SettingsSection>
      {menu}
    </SettingsPage>
  );
}
