import {
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { Button, SettingsGroup, SettingsPage, SettingsSection } from "../../ui";
import type { Bot, ChatTree, TreeChange } from "../connection";
import { botLabels } from "../labels";
import { isUnusedPrimary, recipients } from "../roster/explorer";
import { changeProblem } from "../roster/TreeDialogModel";

/** The DOM id Settings search jumps to. */
export const ARCHIVE_ID = "archived-chats";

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
 * Chats in an archived folder are left out: those not archived themselves
 * return with the folder, the others are listed once it is restored. So are
 * unused primary chats, which stay out of the chat list anyway.
 */
function archivedIn(tree: ChatTree, bots: readonly Bot[]): Archived[] {
  const folders = new Map(tree.folders.map((folder) => [folder.id, folder]));
  const names = botLabels(bots);
  /** How many chats return with each archived folder. */
  const returning = new Map<number, number>();
  const chats: Archived[] = [];
  const recent = tree.chats.toSorted(
    (a, b) => b.activity - a.activity || b.id - a.id,
  );
  for (const chat of recent) {
    if (isUnusedPrimary(chat, bots)) continue;
    // A chat whose folder is gone lies outside folders.
    const folder =
      chat.folderId === null ? undefined : folders.get(chat.folderId);
    if (folder?.archived === true) {
      if (!chat.archived) {
        returning.set(folder.id, (returning.get(folder.id) ?? 0) + 1);
      }
      continue;
    }
    if (!chat.archived) continue;
    chats.push({
      kind: "chat",
      id: chat.id,
      title: chat.title,
      detail: `Chat · ${recipients(chat, names).join(", ")}${
        folder === undefined ? "" : ` · In ${folder.title}`
      }`,
    });
  }
  const archivedFolders = tree.folders
    .filter((folder) => folder.archived)
    .sort((a, b) => a.title.localeCompare(b.title) || a.id - b.id)
    .map((folder): Archived => {
      const count = returning.get(folder.id) ?? 0;
      return {
        kind: "folder",
        id: folder.id,
        title: folder.title,
        detail:
          count === 0
            ? "Folder"
            : `Folder · ${count === 1 ? "1 chat" : `${String(count)} chats`}`,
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

  const items = useMemo(
    () => (tree === undefined ? [] : archivedIn(tree, bots)),
    [tree, bots],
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
      listRef.current?.querySelectorAll<HTMLElement>("[data-restore]") ?? [];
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
  if (tree === undefined || items.length === 0) {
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
          return (
            <li key={key} className="rounded-xl bg-surface-raised">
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
                  data-restore=""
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
      </ul>
    );
  }

  return (
    <SettingsPage
      title="Archived chats"
      description="Closed chats and archived folders of every bot. Nothing here is deleted."
    >
      <SettingsSection
        id={ARCHIVE_ID}
        // Search waits for the list, unless it cannot load while offline.
        busy={tree === undefined && online}
        description={
          <>
            Restoring puts a chat or folder back in the chat list where it was.
            {canRestore || items.length === 0 ? null : (
              <>
                {" "}
                <span role="status">
                  Connect to the engine to restore chats.
                </span>
              </>
            )}
          </>
        }
      >
        <SettingsGroup layout="list">
          {rows}
          <p role="status" className="sr-only">
            {restored}
          </p>
        </SettingsGroup>
      </SettingsSection>
    </SettingsPage>
  );
}
