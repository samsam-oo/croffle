import { memo, useState, type ReactNode } from "react";

import { Button, Checkbox, Input, Textarea } from "../../ui";
import { PlainText } from "../chat/PlainText";
import { byteLength } from "../chat/text";
import { Problem } from "../settings/Problem";
import type { ImportedMessage, ImportItem } from "./botImport";

export interface Entry {
  readonly index: number;
  readonly item: ImportItem;
  readonly included: boolean;
  readonly problem: string | null;
}

/** Keep oversized items intact so the user can edit or exclude them. */
export function entry(
  index: number,
  item: ImportItem,
  included: boolean,
): Entry {
  let problem: string | null = null;
  if (item.kind === "chat") {
    if (!/^[^\p{Cc}]{1,80}$/u.test(item.title.trim())) {
      problem = "Use a one-line chat title of 1 to 80 characters.";
    } else if (item.messages.length > 50_000) {
      problem = "This chat exceeds 50,000 messages. Deselect it to continue.";
    }
  } else {
    if (item.kind === "skill" || item.kind === "note") {
      if (!/^[^\p{Cc}]{1,180}$/u.test(item.title.trim())) {
        problem = `Use a one-line ${item.kind} title of 1 to 180 characters.`;
      } else if (item.kind === "skill") {
        if (!item.summary.trim()) problem = "Enter a skill summary.";
        else if (byteLength(item.summary) > 512) {
          problem = "Shorten the skill summary to 512 bytes or less.";
        }
      }
    }
    if (!item.content.trim()) {
      problem = "Enter some text or deselect this item.";
    } else if (
      byteLength(item.content) > (item.kind === "note" ? 65_536 : 8192)
    ) {
      problem = `Shorten the text to ${item.kind === "note" ? "65,536" : "8,192"} bytes or less, or deselect this item.`;
    }
  }
  return { index, item, problem, included };
}

/** Page the preview, never the data being imported. */
export function ReviewPages({
  label,
  count,
  pageSize = 10,
  children,
}: {
  readonly label: string;
  readonly count: number;
  readonly pageSize?: number;
  readonly children: (start: number, end: number) => ReactNode;
}) {
  const [start, setStart] = useState(0);
  const end = Math.min(start + pageSize, count);
  return (
    <>
      {count > pageSize ? (
        <div className="flex flex-wrap items-center justify-between gap-1">
          <Button
            size="sm"
            variant="ghost"
            aria-label={`Previous ${label}`}
            disabled={!start}
            onClick={() => {
              setStart(start - pageSize);
            }}
          >
            Previous
          </Button>
          <span className="text-xs text-muted-foreground" aria-live="polite">
            {pageSize > 1 ? `${String(start + 1)}–` : null}
            {end} of {count}
          </span>
          <Button
            size="sm"
            variant="ghost"
            aria-label={`Next ${label}`}
            disabled={end === count}
            onClick={() => {
              setStart(end);
            }}
          >
            Next
          </Button>
        </div>
      ) : null}
      {children(start, end)}
    </>
  );
}

const date = new Intl.DateTimeFormat(undefined, {
  dateStyle: "medium",
  timeStyle: "medium",
});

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
  return (
    <ReviewPages label="messages" count={messages.length}>
      {(start, end) => (
        <ol
          key={start}
          start={start + 1}
          aria-label="Messages"
          tabIndex={0}
          className="flex exact-request flex-col gap-3 overflow-y-auto text-sm"
        >
          {messages
            .slice(start, end)
            .map(({ role, text, images, created_at_ms: at }, index) => (
              <li key={index} className="flex flex-col gap-1">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="font-medium">
                    {role === "user" ? "User" : "Assistant"}
                  </span>
                  {at ? (
                    <time
                      dateTime={new Date(at).toISOString()}
                      className="text-xs text-muted-foreground"
                    >
                      {date.format(at)}
                    </time>
                  ) : (
                    <span className="text-xs text-muted-foreground">
                      Date unknown
                    </span>
                  )}
                </div>
                {text ? (
                  <ReviewPages
                    label="message part"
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
                  <ReviewPages label="image" count={images.length} pageSize={1}>
                    {(position) => {
                      const image = images[position];
                      return image ? (
                        <img
                          alt={`Image ${String(position + 1)} of ${String(images.length)}`}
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
  soul: "Personality",
  memory: "Memory",
  skill: "Skill content",
  note: "Note content",
};

export const ReviewItem = memo(function ReviewItem({
  row,
  expanded,
  update,
}: {
  readonly row: Entry;
  readonly expanded: boolean;
  readonly update: (row: Entry) => void;
}) {
  const { item, included, index } = row;
  const [open, setOpen] = useState(expanded);
  const label =
    "title" in item
      ? `Include ${item.kind}: ${item.title.slice(0, 360) || item.source}`
      : item.kind === "soul"
        ? "Include personality"
        : "Include memory";
  return (
    <div
      role="group"
      aria-label={item.source}
      className="flex min-w-0 flex-col gap-2 rounded-xl bg-surface p-3"
    >
      <div className="flex items-center justify-between gap-2">
        <Checkbox
          label={label}
          checked={included}
          onCheckedChange={(next) => {
            update({ ...row, included: next });
          }}
        />
        <Button
          variant="ghost"
          size="sm"
          aria-expanded={open}
          onClick={() => {
            setOpen(!open);
          }}
        >
          {open ? "Hide" : "Review"}
        </Button>
      </div>
      <p className="text-xs wrap-anywhere text-muted-foreground">
        {item.kind === "chat"
          ? `${String(item.messages.length)} ${item.messages.length === 1 ? "message" : "messages"} · `
          : null}
        <PlainText text={item.source} strict />
      </p>
      {open ? (
        <>
          {"title" in item ? (
            <label className="flex flex-col gap-1 text-sm">
              {item.kind === "chat"
                ? "Chat title"
                : item.kind === "note"
                  ? "Note title"
                  : "Skill title"}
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
              Skill summary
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
              {labels[item.kind]}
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
      <Problem>{included ? row.problem : null}</Problem>
    </div>
  );
});
