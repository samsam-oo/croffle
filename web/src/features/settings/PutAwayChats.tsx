import { MessageSquare, type LucideIcon } from "lucide-react";
import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { useT, type t as Translate } from "../../i18n";
import {
  Button,
  SettingsGroup,
  SettingsSection,
  useQuickActions,
  type MenuEvent,
} from "../../ui";
import type { ChatFolder, ChatRoom, TreeChange } from "../connection";
import { folderChain, recipients } from "../roster/explorer";
import { changeProblem } from "../roster/TreeDialogModel";

/** One chat or folder that is out of the chat list. */
export interface PutAwayItem {
  readonly key: string;
  readonly title: string;
  /** What tells it apart from others with its title. */
  readonly detail: string;
  /** Brings it back to the chat list. */
  readonly change: TreeChange;
  /** Opens it where it is, if it can be. */
  readonly open?: () => void;
}

/** `detail` with the path of the folder `id`, if there is one. */
export function inFolder(
  t: typeof Translate,
  detail: string,
  folders: ReadonlyMap<number, ChatFolder>,
  id: number | null | undefined,
): string {
  const path = Array.from(folderChain(folders, id), ({ title }) => title);
  return path.length === 0
    ? detail
    : t("settings.chats.in", { detail, folder: path.reverse().join(" › ") });
}

/** Whom `chat` talks to and the folder it is in. */
export function chatDetail(
  t: typeof Translate,
  chat: ChatRoom,
  names: ReadonlyMap<number, string>,
  folders: ReadonlyMap<number, ChatFolder>,
): string {
  const bots = recipients(chat, names).names.join(", ");
  return inFolder(
    t,
    t("settings.chats.chat", { bots }),
    folders,
    chat.folderId,
  );
}

/** How a list names bringing an item back. */
interface Wording {
  /** The list itself. */
  readonly list: string;
  readonly empty: string;
  /** Said while offline. */
  readonly connect: string;
  readonly icon: LucideIcon;
  readonly menu: string;
  readonly button: string;
  readonly busy: string;
  readonly buttonOf: (title: string) => string;
  readonly done: (title: string) => string;
  readonly failed: (title: string, problem: string) => string;
}

/**
 * What is out of the chat list, by title and detail, never by its messages,
 * each with a button that brings it back in place.
 */
export function PutAwayChats({
  id,
  title,
  items,
  wording,
  changeTree,
  online,
  children = null,
}: {
  /** The DOM id Settings search jumps to. */
  readonly id: string;
  readonly title?: string | undefined;
  /** Undefined until loaded. */
  readonly items: readonly PutAwayItem[] | undefined;
  readonly wording: Wording;
  readonly changeTree: ((change: TreeChange) => Promise<number>) | undefined;
  /** Whether the engine is reachable, so a change can be sent. */
  readonly online: boolean;
  /** Further rows, which nothing brings back; null without any. */
  readonly children?: ReactNode;
}) {
  const t = useT();
  /** Changes in flight, by item key. */
  const [pending, setPending] = useState<ReadonlySet<string>>(new Set());
  /** The last failure of each item's change, by item key. */
  const [problems, setProblems] = useState<ReadonlyMap<string, string>>(
    new Map(),
  );
  /** The title of the item brought back last. */
  const [returned, setReturned] = useState<string | null>(null);
  const listRef = useRef<HTMLUListElement>(null);
  /** The row a returned item had, to move focus there once it is gone. */
  const refocus = useRef<number | null>(null);
  const detailId = useId();
  const { open: openMenu, menu } = useQuickActions();
  const canChange = online && changeTree !== undefined;
  const none = items === undefined || items.length === 0;

  // A returned row leaves the list; its focus moves to the row now in its
  // place, else to this section where the row was, rather than being lost
  // or sent to the top of the page.
  useLayoutEffect(() => {
    const at = refocus.current;
    if (at === null) return;
    refocus.current = null;
    // Lost focus lands on the body or, inside a dialog, on its container.
    const focused = document.activeElement;
    const section = document.getElementById(id);
    if (
      section === null ||
      (focused !== null &&
        (section.contains(focused) || !focused.contains(section)))
    ) {
      return;
    }
    const buttons =
      listRef.current?.querySelectorAll<HTMLElement>("[data-bring-back]") ?? [];
    const next = buttons[Math.min(at, buttons.length - 1)];
    next?.focus();
    if (next === undefined || document.activeElement !== next) {
      section.tabIndex = -1;
      section.focus({ preventScroll: true });
    }
  });

  const bringBack = ({ key, title, change }: PutAwayItem, at: number) => {
    if (changeTree === undefined) return;
    setPending((now) => new Set(now).add(key));
    setProblems((now) => {
      const next = new Map(now);
      next.delete(key);
      return next;
    });
    changeTree(change)
      .then(
        () => {
          refocus.current = at;
          setReturned(title);
        },
        (error: unknown) => {
          setProblems((now) => new Map(now).set(key, changeProblem(error)));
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

  const rows = items?.map((item, at) => {
    const { key, title, detail, open } = item;
    const busy = pending.has(key);
    const problem = problems.get(key);
    const onMenu = (event: MenuEvent) => {
      openMenu(event, () => [
        ...(open === undefined
          ? []
          : [
              {
                label: t("menu.openChat"),
                icon: MessageSquare,
                onSelect: open,
              },
            ]),
        ...(canChange && !busy
          ? [
              {
                label: wording.menu,
                icon: wording.icon,
                onSelect: () => {
                  bringBack(item, at);
                },
              },
            ]
          : []),
      ]);
    };
    const text = (
      <>
        <span className="text-base font-medium wrap-break-word text-foreground">
          {title}
        </span>{" "}
        <span
          id={`${detailId}-${key}`}
          className="text-sm wrap-break-word text-muted-foreground"
        >
          {detail}
        </span>
      </>
    );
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
            flex settings-row flex-wrap items-center gap-x-4 gap-y-2 px-3 py-1
          "
        >
          {open === undefined ? (
            <div className="flex min-w-0 flex-1 basis-24 flex-col gap-0.5">
              {text}
            </div>
          ) : (
            <Button
              variant="ghost"
              onClick={open}
              className="
                -ml-2 min-w-0 flex-1 basis-24 flex-col items-start gap-0.5
                rounded-lg px-2 py-1 text-left font-normal whitespace-normal
              "
            >
              {text}
            </Button>
          )}
          <Button
            size="sm"
            variant="secondary"
            data-bring-back=""
            aria-label={wording.buttonOf(title)}
            aria-describedby={`${detailId}-${key}`}
            disabled={!canChange || busy}
            onClick={() => {
              bringBack(item, at);
            }}
            className="ml-auto"
          >
            {busy ? wording.busy : wording.button}
          </Button>
        </div>
        {problem === undefined ? null : (
          <p role="alert" className="px-3 pb-2 text-sm text-destructive">
            {wording.failed(title, problem)}
          </p>
        )}
      </li>
    );
  });

  return (
    <SettingsSection
      id={id}
      title={title}
      // Search waits for the list, unless it cannot load while offline.
      busy={items === undefined && online && children === null}
      description={
        canChange || none ? undefined : (
          <span role="status">{wording.connect}</span>
        )
      }
    >
      <SettingsGroup layout="list">
        {none && children === null ? (
          <p
            className="
              flex settings-row items-center rounded-xl bg-surface-raised px-3
              text-sm text-muted-foreground
            "
          >
            {items === undefined ? t("common.loading") : wording.empty}
          </p>
        ) : (
          <ul
            ref={listRef}
            aria-label={wording.list}
            className="flex flex-col gap-2"
          >
            {rows}
            {children}
          </ul>
        )}
        <p role="status" className="sr-only">
          {returned === null ? null : wording.done(returned)}
        </p>
      </SettingsGroup>
      {menu}
    </SettingsSection>
  );
}
