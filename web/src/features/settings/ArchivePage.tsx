import { ArchiveRestore, History } from "lucide-react";
import { createContext, useContext, useMemo } from "react";

import { useT, type t as Translate } from "../../i18n";
import {
  Button,
  SettingsPage,
  useQuickActions,
  type MenuEvent,
} from "../../ui";
import type { Bot, ChatTree, TreeChange } from "../connection";
import { botLabels, shownTitle } from "../labels";
import type { SharedThread } from "../people/threads";
import { archiveIndex, isUnusedPrimary } from "../roster/explorer";
import { navigate } from "../shell/navigation";
import {
  chatDetail,
  inFolder,
  PutAwayChats,
  type PutAwayItem,
} from "./PutAwayChats";

/** The DOM id Settings search jumps to. */
export const ARCHIVE_ID = "archived-chats";

/** Closed history remains readable, not restorable with a folder. */
export const ClosedChats = createContext<
  readonly Pick<SharedThread, "id" | "title">[]
>([]);

/**
 * The archived folders by title, then the archived chats most recent first.
 * Only the outermost archived items show. Restoring a folder brings back
 * its contents except for archived items, which are then listed here, and
 * hidden chats, which have a page of their own.
 * Unused primary chats stay out of both lists.
 */
function archivedIn(
  tree: ChatTree,
  bots: readonly Bot[],
  closed: readonly Pick<SharedThread, "id">[],
  t: typeof Translate,
): PutAwayItem[] {
  const folders = new Map(tree.folders.map((folder) => [folder.id, folder]));
  const { archivedBy, hiddenFolder } = archiveIndex(tree.folders);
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
  const chats: PutAwayItem[] = [];
  const recent = tree.chats.toSorted(
    (a, b) => b.activity - a.activity || b.id - a.id,
  );
  for (const chat of recent) {
    if (chat.hidden === true || isUnusedPrimary(chat, bots)) continue;
    const { id, title } = chat;
    const folder = archivedBy(chat.folderId);
    if (folder !== undefined) {
      if (!chat.archived) {
        returning.set(folder, (returning.get(folder) ?? 0) + 1);
      }
      continue;
    }
    if (!chat.archived) continue;
    chats.push({
      key: `chat:${String(id)}`,
      title: shownTitle(title, t),
      detail: chatDetail(t, chat, names, folders),
      change: { op: "archive", kind: "chat", id, archived: false },
    });
  }
  const archivedFolders = tree.folders
    .filter(
      (folder) => folder.archived && !hiddenFolder(folder.parentId ?? null),
    )
    .sort((a, b) => a.title.localeCompare(b.title) || a.id - b.id)
    .map(({ id, title, parentId }): PutAwayItem => {
      const count = returning.get(id) ?? 0;
      const detail =
        count === 0
          ? t("settings.chats.folder")
          : t("settings.chats.folderOf", { count });
      return {
        key: `folder:${String(id)}`,
        title,
        detail: inFolder(t, detail, folders, parentId),
        change: { op: "archive", kind: "folder", id, archived: false },
      };
    });
  return [...archivedFolders, ...chats];
}

/**
 * The archived chats and folders of every bot. Restoring one puts it back in
 * the chat list where it was archived, a folder with its chats.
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
  const t = useT();
  const closed = useContext(ClosedChats);
  const { open: openMenu, menu } = useQuickActions();
  const items = useMemo(
    () => (tree === undefined ? undefined : archivedIn(tree, bots, closed, t)),
    [tree, bots, closed, t],
  );

  return (
    <SettingsPage title={t("settings.page.archived")}>
      <PutAwayChats
        id={ARCHIVE_ID}
        items={items}
        changeTree={changeTree}
        online={online}
        wording={{
          list: t("settings.archived.list"),
          empty: t("settings.archived.empty"),
          connect: t("settings.archived.connect"),
          icon: ArchiveRestore,
          menu: t("menu.restore"),
          button: t("menu.restore"),
          busy: t("settings.archived.restoring"),
          buttonOf: (title) => t("settings.archived.restoreOf", { title }),
          done: (title) => t("settings.archived.restored", { title }),
          failed: (title, problem) =>
            t("settings.archived.failed", { title, problem }),
        }}
      >
        {closed.length === 0
          ? null
          : closed.map(({ id, title: stored }) => {
              const title = shownTitle(stored, t);
              const view = () => {
                navigate("workspace", `shared/${id}`);
              };
              const onMenu = (event: MenuEvent) => {
                openMenu(event, () => [
                  {
                    label: t("menu.viewHistory"),
                    icon: History,
                    onSelect: view,
                  },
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
                      min-w-0 flex-1 basis-24 text-base font-medium
                      wrap-break-word text-foreground
                    "
                  >
                    {title}
                  </span>
                  <Button
                    size="sm"
                    variant="secondary"
                    aria-label={t("settings.archived.historyOf", { title })}
                    onClick={view}
                    className="ml-auto"
                  >
                    {t("menu.viewHistory")}
                  </Button>
                </li>
              );
            })}
      </PutAwayChats>
      {menu}
    </SettingsPage>
  );
}
