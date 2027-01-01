import {
  ArchiveRestore,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  History,
  Search,
} from "lucide-react";
import {
  createContext,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import { dateFormat, useT } from "../../i18n";
import {
  Badge,
  Button,
  Checkbox,
  cn,
  LiveSearchInput,
  SettingsGroup,
  SettingsPage,
  SettingsSection,
  SettingsSelect,
  useQuickActions,
  type MenuEvent,
} from "../../ui";
import type { Bot, ChatTree, TreeChange } from "../connection";
import { archiveIndex } from "../roster/explorer";
import { changeProblem } from "../roster/TreeDialogModel";
import { navigate } from "../shell/navigation";
import { archivedChats, type ArchivedChat, type ArchiveQuery } from "./archive";
import { ArchiveDetails, ArchiveMark, ArchiveText } from "./ArchiveDetails";
import {
  archiveItems,
  type ArchiveItem,
  type ClosedArchive,
} from "./archiveModel";
import { ARCHIVE_ID, archivePlace, keepArchivePlace } from "./archivePlace";

/** Closed history remains readable, not restorable with a folder. */
export const ClosedChats = createContext<readonly ClosedArchive[]>([]);
const shortDate = dateFormat({ month: "2-digit", day: "2-digit" });
const PAGE_SIZE = 6;

interface Snapshot {
  readonly engineKey: string;
  readonly scope: string;
  readonly chats: readonly ArchivedChat[];
  readonly failed: boolean;
}
interface SearchSnapshot extends Snapshot {
  readonly query: string;
}

/** Consume the engine's opaque cursor without inventing a local server page. */
async function loadArchive(
  engineKey: string,
  query: ArchiveQuery,
  count: number,
  current: () => boolean,
): Promise<readonly ArchivedChat[]> {
  const chats: ArchivedChat[] = [];
  const seen = new Set<string>();
  let after: ArchiveQuery["after"];
  // One spare page tolerates a new archive between the tree and API snapshots.
  const pages = Math.ceil(count / 100) + 1;
  for (let at = 0; at < pages; at += 1) {
    const page = await archivedChats(engineKey, {
      ...query,
      limit: 100,
      ...(after === undefined ? {} : { after }),
    });
    if (!current()) return [];
    chats.push(...page.chats);
    if (page.next === null) return chats;
    const cursor = JSON.stringify(page.next);
    if (seen.has(cursor)) throw new Error("Repeated archive continuation");
    seen.add(cursor);
    after = page.next;
  }
  throw new Error("Archive continuation exceeds snapshot");
}

interface ArchivePageProps {
  readonly engineKey: string;
  readonly bots: readonly Bot[];
  readonly tree: ChatTree | undefined;
  readonly changeTree: ((change: TreeChange) => Promise<number>) | undefined;
  readonly online: boolean;
}

/** Engine changes discard selection, searches and mutations from the old account. */
export function ArchivePage(props: ArchivePageProps) {
  return <ArchiveBrowser key={props.engineKey} {...props} />;
}

/** A real archive index, with message search only after an explicit opt-in. */
function ArchiveBrowser({
  engineKey,
  bots,
  tree,
  changeTree,
  online,
}: ArchivePageProps) {
  const t = useT();
  const closed = useContext(ClosedChats);
  const { scope, archiveCount } = useMemo(() => {
    if (tree === undefined) return { scope: undefined, archiveCount: 0 };
    const index = archiveIndex(tree.folders);
    const chats = tree.chats
      .filter((chat) => chat.hidden !== true && index.archivedChat(chat))
      .toSorted((a, b) => a.id - b.id);
    const folders = tree.folders
      .filter((folder) => index.hiddenFolder(folder.id))
      .toSorted((a, b) => a.id - b.id);
    // Live activity, previews and unrelated chats do not invalidate archive metadata.
    return {
      scope: JSON.stringify([
        folders.map(({ id, parentId, title, archived }) => [
          id,
          parentId,
          title,
          archived,
        ]),
        chats.map(({ id, botId, members, title, folderId, archived }) => [
          id,
          botId,
          members,
          title,
          folderId,
          archived,
        ]),
      ]),
      archiveCount: chats.length,
    };
  }, [tree]);
  // Back from a chat opened here, the list is where it was.
  const [place] = useState(() => archivePlace(engineKey));
  const [query, setQuery] = useState(place?.query ?? "");
  const [body, setBody] = useState(place?.body ?? false);
  const [kind, setKind] = useState(place?.kind ?? "all");
  const [bot, setBot] = useState(place?.bot ?? "all");
  const [period, setPeriod] = useState(place?.period ?? "all");
  const [sort, setSort] = useState(place?.sort ?? "recent");
  const [page, setPage] = useState(place?.page ?? 0);
  const [selectedKey, setSelectedKey] = useState(place?.selectedKey);
  const [drillIn, setDrillIn] = useState(false);
  const [snapshot, setSnapshot] = useState<Snapshot>();
  const [searchSnapshot, setSearchSnapshot] = useState<SearchSnapshot>();
  const [retry, setRetry] = useState(0);
  /** The item restored last, with why the engine did not after all. */
  const [notice, setNotice] = useState<{
    readonly engineKey: string;
    readonly title: string;
    readonly failure?: { readonly error: unknown };
  }>();
  const mounted = useRef(false);
  const backRef = useRef<HTMLButtonElement>(null);
  const listRef = useRef<HTMLUListElement>(null);
  const { open: openMenu, menu } = useQuickActions();
  const messageQuery = query.trim();
  const term = messageQuery.normalize("NFKC").toLocaleLowerCase();
  const termLength = Array.from(messageQuery).length;
  const validBodyQuery =
    termLength >= 2 &&
    termLength <= 256 &&
    messageQuery.split(/\s+/u).length <= 8 &&
    !/\p{Cc}/u.test(messageQuery);

  // Taken once: the next visit from elsewhere starts anew.
  useEffect(() => {
    if (place === null) return;
    keepArchivePlace(null);
  }, [place]);

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  useEffect(() => {
    if (!online || engineKey === "" || scope === undefined) return;
    let active = true;
    void loadArchive(engineKey, {}, archiveCount, () => active).then(
      (chats) => {
        if (active) setSnapshot({ engineKey, scope, chats, failed: false });
      },
      () => {
        if (active) setSnapshot({ engineKey, scope, chats: [], failed: true });
      },
    );
    return () => {
      active = false;
    };
  }, [engineKey, scope, archiveCount, online, retry]);

  useEffect(() => {
    if (
      !body ||
      !validBodyQuery ||
      !online ||
      engineKey === "" ||
      scope === undefined
    )
      return;
    let active = true;
    const timer = window.setTimeout(() => {
      void loadArchive(
        engineKey,
        { q: messageQuery, search_messages: true },
        archiveCount,
        () => active,
      ).then(
        (chats) => {
          if (active)
            setSearchSnapshot({
              engineKey,
              scope,
              query: messageQuery,
              chats,
              failed: false,
            });
        },
        () => {
          if (active)
            setSearchSnapshot({
              engineKey,
              scope,
              query: messageQuery,
              chats: [],
              failed: true,
            });
        },
      );
    }, 250);
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [
    engineKey,
    scope,
    archiveCount,
    body,
    messageQuery,
    validBodyQuery,
    online,
    retry,
  ]);

  const data =
    snapshot?.engineKey === engineKey && snapshot.scope === scope
      ? snapshot
      : undefined;
  // Turning off body search or changing the term removes all old snippets synchronously.
  const search =
    body &&
    validBodyQuery &&
    searchSnapshot?.engineKey === engineKey &&
    searchSnapshot.scope === scope &&
    searchSnapshot.query === messageQuery
      ? searchSnapshot
      : undefined;
  const bodyTerm = body && validBodyQuery ? term : undefined;
  const items = useMemo(
    () =>
      archiveItems(
        tree,
        bots,
        closed,
        data?.failed === false ? data.chats : undefined,
        search?.failed === false ? search.chats : undefined,
        bodyTerm,
        t,
      ),
    [tree, bots, closed, data, search, bodyTerm, t],
  );
  const filtered = useMemo(() => {
    const now = new Date();
    const month = new Date(now.getFullYear(), now.getMonth(), 1).getTime();
    const week = now.getTime() - 7 * 24 * 60 * 60 * 1000;
    const words = term.split(/\s+/u);
    return items
      .filter((item) => {
        if (kind !== "all" && item.kind !== kind) return false;
        if (bot !== "all" && !item.bots.some(({ id }) => String(id) === bot))
          return false;
        if (
          period !== "all" &&
          (item.archived === undefined ||
            (period === "month"
              ? item.archived < month
              : period === "week"
                ? item.archived < week
                : item.archived >= month))
        )
          return false;
        const text = [
          item.title,
          item.location,
          ...item.bots.map(({ name }) => name),
        ]
          .join(" ")
          .normalize("NFKC")
          .toLocaleLowerCase();
        return (
          term === "" ||
          words.every((word) => text.includes(word)) ||
          item.match !== undefined
        );
      })
      .sort((a, b) => {
        if (sort === "title") return a.title.localeCompare(b.title);
        if (a.archived === undefined || b.archived === undefined) {
          if (a.archived !== b.archived)
            return a.archived === undefined ? 1 : -1;
          return a.title.localeCompare(b.title);
        }
        return (
          (sort === "oldest"
            ? a.archived - b.archived
            : b.archived - a.archived) || a.key.localeCompare(b.key)
        );
      });
  }, [items, kind, bot, period, term, sort]);
  const currentPage = Math.min(
    page,
    Math.max(0, Math.ceil(filtered.length / PAGE_SIZE) - 1),
  );
  const shown = filtered.slice(
    currentPage * PAGE_SIZE,
    (currentPage + 1) * PAGE_SIZE,
  );
  const selected = shown.find(({ key }) => key === selectedKey) ?? shown[0];
  // The row opened has its place once the dates to sort by are here.
  const returned =
    place !== null && data !== undefined && selected?.key === place.selectedKey;
  const landed = useRef(false);
  useEffect(() => {
    if (!returned || landed.current) return;
    landed.current = true;
    // Whatever the user went on to meanwhile keeps the focus.
    if (document.activeElement?.matches("input, button, [role=menuitem]"))
      return;
    listRef.current
      ?.querySelector<HTMLButtonElement>("[aria-current=true]")
      ?.focus();
  }, [returned]);
  const canRestore = online && changeTree !== undefined;
  const bodyLoading =
    body &&
    validBodyQuery &&
    online &&
    engineKey !== "" &&
    search === undefined;
  const failed = data?.failed === true || search?.failed === true;
  const changed =
    query !== "" ||
    kind !== "all" ||
    bot !== "all" ||
    period !== "all" ||
    body ||
    sort !== "recent";
  const update = (set: (value: string) => void, value: string) => {
    set(value);
    setPage(0);
    setDrillIn(false);
  };
  const reset = () => {
    setQuery("");
    setKind("all");
    setBot("all");
    setPeriod("all");
    setSort("recent");
    setBody(false);
    setSearchSnapshot(undefined);
    setPage(0);
    setDrillIn(false);
  };
  /** Opens the item's chat in the chats' own place. */
  const open = (item: ArchiveItem) => {
    if (item.page === undefined) return;
    keepArchivePlace({
      engineKey,
      query,
      body,
      kind,
      bot,
      period,
      sort,
      page: currentPage,
      selectedKey: item.key,
    });
    navigate("workspace", item.page);
  };
  const restore = (item: ArchiveItem) => {
    if (!canRestore || item.change === undefined) return;
    const { title } = item;
    const at = shown.findIndex(({ key }) => key === item.key);
    // The tree has it back from here on, unless the engine refuses.
    void changeTree(item.change)
      .catch((error: unknown) => {
        if (mounted.current)
          setNotice({ engineKey, title, failure: { error } });
      })
      .finally(() => {
        // Metadata read meanwhile may predate the change.
        if (mounted.current) setRetry((count) => count + 1);
      });
    setNotice({ engineKey, title });
    setDrillIn(false);
    window.requestAnimationFrame(() => {
      if (!mounted.current) return;
      const buttons =
        listRef.current?.querySelectorAll<HTMLButtonElement>("button");
      const next = buttons?.[Math.max(0, Math.min(at, buttons.length - 1))];
      if (next !== undefined) next.focus();
      else {
        const section = document.getElementById(ARCHIVE_ID);
        if (section !== null) {
          section.tabIndex = -1;
          section.focus({ preventScroll: true });
        }
      }
    });
  };
  const onMenu = (event: MenuEvent, item: ArchiveItem) => {
    openMenu(event, () =>
      item.kind === "closed"
        ? [
            {
              label: t("menu.viewHistory"),
              icon: History,
              onSelect: () => {
                open(item);
              },
            },
          ]
        : canRestore
          ? [
              {
                label: t("menu.restore"),
                icon: ArchiveRestore,
                onSelect: () => {
                  restore(item);
                },
              },
            ]
          : [],
    );
  };
  const select = (item: ArchiveItem) => {
    setSelectedKey(item.key);
    setDrillIn(true);
    window.requestAnimationFrame(() => {
      if (!window.matchMedia("(min-width: 64rem)").matches)
        backRef.current?.focus();
    });
  };
  const back = () => {
    setDrillIn(false);
    window.requestAnimationFrame(() => {
      listRef.current
        ?.querySelector<HTMLButtonElement>("[aria-current=true]")
        ?.focus();
    });
  };

  return (
    <SettingsPage title={t("settings.page.archived")} wide>
      <SettingsSection
        id={ARCHIVE_ID}
        busy={tree === undefined && online && closed.length === 0}
      >
        <SettingsGroup layout="list">
          <div
            className={cn(
              "mb-3 flex flex-col gap-2",
              drillIn && "max-lg:hidden",
            )}
          >
            <div className="relative">
              <Search
                aria-hidden="true"
                className="
                  pointer-events-none absolute top-3 left-3 size-4
                  text-muted-foreground
                "
              />
              <LiveSearchInput
                value={query}
                onChange={(event) => {
                  update(setQuery, event.currentTarget.value);
                }}
                aria-label={t("roster.archiveUi.search")}
                placeholder={
                  body
                    ? t("roster.archiveUi.placeholderBody")
                    : t("roster.archiveUi.placeholder")
                }
                className="rounded-full bg-surface-raised pl-10 text-sm"
              />
            </div>
            <div className="flex flex-wrap items-center gap-2">
              <SettingsSelect
                aria-label={t("roster.archiveUi.type")}
                value={kind}
                onValueChange={(value) => {
                  update(setKind, value);
                }}
                options={[
                  { value: "all", label: t("roster.archiveUi.allTypes") },
                  { value: "chat", label: t("roster.page.chat") },
                  { value: "folder", label: t("settings.chats.folder") },
                  { value: "closed", label: t("roster.archiveUi.closed") },
                ]}
              />
              <SettingsSelect
                aria-label={t("roster.archiveUi.bot")}
                value={bot}
                onValueChange={(value) => {
                  update(setBot, value);
                }}
                options={[
                  { value: "all", label: t("roster.archiveUi.allBots") },
                  ...bots.map(({ id, name }) => ({ value: id, label: name })),
                ]}
              />
              <SettingsSelect
                aria-label={t("roster.archiveUi.period")}
                value={period}
                onValueChange={(value) => {
                  update(setPeriod, value);
                }}
                options={[
                  { value: "all", label: t("roster.archiveUi.allTime") },
                  { value: "month", label: t("roster.archiveUi.month") },
                  { value: "week", label: t("roster.archiveUi.week") },
                  { value: "older", label: t("roster.archiveUi.older") },
                ]}
              />
              {changed ? (
                <Button variant="ghost" size="sm" onClick={reset}>
                  {t("roster.archiveUi.reset")}
                </Button>
              ) : null}
            </div>
            <details className="text-xs text-muted-foreground">
              <summary
                className="
                  flex min-h-8 cursor-pointer list-none items-center gap-2
                "
              >
                <Search className="size-4" aria-hidden="true" />
                {t("roster.archiveUi.scope")}
                <span className="max-lg:hidden">
                  {body
                    ? t("roster.archiveUi.scopeBody")
                    : t("roster.archiveUi.scopeDefault")}
                </span>
                <ChevronDown className="size-4" aria-hidden="true" />
              </summary>
              <div className="flex flex-wrap items-center gap-x-4 gap-y-1 py-2">
                <Checkbox
                  checked={body}
                  onCheckedChange={(value) => {
                    setBody(value);
                    setSearchSnapshot(undefined);
                    setPage(0);
                    setDrillIn(false);
                  }}
                  label={t("roster.archiveUi.includeBody")}
                />
              </div>
            </details>
            {body && term !== "" && !validBodyQuery ? (
              <p role="status" className="text-xs text-muted-foreground">
                {t("roster.archiveUi.queryLength")}
              </p>
            ) : null}
          </div>
          {failed ? (
            <div
              role="alert"
              className="
                flex flex-wrap items-center gap-2 text-sm text-destructive
              "
            >
              <span>{t("roster.archiveUi.failed")}</span>
              <Button
                variant="secondary"
                size="sm"
                onClick={() => {
                  setSnapshot(undefined);
                  setSearchSnapshot(undefined);
                  setRetry((value) => value + 1);
                }}
                disabled={!online}
              >
                {t("common.tryAgain")}
              </Button>
            </div>
          ) : null}
          {!canRestore &&
          items.some(({ kind: itemKind }) => itemKind !== "closed") ? (
            <p role="status" className="text-xs text-muted-foreground">
              {t("settings.archived.connect")}
            </p>
          ) : null}
          {body && !online ? (
            <p role="status" className="text-xs text-muted-foreground">
              {t("roster.archiveUi.searchOffline")}
            </p>
          ) : null}
          <div
            className="
              grid items-stretch gap-6
              lg:grid-cols-5
            "
          >
            <div
              className={cn(
                `
                  min-w-0
                  lg:col-span-3
                `,
                drillIn && "max-lg:hidden",
              )}
            >
              <div
                className="
                  mb-2 flex items-center justify-between gap-2 text-xs
                  text-muted-foreground
                "
              >
                <span role="status">
                  {bodyLoading
                    ? t("roster.messages.searching")
                    : term === ""
                      ? t("roster.archiveUi.total", { count: filtered.length })
                      : t("roster.archiveUi.results", {
                          count: filtered.length,
                        })}
                </span>
                <SettingsSelect
                  aria-label={t("roster.archiveUi.sort")}
                  value={sort}
                  onValueChange={(value) => {
                    update(setSort, value);
                  }}
                  options={[
                    { value: "recent", label: t("roster.archiveUi.recent") },
                    { value: "oldest", label: t("roster.archiveUi.oldest") },
                    { value: "title", label: t("roster.archiveUi.titleSort") },
                  ]}
                />
              </div>
              <ul
                ref={listRef}
                aria-label={t("settings.archived.list")}
                className="flex flex-col gap-1"
              >
                {shown.map((item) => (
                  <li
                    key={item.key}
                    onContextMenu={(event) => {
                      onMenu(event, item);
                    }}
                    onKeyDown={(event) => {
                      onMenu(event, item);
                    }}
                    onTouchStart={(event) => {
                      onMenu(event, item);
                    }}
                  >
                    <Button
                      variant="ghost"
                      aria-current={
                        selected?.key === item.key ? true : undefined
                      }
                      // A chat opens when pressed: its details follow the
                      // pointer and the keyboard.
                      onMouseEnter={() => {
                        if (item.kind === "chat") setSelectedKey(item.key);
                      }}
                      onFocus={() => {
                        if (item.kind === "chat") setSelectedKey(item.key);
                      }}
                      onClick={() => {
                        if (item.kind === "chat") open(item);
                        else select(item);
                      }}
                      className={cn(
                        `
                          w-full min-w-0 justify-start gap-3 rounded-xl
                          bg-surface-raised px-4 py-4 text-left font-normal
                          whitespace-normal
                          hover:bg-surface-raised
                        `,
                        selected?.key === item.key &&
                          "lg:inset-ring-2 lg:inset-ring-foreground",
                      )}
                    >
                      <ArchiveMark item={item} />
                      <span className="flex min-w-0 flex-1 flex-col gap-1">
                        <span
                          className="
                            flex min-w-0 items-center gap-2 text-sm font-medium
                            text-foreground
                          "
                        >
                          <span className="truncate">
                            <ArchiveText text={item.title} term={term} />
                          </span>{" "}
                          {item.kind !== "chat" ? (
                            <Badge
                              variant="secondary"
                              className="
                                shrink-0 bg-background px-1 text-xs font-normal
                                text-foreground
                              "
                            >
                              {item.kind === "folder"
                                ? t("settings.chats.folder")
                                : t("roster.archiveUi.closedBadge")}
                            </Badge>
                          ) : null}
                        </span>{" "}
                        <span className="truncate text-xs text-muted-foreground">
                          <ArchiveText text={item.detail} term={term} />
                        </span>{" "}
                        {item.match === undefined ? null : (
                          <span
                            className="
                              line-clamp-2 text-xs text-muted-foreground
                            "
                          >
                            {t("roster.archiveUi.match")} ·{" "}
                            <ArchiveText
                              text={item.match.snippet}
                              term={term}
                            />
                          </span>
                        )}
                      </span>{" "}
                      {item.archived === undefined ? null : (
                        <time
                          dateTime={new Date(item.archived).toISOString()}
                          className="
                            self-start pt-1 text-xs text-muted-foreground
                          "
                        >
                          {shortDate(item.archived)}
                        </time>
                      )}
                    </Button>
                  </li>
                ))}
              </ul>
              {shown.length === 0 ? (
                <div
                  className="
                    flex flex-col items-center gap-3 py-16 text-center text-sm
                    text-muted-foreground
                  "
                >
                  <Search className="size-6" aria-hidden="true" />
                  <p>
                    {tree === undefined && online && closed.length === 0
                      ? t("common.loading")
                      : term === "" && !changed
                        ? t("settings.archived.empty")
                        : t("roster.archiveUi.none")}
                  </p>
                  {changed ? (
                    <Button variant="secondary" size="sm" onClick={reset}>
                      {t("roster.archiveUi.resetSearch")}
                    </Button>
                  ) : null}
                </div>
              ) : null}
              <div
                className="
                  mt-2 flex items-center justify-between text-xs
                  text-muted-foreground
                "
              >
                <span>
                  {filtered.length > 0
                    ? t("roster.archiveUi.range", {
                        from: currentPage * PAGE_SIZE + 1,
                        to: Math.min(
                          (currentPage + 1) * PAGE_SIZE,
                          filtered.length,
                        ),
                        count: filtered.length,
                      })
                    : null}
                </span>
                <div className="flex gap-1">
                  <Button
                    variant="ghost"
                    size="icon"
                    aria-label={t("roster.archiveUi.previous")}
                    disabled={currentPage === 0}
                    onClick={() => {
                      setPage(currentPage - 1);
                    }}
                  >
                    <ChevronLeft className="size-4" aria-hidden="true" />
                  </Button>
                  <Button
                    variant="ghost"
                    size="icon"
                    aria-label={t("roster.archiveUi.next")}
                    disabled={(currentPage + 1) * PAGE_SIZE >= filtered.length}
                    onClick={() => {
                      setPage(currentPage + 1);
                    }}
                  >
                    <ChevronRight className="size-4" aria-hidden="true" />
                  </Button>
                </div>
              </div>
            </div>
            <div
              className={cn(
                `
                  min-w-0
                  lg:col-span-2 lg:flex lg:flex-col
                `,
                !drillIn && "max-lg:hidden",
              )}
            >
              <ArchiveDetails
                item={selected}
                term={term}
                drillIn={drillIn}
                backRef={backRef}
                onBack={back}
                onRestore={() => {
                  if (selected !== undefined) restore(selected);
                }}
                onHistory={() => {
                  if (selected !== undefined) open(selected);
                }}
                canRestore={canRestore}
              />
            </div>
          </div>
          {notice?.engineKey !== engineKey ? null : notice.failure ===
            undefined ? (
            <p role="status" className="text-sm text-muted-foreground">
              {t("settings.archived.restored", { title: notice.title })}
            </p>
          ) : (
            <p role="alert" className="text-sm text-destructive">
              {t("settings.archived.failed", {
                title: notice.title,
                problem: changeProblem(notice.failure.error),
              })}
            </p>
          )}
          {menu}
        </SettingsGroup>
      </SettingsSection>
    </SettingsPage>
  );
}
