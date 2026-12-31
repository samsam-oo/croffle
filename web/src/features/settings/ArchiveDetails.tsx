import {
  ArchiveRestore,
  ArrowLeft,
  Folder,
  History,
  MessageSquare,
} from "lucide-react";
import type { ReactNode, Ref } from "react";

import { dateFormat, useT } from "../../i18n";
import { Badge, Button, cn } from "../../ui";
import { ChatAvatar } from "../roster/ChatAvatar";
import type { ArchiveItem } from "./archiveModel";

const fullDate = dateFormat({
  year: "numeric",
  month: "2-digit",
  day: "2-digit",
});

export function ArchiveText({
  text,
  term,
}: {
  readonly text: string;
  readonly term: string;
}) {
  if (term === "") return text;
  const folded = text.toLocaleLowerCase();
  const parts: ReactNode[] = [];
  let start = 0;
  let at = folded.indexOf(term);
  while (at !== -1) {
    parts.push(
      text.slice(start, at),
      <mark
        key={at}
        className="
          bg-transparent text-foreground underline decoration-2
          underline-offset-2
        "
      >
        {text.slice(at, at + term.length)}
      </mark>,
    );
    start = at + term.length;
    at = folded.indexOf(term, start);
  }
  parts.push(text.slice(start));
  return parts;
}

export function ArchiveMark({ item }: { readonly item: ArchiveItem }) {
  return item.kind === "folder" ? (
    <span
      className="
        flex h-8 w-8 shrink-0 items-center justify-center rounded-lg
        bg-background text-muted-foreground
      "
    >
      <Folder className="size-5" aria-hidden="true" />
    </span>
  ) : item.bots.length > 0 ? (
    <ChatAvatar
      names={item.bots.map(({ name }) => name)}
      botIds={item.bots.map(({ id }) => id)}
      large
    />
  ) : (
    <MessageSquare
      className="size-6 shrink-0 text-muted-foreground"
      aria-hidden="true"
    />
  );
}

/** A private archive exposes metadata and explicit search matches, never a transcript. */
export function ArchiveDetails({
  item,
  term,
  drillIn,
  backRef,
  onBack,
  onRestore,
  onHistory,
  busy,
  canRestore,
  problem,
}: {
  readonly item: ArchiveItem | undefined;
  readonly term: string;
  readonly drillIn: boolean;
  readonly backRef: Ref<HTMLButtonElement>;
  readonly onBack: () => void;
  readonly onRestore: () => void;
  readonly onHistory: () => void;
  readonly busy: boolean;
  readonly canRestore: boolean;
  readonly problem: string | undefined;
}) {
  const t = useT();
  const kind =
    item?.kind === "folder"
      ? t("settings.chats.folder")
      : item?.kind === "closed"
        ? t("roster.archiveUi.closed")
        : t("roster.page.chat");
  const milestones =
    item === undefined
      ? []
      : [
          { date: item.created, label: t("roster.archiveUi.started") },
          { date: item.active, label: t("roster.archiveUi.lastActive") },
          { date: item.archived, label: t("roster.archiveUi.archivedAt") },
        ].filter(
          (entry): entry is { date: number; label: string } =>
            entry.date !== undefined,
        );
  return (
    <aside
      aria-label={t("roster.archiveUi.details")}
      className={cn(
        `
          min-w-0 flex-col gap-5 rounded-2xl bg-surface-raised p-6
          lg:flex lg:flex-1
        `,
        drillIn ? "flex" : "hidden",
      )}
    >
      <Button
        ref={backRef}
        variant="ghost"
        size="sm"
        className="
          -ml-2 self-start
          lg:hidden
        "
        onClick={onBack}
      >
        <ArrowLeft className="size-4" aria-hidden="true" />
        {t("roster.archiveUi.back")}
      </Button>
      {item === undefined ? (
        <p className="py-20 text-center text-sm text-muted-foreground">
          {t("roster.archiveUi.select")}
        </p>
      ) : (
        <>
          <div className="flex items-center justify-between gap-3">
            <ArchiveMark item={item} />
            <Badge
              variant="secondary"
              className="bg-background text-foreground"
            >
              {kind}
            </Badge>
          </div>
          <div className="flex flex-col gap-2">
            <p className="text-xl font-semibold tracking-tight text-foreground">
              <ArchiveText text={item.title} term={term} />
            </p>
            <p className="text-xs leading-normal text-muted-foreground">
              {item.kind === "closed"
                ? t("roster.archiveUi.closedHelp")
                : item.kind === "folder"
                  ? t("roster.archiveUi.folderHelp", { count: item.returning })
                  : t("roster.archiveUi.chatHelp")}
            </p>
          </div>
          <dl
            className="
              grid grid-cols-3 gap-x-3 gap-y-4 rounded-xl bg-background p-4
              text-xs leading-normal
            "
          >
            {/* A chat with friends has no bots of its own here. */}
            {item.roomId !== undefined && item.bots.length === 0 ? null : (
              <>
                <dt className="text-muted-foreground">
                  {t("roster.archiveUi.bots")}
                </dt>
                <dd
                  className="
                    col-span-2 flex flex-wrap items-center gap-2 wrap-anywhere
                  "
                >
                  {item.bots.length === 0
                    ? t("roster.archiveUi.unknown")
                    : item.bots.map(({ id, name }, at) => (
                        <span
                          key={`${String(id)}:${String(at)}`}
                          className="inline-flex items-center gap-1"
                        >
                          <ChatAvatar names={[name]} botIds={[id]} />
                          {name}
                        </span>
                      ))}
                </dd>
              </>
            )}
            {item.people.length > 0 ? (
              <>
                <dt className="text-muted-foreground">
                  {t("roster.archiveUi.people")}
                </dt>
                <dd className="col-span-2 wrap-anywhere">
                  {item.people.join(", ")}
                </dd>
              </>
            ) : null}
            <dt className="text-muted-foreground">
              {item.kind === "closed"
                ? t("roster.archiveUi.previousLocation")
                : t("roster.archiveUi.location")}
            </dt>
            <dd className="col-span-2 wrap-anywhere">
              <ArchiveText text={item.location} term={term} />
            </dd>
            <dt className="text-muted-foreground">
              {t("roster.messages.title")}
            </dt>
            <dd className="col-span-2">
              {item.messageCount === undefined
                ? t("roster.archiveUi.unknown")
                : t("roster.archiveUi.messages", { count: item.messageCount })}
              {item.kind === "folder"
                ? ` · ${t("roster.archiveUi.wholeFolder")}`
                : null}
            </dd>
          </dl>
          {item.match === undefined ? null : (
            <div className="rounded-xl bg-background p-4 text-xs leading-normal">
              <p className="mb-2 text-muted-foreground">
                {t("roster.archiveUi.match")}
              </p>
              <p className="wrap-break-word">
                <ArchiveText text={item.match.snippet} term={term} />
              </p>
            </div>
          )}
          {milestones.length === 0 ? null : (
            <ol className="flex flex-col gap-4 text-xs">
              {milestones.map(({ date, label }) => (
                <li key={label} className="flex gap-3">
                  <span
                    aria-hidden="true"
                    className="
                      mt-1 h-1 w-1 shrink-0 rounded-full bg-muted-foreground
                    "
                  />
                  <span className="flex flex-col gap-1">
                    <time
                      dateTime={new Date(date).toISOString()}
                      className="font-medium text-foreground"
                    >
                      {fullDate(date)}
                    </time>
                    <span className="text-muted-foreground">{label}</span>
                  </span>
                </li>
              ))}
            </ol>
          )}
          <div className="mt-auto flex flex-col gap-2 pt-3">
            {item.kind === "closed" ? (
              <Button
                onClick={onHistory}
                aria-label={t("settings.archived.historyOf", {
                  title: item.title,
                })}
                className="w-full rounded-full"
              >
                <History className="size-4" aria-hidden="true" />
                {t("menu.viewHistory")}
              </Button>
            ) : (
              <Button
                disabled={!canRestore || busy}
                onClick={onRestore}
                aria-label={t("settings.archived.restoreOf", {
                  title: item.title,
                })}
                aria-description={item.detail}
                className="w-full rounded-full"
              >
                <ArchiveRestore className="size-4" aria-hidden="true" />
                {busy
                  ? t("settings.archived.restoring")
                  : item.kind === "folder"
                    ? t("roster.archiveUi.restoreFolder")
                    : t("roster.archiveUi.restoreChat")}
              </Button>
            )}
            <p
              className="
                text-center text-xs leading-normal text-muted-foreground
              "
            >
              {item.kind === "closed"
                ? t("roster.archiveUi.readOnly")
                : item.kind === "folder"
                  ? t("roster.archiveUi.folderExclusions")
                  : t("roster.archiveUi.restoreFirst")}
            </p>
            {problem === undefined ? null : (
              <p role="alert" className="text-xs text-destructive">
                {problem}
              </p>
            )}
          </div>
        </>
      )}
    </aside>
  );
}
