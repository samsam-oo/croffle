import { ArchiveRestore, LoaderCircle } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";

import { dateFormat, useT } from "../../i18n";
import { Button, cn } from "../../ui";
import type { Engine } from "../connection";
import { archivedChats } from "../settings/archive";
import { FieldDock } from "./MessageField";
import {
  archivedFolder,
  forgetFailure,
  restoreChat,
  type StoredChat,
  useRestoring,
} from "./restoring";

const thisYear = dateFormat({ month: "long", day: "numeric" });
const otherYear = dateFormat({ dateStyle: "long" });

interface ArchivedRoom extends StoredChat {
  /** The bot of a chat without friends, which narrows the search for it. */
  readonly botId?: number;
}

/** When the chat itself was archived; null until known, or if it never is. */
function useArchivedAt(
  engineKey: string,
  online: boolean,
  { id, archived, folderId, botId }: ArchivedRoom,
): number | null {
  const [found, setFound] = useState<{
    readonly id: number;
    readonly at: number;
  } | null>(null);
  useEffect(() => {
    if (!online || !archived || engineKey === "") return;
    let current = true;
    archivedChats(engineKey, {
      folder_id: folderId,
      sort: "archived_desc",
      limit: 100,
      ...(botId === undefined ? {} : { bot_id: botId }),
    }).then(
      ({ chats }) => {
        const at = chats.find((chat) => chat.id === id)?.archived_at_ms;
        if (current && typeof at === "number") setFound({ id, at });
      },
      // The date is left out then.
      () => undefined,
    );
    return () => {
      current = false;
    };
  }, [engineKey, online, id, archived, folderId, botId]);
  return found?.id === id ? found.at : null;
}

/**
 * In place of the message field of an archived chat, which is read only: one
 * button that brings it back, with the archived folders it is in, and after
 * that the field is there.
 */
export function ArchivedBar({
  engine,
  chat,
}: {
  readonly engine: Pick<Engine, "key" | "status" | "tree" | "changeTree">;
  readonly chat: ArchivedRoom;
}) {
  const t = useT();
  const { key, status, tree, changeTree } = engine;
  const bar = useRef<HTMLDivElement>(null);
  const online = status === "online";
  const at = useArchivedAt(key, online, chat);
  const { id } = chat;
  const restoring = useRestoring(key, id);
  // The tree has it back already while the engine is asked.
  const folder = restoring?.folder ?? archivedFolder(tree, chat);

  // The log keeps the keyboard's place once the field takes this one.
  useLayoutEffect(() => {
    const element = bar.current;
    return () => {
      if (element?.contains(document.activeElement) === true) {
        element
          .closest("main")
          ?.querySelector<HTMLElement>('[role="log"]')
          ?.focus({ preventScroll: true });
      }
    };
  }, []);

  // Seen here; the next visit starts anew.
  useEffect(
    () => () => {
      forgetFailure(key, id);
    },
    [key, id],
  );

  const busy = restoring?.state === "busy";
  const failed = restoring?.state === "failed" && online;
  const Icon = busy ? LoaderCircle : ArchiveRestore;
  const date =
    at === null
      ? null
      : (new Date(at).getFullYear() === new Date().getFullYear()
          ? thisYear
          : otherYear)(at);
  return (
    <FieldDock>
      <div
        ref={bar}
        data-slot="archived-bar"
        className="mx-auto flex w-full thread-width flex-col items-center gap-2"
      >
        <Button
          className="
            w-full rounded-full
            aria-disabled:cursor-default aria-disabled:opacity-50
          "
          disabled={!online || changeTree === undefined}
          aria-disabled={busy || undefined}
          onClick={() => {
            if (!busy) restoreChat(engine, chat);
          }}
        >
          <Icon
            aria-hidden="true"
            className={cn("size-4", busy && "sign-in-spinner")}
          />
          {busy
            ? t("chat.archived.restoring")
            : failed
              ? t("common.tryAgain")
              : t(
                  folder === undefined
                    ? "roster.archiveUi.restoreChat"
                    : "roster.archiveUi.restoreFolder",
                )}
        </Button>
        <p
          role={failed ? "alert" : "status"}
          className={cn(
            "px-1 text-center text-xs wrap-anywhere",
            failed ? "text-destructive" : "text-muted-foreground",
          )}
        >
          {failed
            ? t("chat.archived.failed")
            : !online
              ? t("chat.archived.offline")
              : folder !== undefined
                ? t("chat.archived.folder", { folder })
                : date === null
                  ? t("chat.archived")
                  : t("chat.archived.since", { date })}
        </p>
      </div>
    </FieldDock>
  );
}
