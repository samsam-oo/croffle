import { isTauri } from "@tauri-apps/api/core";
import { FileText, LoaderCircle } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { useT, type PlainKey } from "../../i18n";
import { Button, cn, fileSource } from "../../ui";
import {
  isPendingId,
  type ChatFile,
  type Engine,
  type SentFile,
} from "../connection";
import { chatFile } from "../connection/chatRpc";
import { saveFile, useMessageFiles } from "./messageFiles";
import type { MessageMenuEvent } from "./MessageText";
import { PlainText } from "./PlainText";
import { filesLabel, fileSize, truncatedNote } from "./text";
import { useNear } from "./useNear";

/** What a file is called over how large it is, or what goes on with it. */
export function FileLabel({
  name,
  note,
  busy = false,
}: {
  readonly name: string;
  readonly note: string;
  readonly busy?: boolean;
}) {
  const Icon = busy ? LoaderCircle : FileText;
  return (
    <>
      <Icon
        aria-hidden="true"
        className={cn(
          "size-5 shrink-0 text-muted-foreground",
          busy && "sign-in-spinner",
        )}
      />
      <span className="flex min-w-0 flex-col items-start">
        <span className="max-w-full truncate text-sm text-foreground">
          <PlainText text={name} strict />
        </span>{" "}
        <span className="text-xs font-normal text-muted-foreground">
          {note}
        </span>
      </span>
    </>
  );
}

/**
 * The files of one chat message, in order, each to download as it was sent.
 * Their room is taken before their names are read, so the log never moves. A
 * message sent from this page knows its own (`sent`), also once it has an
 * event. A post names its files itself (`listed`), and is read only to know
 * whether they came from its server.
 */
export function MessageFiles({
  engine,
  cursor,
  count,
  sent,
  listed,
  mine = true,
  linked = false,
  onRetry,
  onQuickActions,
}: {
  readonly engine: Pick<Engine, "key" | "log">;
  /** The event the files were logged with, or the pending message's ID. */
  readonly cursor: bigint;
  /** How many there are, at least one. */
  readonly count: number;
  /** This page's own copies, while it has no event. */
  readonly sent?: readonly SentFile[] | undefined;
  readonly listed?: readonly ChatFile[] | undefined;
  /** At the side of the user's own messages. */
  readonly mine?: boolean;
  /** Told before files that could not be loaded are asked for again. */
  readonly onRetry?: (() => void) | undefined;
  /** Marks the message a link just opened. */
  readonly linked?: boolean;
  /** For a message of files alone: gets their names, one per line. */
  readonly onQuickActions?:
    ((event: MessageMenuEvent, text: string) => void) | undefined;
}) {
  const t = useT();
  const group = useRef<HTMLDivElement>(null);
  const near = useNear(group);
  const [own] = useState(() =>
    sent?.map(({ name, type, data, truncated = false }): ChatFile => ({
      name,
      type,
      bytes: data.size,
      truncated,
    })),
  );
  const loaded = useMessageFiles(
    engine,
    cursor,
    count,
    own === undefined && near === true,
  );
  const files = own ?? listed ?? loaded.files;
  const there = own !== undefined || loaded.files !== null;
  const note = truncatedNote(files ?? []);
  const [saving, setSaving] = useState<number | null>(null);
  const [problem, setProblem] = useState<PlainKey | null>(null);
  const download = useRef<AbortController | null>(null);
  useEffect(() => {
    return () => {
      download.current?.abort();
      download.current = null;
    };
  }, [engine.key, engine.log, cursor]);

  const save = async (index: number, name: string) => {
    // The app's window refuses every download (native/src/lib.rs).
    if (isTauri()) {
      setProblem("chat.files.downloadInApp");
      return;
    }
    const copy = isPendingId(cursor) ? sent?.[index] : undefined;
    download.current?.abort();
    const controller = new AbortController();
    download.current = controller;
    setProblem(null);
    setSaving(index);
    try {
      const data =
        copy?.data ??
        (await chatFile(engine.key, cursor, index, controller.signal));
      if (!controller.signal.aborted) saveFile(data, name);
    } catch {
      if (!controller.signal.aborted) setProblem("chat.files.downloadFailed");
    }
    if (download.current === controller) {
      download.current = null;
      setSaving(null);
    }
  };
  const openActions = (event: MessageMenuEvent) => {
    if (files !== null) {
      onQuickActions?.(event, files.map(({ name }) => name).join("\n"));
    }
  };

  return (
    <div
      ref={group}
      role="group"
      aria-label={filesLabel(count)}
      aria-busy={!there && !loaded.failed}
      aria-current={linked || undefined}
      tabIndex={-1}
      data-slot="message-files"
      className={cn(
        `
          flex max-w-full flex-col gap-1 rounded-xl transition-shadow
          duration-300
          focus-visible:outline-none
        `,
        mine ? "items-end" : "items-start",
        linked && "ring-2 ring-primary ring-offset-2 ring-offset-background",
      )}
    >
      {Array.from({ length: count }, (_, index) => {
        const file = files?.[index];
        return (
          <Button
            key={index}
            ref={
              there && file !== undefined ? fileSource(file.name) : undefined
            }
            variant="ghost"
            aria-keyshortcuts={
              onQuickActions === undefined ? undefined : "Shift+F10"
            }
            title={
              file === undefined
                ? undefined
                : t("chat.files.downloadOf", { name: file.name })
            }
            disabled={!there && !loaded.failed}
            onPointerDown={openActions}
            onTouchStart={openActions}
            onContextMenu={openActions}
            onKeyDown={openActions}
            onClick={() => {
              if (!there || file === undefined) {
                onRetry?.();
                loaded.retry();
              } else if (saving === null) void save(index, file.name);
            }}
            className="max-w-full rounded-xl bg-muted px-3 py-1"
          >
            {!there || file === undefined ? (
              <FileLabel
                name={
                  file?.name ??
                  (count === 1
                    ? t("chat.files.only")
                    : t("chat.files.nth", { number: String(index + 1) }))
                }
                note={t(loaded.failed ? "chat.retry" : "common.loading")}
                busy={!loaded.failed}
              />
            ) : (
              <>
                <span className="sr-only">{t("chat.files.download")}</span>{" "}
                <FileLabel
                  name={file.name}
                  note={fileSize(file.bytes)}
                  busy={saving === index}
                />
              </>
            )}
          </Button>
        );
      })}
      {note === null ? null : (
        <p
          className={cn("text-xs text-muted-foreground", mine && "text-right")}
        >
          <PlainText text={note} strict />
        </p>
      )}
      {problem === null ? null : (
        <p
          role="alert"
          className={cn("text-xs text-destructive", mine && "text-right")}
        >
          {t(problem)}
        </p>
      )}
    </div>
  );
}
