import { ChevronLeft, ChevronRight, Link2 } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";

import { t, type PlainKey } from "../../i18n";
import { Button, cn } from "../../ui";
import { PlainText } from "../chat/PlainText";
import { displayLabels } from "../labels";
import { listEntries, profileProblem, type Entry, type Page } from "./api";

const PER_PAGE = 4;

interface MapProps {
  readonly engineKey: string;
  readonly botId: number;
  readonly online: boolean;
  readonly items: readonly Entry[];
  readonly searching: boolean;
  readonly onOpen: (id: number) => void;
}

function title(entry: Entry) {
  return entry.role === "memory" ? t("profile.coreMemory") : entry.title;
}

/** Search selects a starting point, never a boundary on its links. */
export function MemoryMap({ items, searching, ...props }: MapProps) {
  const graph = useRef<HTMLElement>(null);
  const [selection, setSelection] = useState<{ entry: Entry; first: Entry }>();
  const index = useMemo(
    () => new Map(items.map((item) => [item.id, item])),
    [items],
  );
  const first = items[0];
  if (first === undefined) return null;
  // Appending a page keeps the first row. A refresh replaces it, so don't
  // keep an off-page selection that may just have been forgotten.
  const chosen =
    selection &&
    (index.get(selection.entry.id) ??
      (selection.first === first ? selection.entry : undefined));
  const center =
    chosen ??
    (searching
      ? first
      : (items.find((item) => item.links.length > 0) ?? first));
  const labels = displayLabels(items, title);
  const explore = (entry: Entry) => {
    setSelection({ entry, first });
    graph.current?.focus();
  };

  return (
    <>
      <section
        ref={graph}
        tabIndex={-1}
        aria-label={t("profile.map")}
        className="
          rounded-xl bg-muted p-3
          focus-visible:outline-2 focus-visible:outline-offset-2
          focus-visible:outline-ring
        "
      >
        <Neighborhood
          key={center.id}
          {...props}
          center={center}
          index={index}
          onExplore={explore}
        />
      </section>
      <div>
        <h3 className="px-2 pb-1 text-xs font-medium text-muted-foreground">
          {t(searching ? "profile.map.results" : "profile.map.start")}
        </h3>
        {items.map((item) => {
          const label = labels.get(item.id) ?? title(item);
          return (
            <Button
              key={item.id}
              variant="ghost"
              aria-label={t("profile.map.center", { memory: label })}
              aria-current={item.id === center.id}
              className={cn(
                "w-full justify-start px-2 text-foreground",
                item.id === center.id && "bg-selected",
              )}
              onClick={() => {
                explore(item);
              }}
            >
              <bdi className="truncate">
                <PlainText text={label} />
              </bdi>
              <span
                className="
                  ml-auto flex shrink-0 items-center gap-1 text-xs
                  text-muted-foreground
                "
              >
                <Link2 aria-hidden="true" className="size-4" />{" "}
                {item.links.length}
              </span>
            </Button>
          );
        })}
      </div>
    </>
  );
}

interface Neighbors extends Omit<MapProps, "items" | "searching"> {
  readonly center: Entry;
  readonly index: ReadonlyMap<number, Entry>;
  readonly onExplore: (entry: Entry) => void;
}

function Neighborhood({
  engineKey,
  botId,
  online,
  center,
  index,
  onExplore,
  onOpen,
}: Neighbors) {
  const [start, setOffset] = useState(0);
  const offset = start < center.links.length ? start : 0;
  const [attempt, retry] = useState(0);
  const [result, setResult] = useState<{
    center: Entry;
    offset: number;
    attempt: number;
    page: Page<Entry> | PlainKey;
  }>();
  // Both incoming and outgoing links are explicit. Use one ordering for
  // the whole neighborhood, even when only some targets are loaded.
  const local = center.links.every((id) => index.has(id));
  useEffect(() => {
    if (!online || local) return;
    let active = true;
    listEntries(
      engineKey,
      botId,
      "memories",
      "",
      offset,
      PER_PAGE,
      center.id,
    ).then(
      (page) => {
        if (active) setResult({ center, offset, attempt, page });
      },
      (error: unknown) => {
        if (active)
          setResult({ center, offset, attempt, page: profileProblem(error) });
      },
    );
    return () => {
      active = false;
    };
  }, [engineKey, botId, online, center, local, offset, attempt]);

  const page = local
    ? {
        items: center.links
          .slice(offset, offset + PER_PAGE)
          .flatMap((id) => index.get(id) ?? []),
        total: center.links.length,
      }
    : result?.center === center &&
        result.offset === offset &&
        result.attempt === attempt
      ? result.page
      : undefined;
  const loaded = typeof page === "object";
  const nodes = loaded ? page.items : [];
  const total = loaded ? page.total : center.links.length;
  const labels = displayLabels([center, ...nodes], title);
  const label = labels.get(center.id) ?? title(center);
  const preview = center.summary || center.snippet;
  const half = Math.max(0, nodes.length - 2);

  function branch(entries: readonly Entry[], above: boolean) {
    if (entries.length === 0) return null;
    return (
      <div className={cn("flex flex-col", above && "flex-col-reverse")}>
        <svg
          aria-hidden="true"
          viewBox="0 0 100 24"
          preserveAspectRatio="none"
          className={cn(
            "h-6 w-full fill-none stroke-muted-foreground",
            above && "rotate-180",
          )}
        >
          <path
            vectorEffect="non-scaling-stroke"
            strokeWidth="1.5"
            d={
              entries.length === 1
                ? "M50 0V24"
                : "M50 0C50 16 25 8 25 24 M50 0C50 16 75 8 75 24"
            }
          />
        </svg>
        <div className="flex justify-center gap-2">
          {entries.map((entry) => {
            const name = labels.get(entry.id) ?? title(entry);
            return (
              <Button
                key={entry.id}
                size="sm"
                variant="secondary"
                className="
                  min-w-0 flex-1 rounded-xl bg-surface-raised px-2 py-2
                  whitespace-normal
                "
                aria-label={t("profile.map.explore", { memory: name })}
                onClick={() => {
                  onExplore(entry);
                }}
              >
                <bdi className="line-clamp-2 wrap-anywhere">
                  <PlainText text={name} />
                </bdi>
              </Button>
            );
          })}
        </div>
      </div>
    );
  }

  return (
    <>
      <div
        className="
          mb-2 flex flex-wrap items-center gap-1 text-xs text-muted-foreground
        "
      >
        <span role="status" className="flex-1">
          {page === undefined
            ? online
              ? t("profile.map.loading")
              : t("profile.map.offline")
            : total === 0
              ? t("profile.map.none")
              : total <= PER_PAGE
                ? t("profile.map.count", { count: total })
                : t("profile.map.range", {
                    from: offset + 1,
                    to: Math.min(offset + PER_PAGE, total),
                    total,
                  })}
        </span>
        {(total > PER_PAGE || offset > 0) && (
          <>
            <Button
              size="icon"
              variant="ghost"
              aria-label={t("profile.map.previous")}
              disabled={offset === 0}
              onClick={() => {
                setOffset(offset - PER_PAGE);
              }}
            >
              <ChevronLeft aria-hidden="true" className="size-4" />
            </Button>
            <Button
              size="icon"
              variant="ghost"
              aria-label={t("profile.map.next")}
              disabled={offset + PER_PAGE >= total}
              onClick={() => {
                setOffset(offset + PER_PAGE);
              }}
            >
              <ChevronRight aria-hidden="true" className="size-4" />
            </Button>
          </>
        )}
      </div>
      {branch(nodes.slice(0, half), true)}
      <Button
        className="mx-auto flex w-4/5 rounded-xl px-3 py-3 whitespace-normal"
        aria-label={t("profile.map.open", { memory: label })}
        onClick={() => {
          onOpen(center.id);
        }}
      >
        <bdi className="line-clamp-2 wrap-anywhere">
          <PlainText text={label} />
        </bdi>
        <ChevronRight aria-hidden="true" className="size-4 shrink-0" />
      </Button>
      {branch(nodes.slice(half), false)}
      {typeof page === "string" && (
        <div className="mt-2 flex flex-wrap items-center justify-between gap-2">
          <p role="alert" className="text-sm text-destructive">
            {t(page)}
          </p>
          <Button
            size="sm"
            variant="secondary"
            onClick={() => {
              retry(attempt + 1);
            }}
          >
            {t("common.tryAgain")}
          </Button>
        </div>
      )}
      {preview !== "" && (
        <p
          className="
            mt-3 line-clamp-2 text-center text-sm wrap-anywhere
            text-muted-foreground
          "
        >
          <bdi>
            <PlainText text={preview} />
          </bdi>
        </p>
      )}
    </>
  );
}
