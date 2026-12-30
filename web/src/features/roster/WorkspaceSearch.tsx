import {
  ArrowDown,
  ArrowUp,
  ChevronDown,
  Clock,
  CornerDownLeft,
  FileText,
  MessageSquare,
  MessageSquareText,
  Search,
  SlidersHorizontal,
  SquarePen,
  Users,
} from "lucide-react";
import {
  useCallback,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type Ref,
} from "react";

import { t, useT, type PlainKey } from "../../i18n";
import { Badge, Button, cn, composes, Input, useShortcuts } from "../../ui";
import { useFloatingList } from "../ai/floatingList";
import { ThreadAvatar } from "../people/ThreadAvatar";
import type { SharedThread } from "../people/threads";
import type { Engine, MessageHit } from "../connection";
import { MessageResult } from "./MessageResults";
import {
  moreLabel,
  queryWords,
  searchNote,
  useMessageSearch,
  type FoundMessage,
} from "./messageSearch";
import { searchKey } from "./TreeDialogModel";

export type SearchPlace = {
  readonly key: string;
  readonly title: string;
  readonly detail?: string;
  readonly unread: number;
  readonly draft: boolean;
  /** A chat that is not in the chat list. */
  readonly hidden?: boolean;
  readonly open: (mouseClick?: boolean) => void;
} & (
  | { readonly kind: "chat" | "group" | "draft" | "page" }
  | { readonly kind: "shared"; readonly thread: SharedThread }
);

const ICON = {
  chat: MessageSquare,
  group: Users,
  draft: SquarePen,
  page: FileText,
  more: ChevronDown,
  message: MessageSquareText,
  older: ChevronDown,
};
const FILTERS = ["all", "unread", "drafts"] as const;
type Filter = (typeof FILTERS)[number];
const FILTER_LABELS: Readonly<Record<Filter, PlainKey>> = {
  all: "roster.search.all",
  unread: "roster.search.unread",
  drafts: "roster.search.drafts",
};
const LIMIT = 10;

type Mode = Filter | "recent" | null;
interface View {
  readonly query: string;
  readonly mode: Mode;
  readonly expanded: boolean;
  readonly active: string | null;
}
const INITIAL: View = { query: "", mode: null, expanded: false, active: null };

type Option =
  | SearchPlace
  | {
      readonly kind: "more";
      readonly key: "more";
      readonly title: string;
      readonly next: string;
    }
  | {
      readonly kind: "message";
      readonly key: string;
      readonly title: string;
      readonly message: FoundMessage;
      /** `older` had this key while it stood in this message's place. */
      readonly place: string;
    }
  | {
      /** Goes on searching messages. */
      readonly kind: "older";
      readonly key: string;
      readonly title: string;
    };
interface Section {
  readonly heading: PlainKey;
  readonly options: readonly Option[];
}

function priority(place: SearchPlace) {
  return place.draft || place.unread > 0;
}

/** The key of what stands behind the first `count` messages. */
function messagePlace(count: number) {
  return `messages:${String(count)}`;
}

/** Keep history's navigation and label, but take live counts and drafts from the chat. */
function sections(
  chats: readonly SearchPlace[],
  recent: readonly SearchPlace[],
  query: string,
  mode: Mode,
  expanded: boolean,
  say: typeof t,
): Section[] {
  if (mode === "unread" || mode === "drafts") {
    return [
      {
        heading:
          mode === "unread"
            ? "roster.search.unreadChats"
            : "roster.search.drafts",
        options: chats.filter((chat) =>
          mode === "unread" ? chat.unread > 0 : chat.draft,
        ),
      },
    ];
  }
  if (query !== "" && mode !== "recent") {
    return [{ heading: "roster.search.results", options: chats }];
  }

  const places = new Map(recent.map((page) => [page.key, page]));
  for (const chat of chats) {
    const page = places.get(chat.key);
    if (page)
      places.set(chat.key, { ...chat, title: page.title, open: page.open });
  }
  if (mode === "recent") {
    const words = searchKey(query).split(/\s+/u);
    const options = Array.from(places.values()).filter(({ title }) => {
      const name = searchKey(title);
      return words.every((word) => name.includes(word));
    });
    return [{ heading: "roster.search.recent", options }];
  }

  const groups: Section[] = [];
  const first = chats.filter(priority);
  if (first.length > 0) {
    const options: Option[] = expanded ? first : first.slice(0, LIMIT);
    const next = first[options.length];
    if (next) {
      options.push({
        kind: "more",
        key: "more",
        next: next.key,
        title: say("roster.search.showMore", { count: first.length - LIMIT }),
      });
    }
    groups.push({ heading: "roster.search.waiting", options });
  }
  const history = Array.from(places.values()).filter(
    (place) => !priority(place),
  );
  if (history.length > 0)
    groups.push({ heading: "roster.search.recent", options: history });

  // A quiet workspace still offers destinations, even before the first visit.
  const room = LIMIT - first.length - history.length;
  if (room > 0) {
    const others: SearchPlace[] = [];
    for (const chat of chats) {
      if (!priority(chat) && !places.has(chat.key)) others.push(chat);
      if (others.length === room) break;
    }
    if (others.length > 0)
      groups.push({ heading: "roster.chats", options: others });
  }
  return groups;
}

/** The name of an option, or undefined where its own text says it. */
function optionLabel(option: Option): string | undefined {
  if (option.kind === "message") return undefined;
  if (option.kind === "more" || option.kind === "older") return option.title;
  let label = option.title;
  if (option.detail) label += ` ${option.detail}`;
  if (option.hidden) label += ` ${t("chat.hidden")}`;
  if (option.draft) label += ` ${t("roster.search.draft")}`;
  if (option.unread > 0)
    label += ` ${t("roster.unread", { count: option.unread })}`;
  return label;
}

function ResultIcon({ option }: { readonly option: Option }) {
  if (option.kind === "shared") return <ThreadAvatar thread={option.thread} />;
  const Icon = ICON[option.kind];
  return (
    <Icon
      aria-hidden="true"
      className="size-4 shrink-0 text-muted-foreground"
    />
  );
}

function Result({
  option,
  active,
  words,
}: {
  readonly option: Option;
  readonly active: boolean;
  readonly words: readonly string[];
}) {
  if (option.kind === "message") {
    return (
      <>
        <ResultIcon option={option} />
        <MessageResult message={option.message} words={words} />
      </>
    );
  }
  const place =
    option.kind === "more" || option.kind === "older" ? null : option;
  return (
    <>
      <ResultIcon option={option} />
      <span
        className={cn(
          "truncate",
          place === null ? `text-sm text-muted-foreground` : `font-medium`,
        )}
      >
        {option.title}
      </span>
      {place?.detail ? (
        <span className="max-w-1/2 truncate text-sm text-muted-foreground">
          {place.detail}
        </span>
      ) : null}
      {place?.hidden ? (
        <span className="shrink-0 text-xs text-muted-foreground">
          {t("chat.hidden")}
        </span>
      ) : null}
      {place?.draft ? (
        <span className="shrink-0 text-xs font-medium text-warning">
          {t("roster.search.draft")}
        </span>
      ) : null}
      {place && place.unread > 0 ? (
        <Badge className="min-w-5 justify-center rounded-full tabular-nums">
          {place.unread}
        </Badge>
      ) : null}
      {active ? (
        <CornerDownLeft
          aria-hidden="true"
          className="ml-auto size-4 shrink-0 text-muted-foreground"
        />
      ) : null}
    </>
  );
}

function emptyMessage(mode: Mode, term: string, hasHistory: boolean) {
  if (mode === "recent")
    return t(
      hasHistory ? "roster.search.noPlacesMatch" : "roster.search.noPlaces",
    );
  return t(
    term !== "" || mode === "unread" || mode === "drafts"
      ? "roster.search.none"
      : "roster.noChats",
  );
}

/** The rail's first row keeps its closed height. Only the field's surface grows over the panes. */
export function WorkspaceSearch({
  searchRef,
  find,
  searchMessages,
  messageOf,
  recent,
  request,
}: {
  readonly searchRef: Ref<HTMLInputElement>;
  readonly find: (query: string) => readonly SearchPlace[];
  /** Absent while offline. */
  readonly searchMessages: Engine["searchMessages"];
  /** A found message, or null when its chat is not in the list. */
  readonly messageOf: (hit: MessageHit) => FoundMessage | null;
  readonly recent: readonly SearchPlace[];
  /** A newly approved search on this device, including repeated queries. */
  readonly request?: { readonly query: string } | undefined;
}) {
  const say = useT();
  const id = useId();
  const [view, setView] = useState<View | null>(null);
  const shown = view !== null;
  const { query, mode, expanded, active } = view ?? INITIAL;
  const history = mode === "recent";
  const filters = mode !== null && !history;
  const show = useCallback((open: boolean) => {
    setView((current) => (open ? (current ?? INITIAL) : null));
  }, []);
  const shortcuts = useShortcuts();
  const searchKeys = shortcuts.label("searchChats");
  const { root, onBlur } = useFloatingList<HTMLDivElement>(shown, show);
  const list = useRef<HTMLDivElement>(null);
  const focus = useCallback(() => {
    root.current?.querySelector("input")?.focus({ preventScroll: true });
  }, [root]);
  const [handled, setHandled] = useState<typeof request>();
  useLayoutEffect(() => {
    if (request) focus();
  }, [request, focus]);

  const term = query.trim();
  const lookup = history ? "" : term;
  const chats = useMemo(
    () => (shown ? find(lookup) : []),
    [find, lookup, shown],
  );
  const groups = useMemo(
    () => (shown ? sections(chats, recent, term, mode, expanded, say) : []),
    [chats, recent, term, mode, expanded, shown, say],
  );
  const messages = useMessageSearch(
    searchMessages,
    mode === null || mode === "all" ? term : "",
  );
  const found: Option[] = [];
  for (const hit of messages.hits) {
    const message = messageOf(hit);
    if (message === null) continue;
    found.push({
      kind: "message",
      key: message.key,
      title: message.title,
      message,
      place: messagePlace(found.length),
    });
  }
  const hits = found.length;
  const older = moreLabel(messages, hits);
  if (older !== null)
    found.push({ kind: "older", key: messagePlace(hits), title: older });
  // Late messages go below the chats, so they move no option already there.
  const shownGroups = groups.filter((group) => group.options.length > 0);
  const titles = shownGroups.length > 0;
  if (found.length > 0)
    shownGroups.push({ heading: "roster.messages.title", options: found });
  const options = shownGroups.flatMap((group) => group.options);
  const at =
    active === null
      ? -1
      : options.findIndex(
          (option) =>
            option.key === active ||
            (option.kind === "message" && option.place === active),
        );
  const index = Math.max(0, at);
  const chosen = options[index];
  const words = queryWords(term);
  const note =
    titles || messages.state !== "off"
      ? searchNote(messages, titles, hits)
      : emptyMessage(mode, term, recent.length > 0);
  if (request !== handled) {
    setHandled(request);
    if (request) setView({ ...INITIAL, query: request.query });
  } else if (view && active !== null && chosen?.key !== active) {
    // Go on from the first further message in the place of `older`. If a live
    // update removed the selection, do not resurrect it if it returns.
    setView({ ...view, active: at < 0 ? null : (chosen?.key ?? null) });
  }
  const current = chosen ? `${id}-${chosen.key}` : undefined;
  const mousePress = useRef(false);
  const composition = useRef({
    active: false,
    confirmed: false,
    endedAt: Number.NEGATIVE_INFINITY,
  });

  // Only scroll the results, never the rail or the workspace underneath.
  useLayoutEffect(() => {
    const box = list.current;
    if (!box) return;
    if (index === 0) {
      box.scrollTop = 0;
      return;
    }
    const row = box.querySelector('[aria-selected="true"]');
    if (!row) return;
    const bounds = box.getBoundingClientRect();
    const item = row.getBoundingClientRect();
    if (item.top < bounds.top) box.scrollTop -= bounds.top - item.top;
    else if (item.bottom > bounds.bottom)
      box.scrollTop += item.bottom - bounds.bottom;
  }, [current, index, mode, term]);

  const changeMode = (next: Mode) => {
    setView({ ...INITIAL, query, mode: next });
    focus();
  };
  const choose = (option: Option, mouse = false) => {
    if (option.kind === "more") {
      setView({ query, mode, expanded: true, active: option.next });
      focus();
    } else if (option.kind === "older") {
      setView({ query, mode, expanded, active: option.key });
      messages.more?.();
      focus();
    } else {
      show(false);
      if (option.kind === "message") option.message.open();
      else option.open(mouse);
    }
  };
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const ime = composition.current;
    // WebKit may send the confirming Enter immediately after compositionend.
    const confirming = event.timeStamp - ime.endedAt < 100;
    ime.endedAt = Number.NEGATIVE_INFINITY;
    if (ime.active || composes(event.nativeEvent)) {
      ime.confirmed = event.key === "Enter";
      return;
    }
    if (
      !shown ||
      event.metaKey ||
      event.ctrlKey ||
      event.altKey ||
      event.shiftKey
    )
      return;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      focus();
      show(false);
      return;
    }
    const inList = event.target === list.current;
    if (!inList && !(event.target instanceof HTMLInputElement)) return;
    if (event.key === "Enter" || (inList && event.key === " ")) {
      event.preventDefault();
      if (chosen && !confirming && !event.repeat) choose(chosen);
      return;
    }
    const last = options.length - 1;
    let next: number;
    if (event.key === "ArrowDown") next = index === last ? 0 : index + 1;
    else if (event.key === "ArrowUp") next = index === 0 ? last : index - 1;
    else if (inList && event.key === "Home") next = 0;
    else if (inList && event.key === "End") next = last;
    else return;
    event.preventDefault();
    const row = options[next];
    if (row) setView({ query, mode, expanded, active: row.key });
  };

  return (
    <div
      className="
        group/search relative h-8 min-w-0 flex-1 workspace-search-anchor
        pointer-coarse:h-11
      "
    >
      <div
        className={cn(
          shown && `pointer-events-none workspace-search-bounds z-modal`,
        )}
      >
        <div
          ref={root}
          role={shown ? "region" : undefined}
          aria-label={shown ? t("roster.search.panel") : undefined}
          onKeyDown={onKeyDown}
          onBlur={onBlur}
          onMouseDown={(event) => {
            // WebKit blurs the input before a button's click unless we keep focus here.
            if (
              !(event.target instanceof HTMLInputElement) &&
              event.target !== list.current
            )
              event.preventDefault();
          }}
          className={cn(
            shown &&
              `
                pointer-events-auto flex max-h-full flex-col overflow-hidden
                rounded-xl border border-foreground/15 bg-popover
                text-foreground shadow-md
              `,
          )}
        >
          <div
            className={cn(
              "relative flex min-w-0 shrink-0 items-center",
              shown && `gap-1 border-b border-foreground/10 py-1 pr-2`,
            )}
          >
            <Search
              aria-hidden="true"
              className={cn(
                "pointer-events-none absolute text-muted-foreground",
                shown ? "left-3 size-5" : "left-2 size-4",
              )}
            />
            <Input
              ref={searchRef}
              compact={!shown}
              type="search"
              aria-label={t("roster.search")}
              aria-keyshortcuts={shortcuts.aria("searchChats")}
              aria-autocomplete="list"
              aria-controls={chosen ? id : undefined}
              aria-activedescendant={current}
              data-workspace-shortcuts=""
              placeholder={t(
                history ? "roster.search.recentField" : "roster.search",
              )}
              autoComplete="off"
              value={query}
              onFocus={() => {
                show(true);
              }}
              onClick={() => {
                show(true);
              }}
              onChange={(event) => {
                setView({ ...INITIAL, mode, query: event.target.value });
              }}
              onCompositionStart={() => {
                composition.current.active = true;
                composition.current.confirmed = false;
              }}
              onCompositionEnd={(event) => {
                const ime = composition.current;
                ime.active = false;
                ime.endedAt = ime.confirmed
                  ? Number.NEGATIVE_INFINITY
                  : event.timeStamp;
              }}
              className={cn(
                shown
                  ? `
                    flex-1 bg-transparent pl-10 text-lg
                    hover:bg-transparent
                    focus-visible:bg-transparent focus-visible:outline-none
                  `
                  : `
                    rounded-full bg-sidebar-raised pr-3 pl-8
                    group-hover/search:pr-16
                    pointer-coarse:pr-0
                  `,
              )}
            />
            {shown ? (
              <>
                <Button
                  variant="ghost"
                  size="icon"
                  className="
                    rounded-md
                    hover:bg-popover-active
                  "
                  aria-label={t("roster.search.filters")}
                  title={t("roster.search.filters")}
                  aria-expanded={filters}
                  aria-controls={filters ? `${id}-filters` : undefined}
                  onClick={() => {
                    changeMode(filters ? null : "all");
                  }}
                >
                  <SlidersHorizontal aria-hidden="true" className="size-5" />
                </Button>
                <Button
                  variant="ghost"
                  size="icon"
                  className="
                    rounded-md
                    hover:bg-popover-active
                  "
                  aria-label={t("roster.search.recent")}
                  title={t("roster.search.recent")}
                  aria-pressed={history}
                  onClick={() => {
                    changeMode(history ? null : "recent");
                  }}
                >
                  <Clock aria-hidden="true" className="size-5" />
                </Button>
              </>
            ) : searchKeys === undefined ? null : (
              <kbd
                aria-hidden="true"
                className="
                  pointer-events-none absolute right-3 hidden font-sans text-xs
                  text-muted-foreground
                  group-hover/search:block
                  pointer-coarse:hidden
                "
              >
                {searchKeys}
              </kbd>
            )}
          </div>
          {filters ? (
            <div
              id={`${id}-filters`}
              role="group"
              aria-label={t("roster.search.filter")}
              className="
                flex shrink-0 gap-1 border-b border-foreground/10 px-3 py-2
              "
            >
              {FILTERS.map((filter) => (
                <Button
                  key={filter}
                  variant="ghost"
                  size="sm"
                  aria-pressed={mode === filter}
                  className="rounded-full"
                  onClick={() => {
                    changeMode(filter);
                  }}
                >
                  {t(FILTER_LABELS[filter])}
                </Button>
              ))}
            </div>
          ) : null}
          {shown && chosen ? (
            <div
              ref={list}
              id={id}
              role="listbox"
              aria-label={t("roster.search.results")}
              aria-activedescendant={current}
              tabIndex={0}
              className="
                min-h-0 overflow-y-auto overscroll-contain px-2 pt-1 pb-2
                focus-visible:inset-ring-2 focus-visible:inset-ring-ring
                focus-visible:outline-none
              "
            >
              {shownGroups.map(({ heading, options: rows }) => (
                <div
                  key={heading}
                  role="group"
                  aria-label={t(heading)}
                  className="
                    not-first:mt-2 not-first:border-t
                    not-first:border-foreground/10
                  "
                >
                  <h3
                    className="
                      px-3 pt-3 pb-1 text-sm font-medium text-muted-foreground
                    "
                  >
                    {t(heading)}
                  </h3>
                  {rows.map((option) => (
                    <div
                      key={option.key}
                      id={`${id}-${option.key}`}
                      role="option"
                      aria-label={optionLabel(option)}
                      aria-selected={option === chosen}
                      aria-disabled={
                        (option.kind === "older" &&
                          messages.state === "searching") ||
                        undefined
                      }
                      title={option.title}
                      className="
                        flex min-h-8 cursor-pointer items-center gap-2
                        rounded-md px-3 py-2 text-base whitespace-nowrap
                        select-none
                        aria-selected:bg-popover-active
                        pointer-coarse:min-h-11
                      "
                      onPointerMove={(event) => {
                        if (event.pointerType === "mouse" && option !== chosen)
                          setView({
                            query,
                            mode,
                            expanded,
                            active: option.key,
                          });
                      }}
                      onPointerDown={(event) => {
                        mousePress.current =
                          event.pointerType === "mouse" && event.button === 0;
                      }}
                      onClick={(event) => {
                        choose(option, mousePress.current && event.detail > 0);
                      }}
                    >
                      <Result
                        option={option}
                        active={option === chosen}
                        words={words}
                      />
                    </div>
                  ))}
                </div>
              ))}
            </div>
          ) : null}
          {shown && note !== null ? (
            <p
              role="status"
              className={cn(
                "px-5 text-sm text-muted-foreground",
                chosen
                  ? "shrink-0 border-t border-foreground/10 py-2"
                  : "overflow-y-auto py-8 text-center",
              )}
            >
              {note}
            </p>
          ) : null}
          {chosen ? (
            <div
              aria-hidden="true"
              className="
                flex shrink-0 items-center justify-end gap-4 border-t
                border-foreground/10 px-4 py-2 text-xs text-muted-foreground
              "
            >
              <span className="flex items-center gap-1">
                <ArrowUp className="size-4" />
                <ArrowDown className="size-4" /> {t("roster.search.navigate")}
              </span>
              <span className="flex items-center gap-1">
                <CornerDownLeft className="size-4" />{" "}
                {t("roster.search.select")}
              </span>
            </div>
          ) : null}
        </div>
      </div>
    </div>
  );
}
