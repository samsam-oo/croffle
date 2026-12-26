import { ChevronRight, FileClock, Puzzle } from "lucide-react";
import { useCallback, useState, type ReactNode } from "react";

import { Badge, Button } from "../../ui";
import { PlainText } from "../chat/PlainText";
import { Problem } from "../settings/Problem";
import {
  listActivity,
  listEntries,
  type Activity,
  type BrowseProps,
  type Entry,
  type Page,
} from "./api";
import { useProfileRead } from "./useProfileRead";

const PAGE = 20;

interface PageState<T> {
  readonly data: (Page<T> & { readonly offset: number }) | undefined;
  readonly error: string | null;
  readonly refresh: () => void;
  readonly setOffset: (offset: number) => void;
}

function usePage<T>(
  { engine, bot, profile }: BrowseProps,
  list: (
    key: string,
    botId: number,
    offset: number,
    limit: number,
  ) => Promise<Page<T>>,
) {
  const [offset, setOffset] = useState(0);
  const read = useCallback(
    async (key: string, id: number) => ({
      ...(await list(key, id, offset, PAGE)),
      offset,
    }),
    [list, offset],
  );
  const { data, error, refresh } = useProfileRead(
    engine.key,
    bot.id,
    read,
    profile,
  );
  return { data, error, refresh, setOffset };
}

function Rows<T>({
  page: { data, error, refresh, setOffset },
  empty,
  children,
}: {
  readonly page: PageState<T>;
  readonly empty: string;
  readonly children: (item: T) => ReactNode;
}) {
  return (
    <div className="flex flex-col gap-2">
      <Problem onRetry={refresh}>{error}</Problem>
      {data === undefined ? (
        error === null && <p role="status">Loading…</p>
      ) : (
        <>
          {data.total > PAGE || data.offset > 0 ? (
            <div className="flex items-center justify-between gap-2">
              <Button
                variant="outline"
                size="sm"
                disabled={data.offset === 0}
                onClick={() => {
                  setOffset(Math.max(0, data.offset - PAGE));
                }}
              >
                Previous
              </Button>
              <span
                role="status"
                className="text-xs text-muted-foreground tabular-nums"
              >
                {data.items.length > 0
                  ? `${String(data.offset + 1)}–${String(data.offset + data.items.length)} of ${data.total.toLocaleString()}`
                  : "No more items"}
              </span>
              <Button
                variant="outline"
                size="sm"
                disabled={data.offset + PAGE >= data.total}
                onClick={() => {
                  setOffset(data.offset + PAGE);
                }}
              >
                Next
              </Button>
            </div>
          ) : null}
          {data.total === 0 ? (
            <p className="py-4 text-sm text-muted-foreground">{empty}</p>
          ) : (
            <ul>{data.items.map(children)}</ul>
          )}
        </>
      )}
    </div>
  );
}

function listSkills(key: string, id: number, offset: number, limit: number) {
  return listEntries(key, id, "skills", "", offset, limit);
}

/** The first page supplies the skill count on About as well. */
export function useSkills(props: BrowseProps) {
  return usePage(props, listSkills);
}

export function Skills({
  page,
  onOpen,
}: {
  readonly page: PageState<Entry>;
  readonly onOpen: BrowseProps["onOpen"];
}) {
  return (
    <Rows<Entry> page={page} empty="No skills yet.">
      {(entry) => (
        <li key={entry.id}>
          <Button
            variant="ghost"
            className="
              w-full justify-start gap-3 rounded-xl px-2 py-3 text-left
              whitespace-normal text-foreground
            "
            onClick={() => {
              onOpen(entry.id);
            }}
          >
            <Puzzle
              aria-hidden="true"
              className="size-4 shrink-0 text-muted-foreground"
            />
            <span className="min-w-0 flex-1 wrap-anywhere">
              <bdi className="block text-base">
                <PlainText text={entry.title} />
              </bdi>
              <span className="line-clamp-2 font-normal text-muted-foreground">
                <PlainText text={entry.summary || entry.snippet} />
              </span>
            </span>
            <Badge variant={entry.enabled ? "success" : "secondary"}>
              {entry.enabled ? "Enabled" : "Disabled"}
            </Badge>
            <ChevronRight
              aria-hidden="true"
              className="size-4 shrink-0 text-muted-foreground"
            />
          </Button>
        </li>
      )}
    </Rows>
  );
}

const stamp = new Intl.DateTimeFormat(undefined, {
  dateStyle: "medium",
  timeStyle: "short",
});

export function ActivityList(props: BrowseProps) {
  const page = usePage(props, listActivity);
  return (
    <Rows<Activity> page={page} empty="No changes to show yet.">
      {(item) => (
        <li key={`${String(item.id)}:${String(item.version)}`}>
          <Button
            variant="ghost"
            className="
              w-full justify-start gap-3 rounded-xl px-2 py-3 text-left
              whitespace-normal text-foreground
            "
            onClick={() => {
              props.onOpen(item.id);
            }}
          >
            <FileClock
              aria-hidden="true"
              className="size-4 shrink-0 text-muted-foreground"
            />
            <span className="min-w-0 flex-1 wrap-anywhere">
              <bdi className="block text-base">
                <PlainText text={item.title} />
              </bdi>
              <span className="text-xs font-normal text-muted-foreground">
                {item.version === 1
                  ? "Created"
                  : `Updated to version ${String(item.version)}`}
                {" · "}
                <time dateTime={item.updated_at}>
                  {stamp.format(new Date(item.updated_at))}
                </time>
              </span>
            </span>
            <ChevronRight
              aria-hidden="true"
              className="size-4 shrink-0 text-muted-foreground"
            />
          </Button>
        </li>
      )}
    </Rows>
  );
}
