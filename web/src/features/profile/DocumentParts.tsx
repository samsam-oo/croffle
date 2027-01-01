/** What a document of a bot and a shared skill in Settings show alike. */
import { ChevronRight } from "lucide-react";

import { dateFormat, t } from "../../i18n";
import { Badge, Button } from "../../ui";
import { Markdown } from "../chat/Markdown";
import { PlainText } from "../chat/PlainText";
import { Problem } from "../settings/Problem";
import type { Page, Revision } from "./api";

export const documentDate = dateFormat({
  dateStyle: "medium",
  timeStyle: "short",
});
/** The versions on one page of a history. */
export const VERSIONS = 10;
/** The engine lists nothing further on. */
const LAST_OFFSET = 10_000;

export function Pending({
  error,
  refresh,
}: {
  readonly error: string | null;
  readonly refresh: () => void;
}) {
  return error === null ? (
    <p role="status" className="text-sm text-muted-foreground">
      {t("common.loading")}
    </p>
  ) : (
    <Problem onRetry={refresh}>{error}</Problem>
  );
}

export function DocumentText({
  summary,
  content,
}: {
  readonly summary: string;
  readonly content: string;
}) {
  return (
    <>
      {summary !== "" && summary !== content && (
        <p
          className="
            text-sm wrap-anywhere whitespace-pre-wrap text-muted-foreground
            select-text
          "
        >
          <PlainText text={summary} />
        </p>
      )}
      {content.trim() === "" ? (
        <p className="text-sm text-muted-foreground">
          {t("profile.document.empty")}
        </p>
      ) : (
        <div
          className="
            flex min-w-0 flex-col gap-3 text-base leading-normal wrap-anywhere
            whitespace-pre-wrap select-text
          "
        >
          <Markdown text={content} />
        </div>
      )}
    </>
  );
}

/** The versions from `offset` on; the newest of all is the current one. */
export function VersionList({
  data,
  offset,
  onPage,
  onVersion,
}: {
  readonly data: Page<Revision>;
  readonly offset: number;
  readonly onPage: (offset: number) => void;
  /** Opens a version; none is the current one. */
  readonly onVersion: (version?: number) => void;
}) {
  const more = offset + data.items.length < data.total;
  return (
    <section className="flex flex-col gap-1">
      {data.items.map(({ version, updated_at }, index) => {
        const current = offset === 0 && index === 0;
        const updated = documentDate(new Date(updated_at));
        const name = t("profile.version", { version: String(version) });
        return (
          <Button
            key={version}
            variant="ghost"
            aria-label={[name, current && t("profile.version.current"), updated]
              .filter((part) => part !== false)
              .join(", ")}
            className="flex-wrap justify-start px-2 py-2 text-foreground"
            onClick={() => {
              onVersion(current ? undefined : version);
            }}
          >
            {name}
            {current && (
              <Badge variant="secondary">{t("profile.version.current")}</Badge>
            )}
            <time
              dateTime={updated_at}
              className="ml-auto text-xs font-normal text-muted-foreground"
            >
              {updated}
            </time>
            <ChevronRight
              aria-hidden="true"
              className="size-4 text-muted-foreground"
            />
          </Button>
        );
      })}
      {(offset > 0 || more) && (
        <div className="mt-2 flex flex-wrap items-center justify-between gap-2">
          <Button
            size="sm"
            variant="outline"
            disabled={offset === 0}
            onClick={() => {
              onPage(offset - VERSIONS);
            }}
          >
            {t("profile.version.newer")}
          </Button>
          <span className="text-xs text-muted-foreground">
            {t("profile.range", {
              from: offset + 1,
              to: offset + data.items.length,
              total: data.total,
            })}
          </span>
          <Button
            size="sm"
            variant="outline"
            disabled={!more || offset >= LAST_OFFSET}
            onClick={() => {
              onPage(offset + VERSIONS);
            }}
          >
            {t("profile.version.older")}
          </Button>
        </div>
      )}
      {more && offset >= LAST_OFFSET && (
        <p className="text-xs text-muted-foreground">
          {t("profile.version.limit")}
        </p>
      )}
    </section>
  );
}

/** Turns the pages of a list, once it has more than one. */
export function Pager({
  offset,
  count,
  total,
  size,
  onOffset,
}: {
  readonly offset: number;
  /** The items shown. */
  readonly count: number;
  readonly total: number;
  /** The most items of a page. */
  readonly size: number;
  readonly onOffset: (offset: number) => void;
}) {
  if (total <= size && offset === 0) return null;
  return (
    <div className="flex items-center justify-between gap-2">
      <Button
        variant="outline"
        size="sm"
        disabled={offset === 0}
        onClick={() => {
          onOffset(Math.max(0, offset - size));
        }}
      >
        {t("profile.pager.previous")}
      </Button>
      <span
        role="status"
        className="text-xs text-muted-foreground tabular-nums"
      >
        {count > 0
          ? t("profile.range", { from: offset + 1, to: offset + count, total })
          : t("profile.pager.end")}
      </span>
      <Button
        variant="outline"
        size="sm"
        disabled={offset + size >= total}
        onClick={() => {
          onOffset(offset + size);
        }}
      >
        {t("profile.pager.next")}
      </Button>
    </div>
  );
}
