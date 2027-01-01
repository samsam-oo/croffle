import { CircleAlert, User, Users, X } from "lucide-react";
import { useRef, useState, type ReactNode } from "react";

import type { ChatRoom, Engine, TreeChange } from "../connection";
import { canFork, chatActions } from "../roster/chatActions";
import { alertsAction, type AlertsOpener } from "../inbox/alertsOpener";
import { changeProblem, forkProblem } from "../roster/TreeDialogModel";
import { TreeDialogs, type SharedRename } from "../roster/TreeDialogs";
import type { ChatListing } from "./ChatListing";
import { t } from "../../i18n";
import {
  Button,
  DialogExit,
  useQuickActions,
  workspaceAction,
  type MenuEvent,
} from "../../ui";

/** Between the name and its menu, in px (spacing 2). */
const GAP = 8;

/**
 * The menu that pressing a chat's name opens: more about its bot or bots, its
 * notifications on a phone, then what its row in the chat list offers. Render `overlays` once, in the
 * chat's pane, which places what went wrong under the header.
 */
export function useChatMenu({
  engine,
  room,
  name,
  listing,
  friends = false,
  alerts = null,
  onAbout,
  onFork,
  shared,
}: {
  readonly engine: Pick<Engine, "status" | "tree" | "changeTree" | "branches">;
  readonly room: ChatRoom | undefined;
  /** The bot of a direct chat. */
  readonly name: string;
  /** From `useChatListing`; `problem` null while its details tell of it. */
  readonly listing: ChatListing;
  /** Whether it is one with friends, which may be in no list. */
  readonly friends?: boolean;
  /** Its notifications, where the header has no button for them. */
  readonly alerts?: AlertsOpener | null;
  /** Opens its profile, or the details of a group; absent while it cannot. */
  readonly onAbout: (() => void) | undefined;
  /** Opens the chat just forked. */
  readonly onFork: (sessionId: bigint) => void;
  /** How a chat with friends is renamed. */
  readonly shared?: SharedRename;
}): {
  /** Absent where the chat has no such actions, so that a press does `onAbout`. */
  readonly open: ((event: MenuEvent) => void) | undefined;
  readonly overlays: ReactNode;
} {
  const { status, tree, changeTree, branches } = engine;
  const { open: openActions, menu } = useQuickActions();
  const [renaming, setRenaming] = useState<number | null>(null);
  const [failure, setFailure] = useState<{
    readonly why: (error: unknown) => string;
    readonly error: unknown;
  } | null>(null);
  const problem = failure?.why(failure.error) ?? listing.problem;
  const clear = () => {
    setFailure(null);
    listing.dismiss();
  };
  const forking = useRef(false);

  const change = (step: TreeChange) => {
    clear();
    changeTree?.(step).catch((error: unknown) => {
      setFailure({ why: changeProblem, error });
    });
  };
  const fork = (id: number) => {
    if (branches === undefined || branches === null || forking.current) return;
    forking.current = true;
    clear();
    void branches
      .fork(BigInt(id), 0n)
      .then(onFork, (error: unknown) => {
        setFailure({ why: forkProblem, error });
      })
      .finally(() => {
        forking.current = false;
      });
  };

  const known =
    status === "online" &&
    changeTree !== undefined &&
    tree?.chats.some(({ id }) => id === room?.id) === true
      ? room
      : undefined;
  const open =
    known === undefined && alerts === null
      ? undefined
      : (event: MenuEvent) => {
          const actions = () => {
            const group = friends || (room?.members.length ?? 0) > 0;
            const about = [
              ...(onAbout === undefined
                ? []
                : [
                    {
                      label: group
                        ? t("chat.menu.details")
                        : t("chat.menu.profile", { name }),
                      icon: group ? Users : User,
                      onSelect: onAbout,
                    },
                  ]),
              ...alertsAction(alerts),
            ];
            if (known === undefined) return about;
            const { id, pinned } = known;
            // This page goes at once with its chat, so the list has the Undo,
            // or the error. Asked for now, as nothing in the workspace acts
            // under an open menu.
            const listed = workspaceAction("archiveChat");
            return [
              ...about,
              ...chatActions(known, {
                rename: () => {
                  setRenaming(id);
                },
                fork: canFork(known, engine)
                  ? () => {
                      fork(id);
                    }
                  : undefined,
                togglePin: () => {
                  change({ op: "pin", id, pinned: !pinned });
                },
                relist:
                  listing.change === null
                    ? undefined
                    : () => {
                        setFailure(null);
                        listing.change?.();
                      },
                archive:
                  listed ??
                  (() => {
                    change({ op: "archive", kind: "chat", id, archived: true });
                  }),
              }),
            ];
          };
          openActions(event, actions, { gap: GAP });
        };

  return {
    open,
    overlays: (
      <>
        {menu}
        {problem === null ? null : (
          <div
            className="
              pointer-events-none absolute inset-x-0 top-16 z-overlay flex
              justify-center px-4
              chat-narrow:top-24
            "
          >
            <div
              className="
                pointer-events-auto flex min-w-0 items-center gap-2 rounded-2xl
                bg-surface-raised py-1 pr-1 pl-3 text-sm text-foreground
                shadow-sm
                motion-safe:animate-fade-in
              "
            >
              <CircleAlert
                aria-hidden="true"
                className="size-4 shrink-0 text-destructive"
              />
              <p role="alert" className="min-w-0 wrap-break-word">
                {problem}
              </p>
              <Button
                variant="ghost"
                size="icon"
                aria-label={t("chat.menu.dismiss")}
                title={t("chat.menu.dismiss")}
                className="rounded-full"
                onClick={clear}
              >
                <X aria-hidden="true" className="size-4" />
              </Button>
            </div>
          </div>
        )}
        <DialogExit>
          {renaming === null || tree === undefined ? null : (
            <TreeDialogs
              dialog={{ op: "rename", kind: "chat", id: renaming }}
              engine={engine}
              tree={tree}
              shared={shared}
              onClose={() => {
                setRenaming(null);
              }}
            />
          )}
        </DialogExit>
      </>
    ),
  };
}
