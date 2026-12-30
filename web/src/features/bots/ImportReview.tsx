import { ChevronLeft, ChevronRight } from "lucide-react";
import { Fragment, memo, useId, useState, type ReactNode } from "react";

import {
  dateFormat,
  formatNumber,
  t,
  tx,
  useLocale,
  type PlainKey,
} from "../../i18n";
import { Button, Checkbox, cn, Input, Textarea } from "../../ui";
import { PlainText } from "../chat/PlainText";
import { byteLength, reveal } from "../chat/text";
import { MAX_DOCUMENT_BYTES, MAX_ENABLED_SKILL_BYTES } from "../profile/api";
import { Problem } from "../settings/Problem";
import type { ImportedMessage, ImportItem } from "./botImport";

type EntryProblem = PlainKey | "bots.review.problem.long";

export interface Entry {
  readonly index: number;
  readonly item: ImportItem;
  readonly included: boolean;
  readonly problem: EntryProblem | null;
  readonly longSkill: boolean;
}

/** Keep oversized items intact so the user can edit or exclude them. */
export function entry(
  index: number,
  item: ImportItem,
  included: boolean,
): Entry {
  let problem: EntryProblem | null = null;
  let longSkill = false;
  if (item.kind === "chat") {
    if (!/^[^\p{Cc}]{1,80}$/u.test(item.title.trim())) {
      problem = "bots.review.problem.chatTitle";
    } else if (item.messages.length > 50_000) {
      problem = "bots.review.problem.chatLong";
    }
  } else {
    if (item.kind === "skill" || item.kind === "note") {
      if (!/^[^\p{Cc}]{1,180}$/u.test(item.title.trim())) {
        problem =
          item.kind === "note"
            ? "bots.review.problem.noteTitle"
            : "bots.review.problem.skillTitle";
      } else if (item.kind === "skill") {
        if (!item.summary.trim()) problem = "bots.review.problem.noSummary";
        else if (byteLength(item.summary) > 512) {
          problem = "bots.review.problem.summaryLong";
        }
      }
    }
    const bytes = byteLength(item.content);
    if (!item.content.trim()) {
      problem = "bots.review.problem.empty";
    } else if (bytes > MAX_DOCUMENT_BYTES) {
      problem = "bots.review.problem.long";
    } else if (item.kind === "skill" && bytes > MAX_ENABLED_SKILL_BYTES) {
      longSkill = true;
    }
  }
  return { index, item, problem, included, longSkill };
}

function problemText(problem: EntryProblem): string {
  return problem === "bots.review.problem.long"
    ? t(problem, { size: MAX_DOCUMENT_BYTES })
    : t(problem);
}

/** Page the preview, never the data being imported. */
export function ReviewPages({
  items,
  count,
  pageSize = 10,
  children,
}: {
  /** What the pages are of, as the buttons name it. */
  readonly items: PlainKey;
  readonly count: number;
  readonly pageSize?: number;
  readonly children: (start: number, end: number) => ReactNode;
}) {
  const [start, setStart] = useState(0);
  const end = Math.min(start + pageSize, count);
  return (
    <>
      {count > pageSize ? (
        <div className="flex items-center justify-between gap-1 px-1">
          <Button
            size="icon"
            variant="ghost"
            aria-label={t("bots.pages.previous", { items: t(items) })}
            disabled={!start}
            onClick={() => {
              setStart(start - pageSize);
            }}
          >
            <ChevronLeft aria-hidden="true" className="size-4" />
          </Button>
          <span
            className="text-center text-xs text-muted-foreground tabular-nums"
            aria-live="polite"
          >
            {tx("bots.pages.range", {
              range:
                pageSize > 1
                  ? `${formatNumber(start + 1)}–${formatNumber(end)}`
                  : end,
              total: (
                <span className="inline-block">
                  {t("bots.pages.total", { total: count })}
                </span>
              ),
            })}
          </span>
          <Button
            size="icon"
            variant="ghost"
            aria-label={t("bots.pages.next", { items: t(items) })}
            disabled={end === count}
            onClick={() => {
              setStart(end);
            }}
          >
            <ChevronRight aria-hidden="true" className="size-4" />
          </Button>
        </div>
      ) : null}
      {children(start, end)}
    </>
  );
}

const date = dateFormat({ dateStyle: "medium", timeStyle: "medium" });

// A single message can be a MiB, and each hidden control can yield a span.
// Move page breaks before, rather than through, UTF-16 surrogate pairs.
function boundary(text: string, index: number) {
  const unit = text.charCodeAt(index);
  return unit >= 0xdc00 && unit <= 0xdfff ? index - 1 : index;
}

const Transcript = memo(function Transcript({
  messages,
}: {
  readonly messages: readonly ImportedMessage[];
}) {
  useLocale();
  return (
    <ReviewPages items="bots.items.messages" count={messages.length}>
      {(start, end) => (
        <ol
          key={start}
          start={start + 1}
          aria-label={t("bots.review.messages")}
          tabIndex={0}
          className="
            flex exact-request min-w-0 flex-col gap-4 overflow-y-auto text-sm
          "
        >
          {messages
            .slice(start, end)
            .map(({ role, text, images, created_at_ms: at }, index) => (
              <li key={index} className="flex min-w-0 flex-col gap-1">
                <div className="flex flex-wrap items-baseline gap-x-2 gap-y-0.5">
                  <span className="font-medium">
                    {role === "user"
                      ? t("bots.review.user")
                      : t("bots.review.assistant")}
                  </span>
                  {at ? (
                    <time
                      dateTime={new Date(at).toISOString()}
                      className="text-xs wrap-anywhere text-muted-foreground"
                    >
                      {date(at)}
                    </time>
                  ) : (
                    <span className="text-xs text-muted-foreground">
                      {t("bots.review.undated")}
                    </span>
                  )}
                </div>
                {text ? (
                  <ReviewPages
                    items="bots.items.messageParts"
                    count={text.length}
                    pageSize={4096}
                  >
                    {(from, to) => (
                      <p className="wrap-anywhere whitespace-pre-wrap">
                        <PlainText
                          strict
                          text={text.slice(
                            boundary(text, from),
                            boundary(text, to),
                          )}
                        />
                      </p>
                    )}
                  </ReviewPages>
                ) : null}
                {images?.length ? (
                  <ReviewPages
                    items="bots.items.images"
                    count={images.length}
                    pageSize={1}
                  >
                    {(position) => {
                      const image = images[position];
                      return image ? (
                        <img
                          alt={t("bots.review.image", {
                            number: position + 1,
                            total: images.length,
                          })}
                          className="
                            image-alone max-w-full rounded-lg object-contain
                          "
                          src={`data:${image.mime};base64,${image.data}`}
                          loading="lazy"
                          decoding="async"
                        />
                      ) : null;
                    }}
                  </ReviewPages>
                ) : null}
              </li>
            ))}
        </ol>
      )}
    </ReviewPages>
  );
});

const labels = {
  soul: "bots.review.soul",
  memory: "bots.review.memory",
  skill: "bots.review.skill",
  note: "bots.review.note",
} as const satisfies Record<string, PlainKey>;

const titleLabels = {
  chat: "bots.review.chatTitle",
  note: "bots.review.noteTitle",
  skill: "bots.review.skillTitle",
} as const satisfies Record<string, PlainKey>;

const includeLabels = {
  chat: "bots.review.includeChat",
  note: "bots.review.includeNote",
  skill: "bots.review.includeSkill",
} as const;

// Bound the preview of invalid titles, not the editable value. Every valid
// title (up to 180 code points) fits even if it consists of surrogate pairs.
function reviewTitle(title: string) {
  const preview =
    title.length > 360 ? `${title.slice(0, boundary(title, 360))}…` : title;
  return reveal(preview, true)
    .map((part) => (part.hidden ? part.code : part.text))
    .join("");
}

export const ReviewItem = memo(function ReviewItem({
  row,
  open,
  onReview,
  update,
}: {
  readonly row: Entry;
  readonly open: boolean;
  readonly onReview: (index: number | null) => void;
  readonly update: (row: Entry) => void;
}) {
  useLocale();
  const { item, included, index } = row;
  const sourceId = useId();
  const title =
    "title" in item
      ? reviewTitle(item.title || item.source)
      : t(labels[item.kind]);
  const label =
    "title" in item
      ? t(includeLabels[item.kind], { title })
      : item.kind === "soul"
        ? t("bots.review.includeSoul")
        : t("bots.review.includeMemory");
  return (
    <div
      role="group"
      aria-labelledby={sourceId}
      className="flex min-w-0 flex-col gap-3 py-2"
    >
      <div className="flex min-w-0 items-start gap-2">
        <div className="flex min-w-0 flex-1 flex-col">
          <Checkbox
            label={title}
            aria-label={label}
            className={cn(
              "text-base font-medium",
              !open && "*:last:line-clamp-2",
            )}
            checked={included}
            onCheckedChange={(next) => {
              update({ ...row, included: next });
            }}
          />
          <div
            className={cn(
              "flex gap-x-2 gap-y-1 pl-8 text-xs text-muted-foreground",
              open && "flex-wrap",
            )}
          >
            {item.kind === "chat" ? (
              <span className="shrink-0 font-medium">
                {t("bots.review.messageCount", { count: item.messages.length })}
              </span>
            ) : null}
            <span
              id={sourceId}
              className={cn(open ? "text-balance wrap-anywhere" : "truncate")}
            >
              {open ? (
                item.source.split(/(?<=\/)/u).map((part, i) => (
                  <Fragment key={i}>
                    {i ? <wbr /> : null}
                    <PlainText text={part} strict />
                  </Fragment>
                ))
              ) : (
                <PlainText text={item.source} strict />
              )}
            </span>
          </div>
        </div>
        <Button
          variant="ghost"
          size="sm"
          className="w-16 px-2 text-sm"
          aria-describedby={sourceId}
          aria-expanded={open}
          onClick={() => {
            onReview(open ? null : index);
          }}
        >
          {open ? t("bots.review.hide") : t("bots.review.open")}
        </Button>
      </div>
      {open ? (
        <>
          {"title" in item ? (
            <label className="flex flex-col gap-1 text-sm">
              {t(titleLabels[item.kind])}
              <Input
                value={item.title}
                autoComplete="off"
                onChange={(event) => {
                  update(
                    entry(
                      index,
                      { ...item, title: event.target.value },
                      included,
                    ),
                  );
                }}
              />
            </label>
          ) : null}
          {item.kind === "skill" ? (
            <label className="flex flex-col gap-1 text-sm">
              {t("bots.review.skillSummary")}
              <Textarea
                value={item.summary}
                autoComplete="off"
                spellCheck={false}
                onChange={(event) => {
                  update(
                    entry(
                      index,
                      { ...item, summary: event.target.value },
                      included,
                    ),
                  );
                }}
              />
            </label>
          ) : null}
          {item.kind === "chat" ? (
            <Transcript messages={item.messages} />
          ) : (
            <label className="flex flex-col gap-1 text-sm">
              {t(labels[item.kind])}
              <Textarea
                rows={4}
                className="composer-field-large"
                value={item.content}
                autoComplete="off"
                spellCheck={false}
                onChange={(event) => {
                  update(
                    entry(
                      index,
                      { ...item, content: event.target.value },
                      included,
                    ),
                  );
                }}
              />
            </label>
          )}
        </>
      ) : null}
      {included && row.longSkill && row.problem === null && (
        <p className="text-xs text-muted-foreground">
          {t("bots.review.skillOff", { size: MAX_ENABLED_SKILL_BYTES })}
        </p>
      )}
      <Problem>
        {included ? row.problem && problemText(row.problem) : null}
      </Problem>
    </div>
  );
});
