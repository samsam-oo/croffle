import {
  ChevronDown,
  ChevronRight,
  ChevronUp,
  FileCode2,
  Maximize2,
} from "lucide-react";
import { useId, useState } from "react";

import { useT } from "../../i18n";
import { Button, cn } from "../../ui";
import { PlainText } from "../chat/PlainText";
import { Lines, Loading } from "./Lines";
import { useBody, useFiles } from "./useWorkDetail";
import type { Tab } from "./views";
import { Counts } from "./WorkIcon";
import { linesOf, splitPath, type ChangedFile, type WorkDetail } from "./work";

/** How many lines of a file show in the card. */
const SHOWN_LINES = 10;

/** The start of the edits of `file`, and the way to all of them. */
function Preview({
  workId,
  file,
  name,
  onOpen,
}: {
  readonly workId: number;
  readonly file: ChangedFile;
  readonly name: string;
  readonly onOpen: () => void;
}) {
  const t = useT();
  const { body, failed, retry } = useBody(workId, file.steps[0] ?? 0);
  if (body === null) return <Loading failed={failed} onRetry={retry} />;
  const lines = linesOf(body.text);
  return (
    <div className="flex min-w-0 animate-fade-in flex-col px-2 pb-2">
      {lines.length === 0 ? null : (
        <Lines
          edit
          lines={lines.slice(0, SHOWN_LINES)}
          label={t("work.editsOf", { name })}
        />
      )}
      {lines.length > SHOWN_LINES || file.edits > 1 || body.cut ? (
        <Button variant="ghost" className="font-normal" onClick={onOpen}>
          {t("work.allLines", { count: file.added + file.removed })}
          <Maximize2 aria-hidden="true" className="size-4" />
        </Button>
      ) : null}
    </div>
  );
}

/** One changed file, which opens to the start of its edits. */
function FileRow({
  workId,
  file,
  folder,
  open,
  onToggle,
  onOpen,
}: {
  readonly workId: number;
  readonly file: ChangedFile;
  readonly folder: string;
  readonly open: boolean;
  readonly onToggle: () => void;
  readonly onOpen: () => void;
}) {
  const bodyId = useId();
  const { name, dir } = splitPath(file.file, folder);
  const Chevron = open ? ChevronDown : ChevronRight;
  return (
    <li className="flex min-w-0 flex-col border-t border-border">
      <Button
        variant="ghost"
        aria-expanded={open}
        aria-controls={open ? bodyId : undefined}
        title={file.file}
        onClick={onToggle}
        className="
          w-full min-w-0 justify-start gap-2 card-line px-3 font-normal
          hover:bg-foreground/4
          active:bg-foreground/8
          pointer-coarse:text-base
        "
      >
        <FileCode2 aria-hidden="true" className="size-4 shrink-0" />
        <span className="max-w-3/4 truncate font-mono text-foreground">
          <PlainText text={name} />
        </span>
        <Chevron aria-hidden="true" className="-ml-1 size-4 shrink-0" />
        <span className="min-w-0 flex-1 truncate text-left font-mono text-xs">
          <PlainText text={dir} />
        </span>
        <Counts added={file.added} removed={file.removed} />
      </Button>
      {open ? (
        <div id={bodyId}>
          <Preview workId={workId} file={file} name={name} onOpen={onOpen} />
        </div>
      ) : null}
    </li>
  );
}

/**
 * The files a session changed, as one card: the latest four first, the others
 * and the start of each only when asked for. One is open at a time.
 */
export function FilesCard({
  detail: { work, folder, changed, files: first },
  onOpen,
}: {
  readonly detail: WorkDetail;
  readonly onOpen: (tab: Tab) => void;
}) {
  const t = useT();
  const [pages, setPages] = useState(0);
  const [shown, setShown] = useState<string | null>(null);
  const all = useFiles(work.id, pages, pages > 0);
  if (changed.files === 0) return null;
  const expanded = pages > 0;
  const files = expanded && all.files !== null ? all.files : first;
  const left = changed.files - files.length;
  return (
    <section
      aria-label={t("work.files", { count: changed.files })}
      className="rounded-xl bg-surface-raised"
    >
      <div
        className={cn(
          `
            flex min-h-12 items-center gap-3 rounded-t-xl bg-surface-raised px-3
            text-sm font-semibold
          `,
          expanded && "sticky top-0 z-sticky",
        )}
      >
        <h3 className="min-w-0 flex-1 truncate">
          {t("work.files", { count: changed.files })}
        </h3>
        {expanded ? (
          <Button
            variant="ghost"
            size="sm"
            className="font-normal"
            onClick={() => {
              setPages(0);
            }}
          >
            {t("work.fold")}
            <ChevronUp aria-hidden="true" className="size-4" />
          </Button>
        ) : null}
        <Counts added={changed.added} removed={changed.removed} />
      </div>
      <ul className="flex min-w-0 flex-col">
        {files.map((file) => (
          <FileRow
            key={file.file}
            workId={work.id}
            file={file}
            folder={folder}
            open={shown === file.file}
            onToggle={() => {
              setShown(shown === file.file ? null : file.file);
            }}
            onOpen={() => {
              onOpen({ kind: "file", id: work.id, file: file.file, folder });
            }}
          />
        ))}
      </ul>
      {expanded && (all.failed || all.files === null) ? (
        <Loading failed={all.failed} onRetry={all.retry} />
      ) : left > 0 ? (
        <Button
          variant="ghost"
          className="
            w-full card-last-line border-t border-border font-normal
            hover:bg-foreground/4
            active:bg-foreground/8
          "
          onClick={() => {
            setPages(pages + 1);
          }}
        >
          {t("work.moreFiles", { count: left })}
          <ChevronDown aria-hidden="true" className="size-4" />
        </Button>
      ) : null}
    </section>
  );
}

/** The same as one line, where there is room for no more. */
export function FilesLine({
  detail: { changed },
  onPress,
}: {
  readonly detail: WorkDetail;
  readonly onPress: () => void;
}) {
  const t = useT();
  return changed.files === 0 ? null : (
    <Button
      variant="ghost"
      onClick={onPress}
      className="
        w-full justify-start gap-2 rounded-xl bg-surface-raised px-3
        text-foreground
        hover:bg-accent
        active:bg-accent
      "
    >
      <span className="min-w-0 flex-1 truncate text-left">
        {t("work.files", { count: changed.files })}
      </span>
      <Counts added={changed.added} removed={changed.removed} />
      <ChevronRight aria-hidden="true" className="size-4 shrink-0" />
    </Button>
  );
}
