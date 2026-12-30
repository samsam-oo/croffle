import { Brain, ChevronDown, ChevronRight, Search } from "lucide-react";
import { useEffect, useEffectEvent, useState } from "react";

import { dateFormat, t, type PlainKey } from "../../i18n";
import { Button, Input } from "../../ui";
import { PlainText } from "../chat/PlainText";
import { displayLabels } from "../labels";
import {
  listEntries,
  profileProblem,
  type BrowseProps,
  type Entry,
  type Page,
  type Profile,
} from "./api";
import { MemoryMap } from "./MemoryMap";

const VIEWS = [
  "profile.memories.recent",
  "profile.memories.topics",
  "profile.memories.map",
] as const satisfies readonly PlainKey[];
type View = (typeof VIEWS)[number];
const PAGE = 50;
const date = dateFormat({ dateStyle: "medium" });

interface Batch extends Page<Entry> {
  readonly profile: Profile;
  /** Offset counts server rows, including repeats if the order changed. */
  readonly offset: number;
}

interface Request {
  readonly count: number;
  readonly append: boolean;
}

/** More appends one page. After a change, replace the entire visible range
 * together, so a forgotten memory can't still appear under another topic. */
async function loadRange(
  key: string,
  bot: number,
  q: string,
  profile: Profile,
  count: number,
  base: Batch | undefined,
  active: () => boolean,
): Promise<Batch | undefined> {
  let offset = base?.offset ?? 0;
  let items: Map<number, Entry> | undefined;
  for (;;) {
    const page = await listEntries(key, bot, "memories", q, offset, PAGE);
    if (!active()) return;
    offset += page.items.length;
    const done =
      page.items.length < PAGE || offset >= Math.min(page.total, count);
    if (done && !base && !items) return { ...page, profile, offset };
    items ??= new Map(base?.items.map((item) => [item.id, item]));
    for (const item of page.items) items.set(item.id, item);
    if (done)
      return { profile, items: [...items.values()], total: page.total, offset };
  }
}

export function MemoryBrowser(props: BrowseProps) {
  const [view, setView] = useState<View>("profile.memories.recent");
  const [q, setQuery] = useState("");

  return (
    <div className="flex min-w-0 flex-col gap-3">
      <SearchField onSearch={setQuery} />
      <div
        role="group"
        aria-label={t("profile.memories.view")}
        className="flex rounded-lg bg-muted p-1"
      >
        {VIEWS.map((label) => (
          <Button
            key={label}
            variant="ghost"
            size="sm"
            className="min-w-0 flex-auto px-2 whitespace-normal"
            aria-pressed={view === label}
            onClick={() => {
              setView(label);
            }}
          >
            {t(label)}
          </Button>
        ))}
      </div>
      {!/^.{0,512}$/su.test(q) ? (
        <p role="alert" className="text-sm text-destructive">
          {t("profile.memories.tooLong")}
        </p>
      ) : (
        <Results key={q} {...props} q={q} view={view} />
      )}
    </div>
  );
}

function SearchField({
  onSearch,
}: {
  readonly onSearch: (text: string) => void;
}) {
  const [text, setText] = useState("");
  const [composing, setComposing] = useState(false);

  // Never send an unfinished IME syllable, even on a long pause.
  useEffect(() => {
    if (composing) return;
    const trimmed = text.trim();
    const timer = window.setTimeout(
      () => {
        onSearch(trimmed);
      },
      trimmed === "" ? 0 : 200,
    );
    return () => {
      window.clearTimeout(timer);
    };
  }, [text, composing, onSearch]);

  return (
    <div className="relative">
      <span
        className="
          pointer-events-none absolute inset-y-0 left-3 flex items-center
          text-muted-foreground
        "
      >
        <Search aria-hidden="true" className="size-4" />
      </span>
      <Input
        type="search"
        aria-label={t("profile.memories.search")}
        placeholder={t("profile.memories.search")}
        autoComplete="off"
        className="pl-10"
        value={text}
        onCompositionStart={() => {
          setComposing(true);
        }}
        onCompositionEnd={(event) => {
          setText(event.currentTarget.value);
          setComposing(false);
        }}
        onChange={(event) => {
          setText(event.currentTarget.value);
        }}
      />
    </div>
  );
}

function Results({
  engine: { key, status },
  bot: { id },
  profile,
  onOpen,
  q,
  view,
}: BrowseProps & { readonly q: string; readonly view: View }) {
  const [request, setRequest] = useState<Request>({
    count: PAGE,
    append: false,
  });
  const [result, setResult] = useState<{
    request: Request;
    profile: Profile;
    batch: Batch | undefined;
    problem: PlainKey | null;
  }>();
  const online = status === "online";
  const previous = useEffectEvent(() => {
    const batch = result?.batch;
    if (
      !request.append ||
      batch?.profile !== profile ||
      batch.offset >= request.count
    )
      return;
    return batch;
  });
  useEffect(() => {
    if (!online) return;
    let active = true;
    loadRange(
      key,
      id,
      q,
      profile,
      request.count,
      previous(),
      () => active,
    ).then(
      (batch) => {
        if (batch !== undefined && active)
          setResult({ request, profile, batch, problem: null });
      },
      (error: unknown) => {
        if (active)
          setResult((last) => ({
            request,
            profile,
            batch: last?.batch,
            problem: profileProblem(error),
          }));
      },
    );
    return () => {
      active = false;
    };
  }, [key, id, online, profile, q, request]);

  const batch = result?.batch;
  const busy = result?.profile !== profile || result.request !== request;
  const problem = busy ? null : result.problem;
  const recent = q === "" && view === "profile.memories.recent";
  const memory = profile.memory;
  return (
    <>
      {recent && !batch?.items.some((item) => item.role === "memory") && (
        <Button
          variant="secondary"
          className="justify-start rounded-xl px-3"
          onClick={() => {
            onOpen(memory.id);
          }}
        >
          <Brain aria-hidden="true" className="size-4" />{" "}
          {t("profile.coreMemory")}
          <ChevronRight aria-hidden="true" className="ml-auto size-4" />
        </Button>
      )}
      {batch !== undefined &&
        (batch.items.length === 0 ? (
          <p
            role="status"
            className="py-6 text-center text-sm text-muted-foreground"
          >
            {t(
              q === "" ? "profile.memories.empty" : "profile.memories.noMatch",
            )}
          </p>
        ) : (
          <>
            {batch.offset < batch.total && (
              <p className="px-2 text-xs text-muted-foreground">
                {t("profile.memories.shown", {
                  shown: batch.items.length,
                  total: batch.total,
                })}
              </p>
            )}
            {view === "profile.memories.map" ? (
              <MemoryMap
                engineKey={key}
                botId={id}
                online={online}
                items={batch.items}
                searching={q !== ""}
                onOpen={onOpen}
              />
            ) : view === "profile.memories.topics" ? (
              <Topics items={batch.items} onOpen={onOpen} />
            ) : (
              <Rows items={batch.items} onOpen={onOpen} recent={recent} />
            )}
          </>
        ))}
      {online &&
        (busy ? (
          <p
            role="status"
            className="py-3 text-center text-sm text-muted-foreground"
          >
            {t(
              q === ""
                ? "profile.memories.loading"
                : "profile.memories.searching",
            )}
          </p>
        ) : problem !== null ? (
          <div className="flex flex-wrap items-center justify-between gap-2">
            <p role="alert" className="text-sm text-destructive">
              {t(problem)}
            </p>
            <Button
              variant="secondary"
              size="sm"
              onClick={() => {
                setRequest({ ...request });
              }}
            >
              {t("common.tryAgain")}
            </Button>
          </div>
        ) : batch !== undefined && batch.offset < batch.total ? (
          batch.offset > 10_000 ? (
            <p className="text-sm text-muted-foreground">
              {t("profile.memories.narrow")}
            </p>
          ) : (
            <Button
              variant="secondary"
              onClick={() => {
                setRequest({ count: batch.offset + PAGE, append: true });
              }}
            >
              {t("profile.memories.more")}
            </Button>
          )
        ) : null)}
    </>
  );
}

interface ListProps {
  readonly items: readonly Entry[];
  readonly onOpen: (id: number) => void;
}

function Topics({ items, onOpen }: ListProps) {
  const topics = new Map<string, Entry[]>();
  for (const entry of items) {
    for (const tag of entry.tags.length === 0 ? [""] : new Set(entry.tags)) {
      const group = topics.get(tag);
      if (group) group.push(entry);
      else topics.set(tag, [entry]);
    }
  }
  return (
    <div className="flex flex-col gap-1">
      {Array.from(topics, ([tag, entries]) => (
        <Topic key={tag} tag={tag} items={entries} onOpen={onOpen} />
      ))}
    </div>
  );
}

function Topic({ tag, items, onOpen }: ListProps & { readonly tag: string }) {
  const [expanded, setExpanded] = useState(false);
  const Arrow = expanded ? ChevronDown : ChevronRight;
  return (
    <section>
      <Button
        variant="ghost"
        className="w-full justify-start px-2 text-foreground"
        aria-expanded={expanded}
        onClick={() => {
          setExpanded(!expanded);
        }}
      >
        <Arrow
          aria-hidden="true"
          className="size-4 shrink-0 text-muted-foreground"
        />
        <bdi className="truncate text-base">
          {tag === "" ? (
            t("profile.memories.untagged")
          ) : (
            <PlainText text={`#${tag}`} />
          )}
        </bdi>
        <span className="ml-auto text-xs text-muted-foreground">
          {items.length}
        </span>
      </Button>
      {expanded && (
        <div className="pl-4">
          <Rows items={items} onOpen={onOpen} />
        </div>
      )}
    </section>
  );
}

function Rows({
  items,
  onOpen,
  recent = false,
}: ListProps & { readonly recent?: boolean }) {
  const labels = displayLabels(items, (entry) =>
    entry.role === "memory" ? t("profile.coreMemory") : entry.title,
  );
  const days = items.map((entry) => date(new Date(entry.updated_at)));
  return (
    <ul>
      {items.map((entry, index) => {
        const day = days[index];
        const heading = recent && day !== days[index - 1];
        const title = labels.get(entry.id) ?? entry.title;
        const preview = recent
          ? entry.summary || entry.snippet
          : entry.snippet || entry.summary;
        return (
          <li key={entry.id}>
            {heading && (
              <h3
                className="
                  px-2 pt-2 text-xs leading-normal font-medium
                  text-muted-foreground
                "
              >
                {day}
              </h3>
            )}
            <Button
              variant="ghost"
              aria-label={title}
              className="
                w-full rounded-xl px-2 py-3 text-left whitespace-normal
                text-foreground
              "
              onClick={() => {
                onOpen(entry.id);
              }}
            >
              <span className="flex min-w-0 flex-1 flex-col gap-1 wrap-anywhere">
                <bdi className="line-clamp-2 text-base">
                  <PlainText text={title} />
                </bdi>
                {preview !== "" && (
                  <bdi
                    className="
                      line-clamp-2 text-sm font-normal text-muted-foreground
                    "
                  >
                    <PlainText text={preview} />
                  </bdi>
                )}
                {(!recent || entry.tags.length > 0) && (
                  <span
                    className="
                      truncate text-xs font-normal text-muted-foreground
                    "
                  >
                    {!recent && <time dateTime={entry.updated_at}>{day} </time>}
                    {entry.tags.length > 0 && (
                      <bdi>
                        <PlainText text={`#${entry.tags.join("  #")}`} />
                      </bdi>
                    )}
                  </span>
                )}
              </span>
              <ChevronRight
                aria-hidden="true"
                className="size-4 shrink-0 text-muted-foreground"
              />
            </Button>
          </li>
        );
      })}
    </ul>
  );
}
