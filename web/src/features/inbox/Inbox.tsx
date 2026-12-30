import {
  Bell,
  CheckCheck,
  ChevronLeft,
  Inbox as Tray,
  ListFilter,
} from "lucide-react";
import {
  useContext,
  useId,
  useLayoutEffect,
  useMemo,
  type RefObject,
} from "react";

import { selectionFeedback } from "../../haptics";
import { useT, type PlainKey } from "../../i18n";
import {
  Badge,
  Button,
  cn,
  Tooltip,
  useQuickActions,
  useShortcuts,
} from "../../ui";
import { botLabels } from "../labels";
import type { SharedThread } from "../people/threads";
import { useToday } from "../roster/chatTime";
import { MobileNavigation, NavigationButton } from "../shell/MobileNavigation";
import type { Item } from "./api";
import { chatOf } from "./chosen";
import { InboxIdeas } from "./InboxIdeas";
import { InboxRow, ListHeading, type RowSource } from "./InboxRow";
import { itemLabel, senderName } from "./label";
import type { InboxState } from "./useInbox";

/** Reading an item clears its unread mark, not an outstanding decision. */
function useTotals(items: readonly Item[]) {
  return useMemo(() => {
    let pending = 0;
    let unread = 0;
    for (const item of items) {
      if (item.pending) pending++;
      if (!item.read) unread++;
    }
    return { pending, unread };
  }, [items]);
}

/** Beside the chat list's other controls it closes what it opened. */
export function InboxButton({
  state,
  active,
  onOpen,
  onClose,
}: {
  readonly state: InboxState;
  readonly active: boolean;
  readonly onOpen: () => void;
  readonly onClose: () => void;
}) {
  const t = useT();
  const status = useId();
  const { pending, unread } = useTotals(state.items);
  const counts =
    pending > 0
      ? t("inbox.counts", { pending, unread })
      : t("inbox.counts.unread", { count: unread });
  const mobile = useContext(MobileNavigation);
  const shortcuts = useShortcuts();
  const count = pending > 0 ? pending : unread;
  // Laid over the button, not in it: a number shown in it would have to be
  // part of its name.
  const badge =
    count > 0 ? (
      <Badge
        aria-hidden="true"
        className={cn(
          `
            pointer-events-none absolute min-w-4 justify-center rounded-full
            px-1 py-0 tabular-nums ring-2 ring-sidebar
          `,
          mobile
            ? "-top-3 left-4"
            : `
              -top-1 left-5
              pointer-coarse:top-1 pointer-coarse:left-6
            `,
          pending > 0 && "bg-warning text-warning-foreground",
        )}
      >
        {count >= 99 ? "99+" : count}
      </Badge>
    ) : null;
  if (mobile) {
    return (
      <NavigationButton
        icon={Bell}
        label={t("inbox.open")}
        current={active}
        indicator={badge}
        description={counts}
        onClick={onOpen}
      />
    );
  }
  return (
    <Tooltip
      label={active ? t("inbox.close") : t("inbox.open")}
      shortcut={shortcuts.label("inbox")}
      align="start"
    >
      {(trigger) => (
        <>
          <Button
            {...trigger}
            size="icon"
            variant="ghost"
            aria-describedby={status}
            aria-keyshortcuts={shortcuts.aria("inbox")}
            className={cn(active && "bg-selected text-foreground")}
            onClick={active ? onClose : onOpen}
          >
            <Bell aria-hidden="true" className="size-4" />
          </Button>
          <span id={status} className="sr-only">
            {counts}
          </span>
          {badge}
        </>
      )}
    </Tooltip>
  );
}

const filters = ["all", "pending", "replies", "requests"] as const;
type Filter = (typeof filters)[number];
const timeline = ["today", "yesterday", "recent"] as const;
type Heading = "pending" | (typeof timeline)[number];

const filterLabels: Readonly<Record<Filter, PlainKey>> = {
  all: "inbox.filter.all",
  pending: "inbox.needsAttention",
  replies: "inbox.filter.replies",
  requests: "inbox.filter.requests",
};

const headings: Readonly<Record<Heading, PlainKey>> = {
  pending: "inbox.needsAttention",
  today: "inbox.day.today",
  yesterday: "inbox.day.yesterday",
  recent: "inbox.day.recent",
};

/** The filter each kind is under, apart from `pending`. */
const filterOf: Readonly<Partial<Record<Item["kind"], Filter>>> = {
  reply: "replies",
  mention: "replies",
  scheduled: "replies",
  approval: "requests",
  friend: "requests",
  request: "requests",
  offer: "requests",
};

function groupItems(
  items: readonly Item[],
  today: number,
  { filter, unreadOnly }: InboxView,
  /** Stays listed while it is open, although opening it marked it read. */
  chosen: Item | null,
) {
  const day = new Date(today);
  const yesterday = day.setDate(day.getDate() - 1);
  const groups: Record<Heading, Item[]> = {
    pending: [],
    today: [],
    yesterday: [],
    recent: [],
  };
  for (const item of items) {
    if (unreadOnly && item.read && item !== chosen) continue;
    if (filter === "pending" && !item.pending) continue;
    if (
      (filter === "replies" || filter === "requests") &&
      filterOf[item.kind] !== filter
    )
      continue;
    if (item.pending) groups.pending.push(item);
    else if (item.at >= today) groups.today.push(item);
    else if (item.at >= yesterday) groups.yesterday.push(item);
    else groups.recent.push(item);
  }
  return { groups, yesterday };
}

/**
 * What the list shows. The workspace keeps this and the place it is scrolled
 * to while the list is away, never a question or draft.
 */
export interface InboxView {
  readonly filter: Filter;
  readonly unreadOnly: boolean;
}

export const ALL_ACTIVITY: InboxView = { filter: "all", unreadOnly: false };

interface Props extends RowSource {
  /** The chats with people, whose rows go by what the chat list calls them. */
  readonly threads: readonly SharedThread[];
  readonly view: InboxView;
  readonly onView: (view: InboxView) => void;
  /** The scrolling list, which takes the focus as the Inbox opens. */
  readonly listRef: RefObject<HTMLElement | null>;
  /** How far down the list was when it was last left. */
  readonly placeRef: RefObject<number>;
  /** Inert under a back swipe. No additional requests. */
  readonly preview?: boolean;
  /** Absent on mobile, where the bottom bar replaces the back button. */
  readonly onBack?: (() => void) | undefined;
  /** The item whose chat is open beside the list. */
  readonly chosen?: Item | null;
  /** The chat open beside the list, as `chatOf` names it. */
  readonly openChat?: string | null;
  readonly onOpen: (item: Item) => void;
}

const empty: Readonly<Record<Filter, PlainKey>> = {
  all: "inbox.empty.all",
  pending: "inbox.empty.needsAttention",
  replies: "inbox.empty.replies",
  requests: "inbox.empty.requests",
};

/**
 * Everything that happened, what waits for the user first. On wide screens
 * it has the chat list's place in the rail with the item's chat beside it,
 * on narrow ones a screen of its own.
 */
export function Inbox({
  state,
  engine,
  asking,
  people,
  threads,
  view,
  onView,
  listRef,
  placeRef,
  preview = false,
  onBack,
  chosen = null,
  openChat = null,
  onOpen,
}: Props) {
  const t = useT();
  const { items, error, loading } = state;
  const { bots, tree } = engine;
  const { filter, unreadOnly } = view;
  const online = engine.status === "online";
  const titleId = useId();
  const { open: openMenu, menu } = useQuickActions();
  const today = useToday();
  const mobile = onBack === undefined;
  useLayoutEffect(() => {
    const element = listRef.current;
    if (!element) return;
    element.scrollTop = placeRef.current;
    return () => {
      placeRef.current = element.scrollTop;
    };
  }, [listRef, placeRef]);
  const { pending, unread } = useTotals(items);
  const { groups, yesterday } = useMemo(
    () => groupItems(items, today, view, chosen),
    [items, today, view, chosen],
  );
  const names = useMemo(() => botLabels(bots), [bots]);
  const chats = useMemo(
    () => new Map(tree?.chats.map((chat) => [String(chat.id), chat])),
    [tree],
  );
  const rooms = useMemo(
    () => new Map(threads.map((thread) => [thread.id, thread])),
    [threads],
  );
  const pictures = useMemo(
    () => new Map(people?.contacts.map(({ id, avatar }) => [id, avatar])),
    [people?.contacts],
  );
  const filtered = filter !== "all" || unreadOnly;
  const none =
    groups.pending.length === 0 &&
    timeline.every((heading) => groups[heading].length === 0);
  const emptyState = useMemo(() => {
    if (!online || error || loading || !none) return null;
    return (
      <div className="flex flex-col items-center gap-3 px-3 py-12 text-center">
        <p
          role="status"
          className="
            text-sm text-muted-foreground
            max-lg:text-base
          "
        >
          {t(unreadOnly ? "inbox.empty.unread" : empty[filter])}
        </p>
        {filtered && (
          <Button
            variant="secondary"
            size="sm"
            className="max-lg:text-base"
            onClick={() => {
              if (mobile) selectionFeedback();
              onView(ALL_ACTIVITY);
            }}
          >
            {t("inbox.showAll")}
          </Button>
        )}
      </div>
    );
  }, [
    t,
    online,
    error,
    loading,
    none,
    filtered,
    filter,
    unreadOnly,
    mobile,
    onView,
  ]);

  function markAllRead() {
    // All means the whole Inbox, not just this filter. Resolving
    // work is always a separate, explicit action.
    const ids: string[] = [];
    for (const item of items) {
      if (!item.read) ids.push(item.id);
    }
    state.markRead(ids);
  }

  function activity(heading: Heading) {
    const rows = groups[heading];
    if (rows.length === 0) return null;
    return (
      <div key={heading}>
        <ListHeading>{t(headings[heading])}</ListHeading>
        <ol
          aria-label={t(headings[heading])}
          className={cn(
            "flex flex-col",
            heading === "pending" ? "gap-1" : "gap-0.5",
          )}
        >
          {rows.map((item) => {
            const { sender, session, room } = item;
            const isChosen = item.id === chosen?.id;
            const name = senderName(item, names);
            const label = itemLabel(
              item,
              name,
              session === null ? undefined : chats.get(session),
              room === null ? undefined : rooms.get(room),
            );
            return (
              <InboxRow
                key={item.id}
                item={item}
                day={heading === "yesterday" ? yesterday : today}
                name={name}
                heading={label.heading}
                aside={label.aside}
                avatar={
                  sender?.kind === "person" && sender.id !== null
                    ? (pictures.get(sender.id) ?? "")
                    : ""
                }
                chosen={isChosen}
                answered={
                  item.kind === "friend"
                    ? isChosen
                    : openChat !== null && chatOf(item) === openChat
                }
                state={state}
                engine={engine}
                asking={asking}
                people={people}
                onOpen={onOpen}
                onMenu={openMenu}
              />
            );
          })}
        </ol>
      </div>
    );
  }

  return (
    <>
      <header
        className="
          flex shrink-0 flex-col gap-2
          max-lg:pb-2
          lg:px-3 lg:rail-gap lg:pb-1
        "
      >
        <div
          className="
            flex items-center
            max-lg:tab-header max-lg:pb-0
            lg:gap-2
          "
        >
          {mobile ? null : (
            <Tooltip label={t("inbox.back")} align="start" placement="below">
              {(trigger) => (
                <Button
                  {...trigger}
                  variant="ghost"
                  size="icon"
                  className="
                    bg-sidebar-raised
                    hover:bg-secondary
                  "
                  onClick={onBack}
                >
                  <ChevronLeft aria-hidden="true" className="size-4" />
                </Button>
              )}
            </Tooltip>
          )}
          <h2
            id={titleId}
            className="
              mr-auto text-base font-semibold
              max-lg:text-2xl max-lg:tracking-tight
            "
          >
            {t("inbox.title")}
          </h2>
          <span className="flex shrink-0 items-center">
            <Tooltip
              label={t("inbox.filter.unread")}
              align="end"
              placement="below"
            >
              {(trigger) => (
                <Button
                  {...trigger}
                  variant="ghost"
                  size="icon"
                  aria-pressed={unreadOnly}
                  className="
                    aria-pressed:bg-selected aria-pressed:text-foreground
                    aria-pressed:hover:bg-selected
                    aria-pressed:hover:text-foreground
                    aria-pressed:active:bg-selected
                  "
                  onClick={() => {
                    if (mobile) selectionFeedback();
                    onView({ filter, unreadOnly: !unreadOnly });
                  }}
                >
                  <ListFilter
                    aria-hidden="true"
                    className="
                      size-5
                      lg:size-4
                    "
                  />
                </Button>
              )}
            </Tooltip>
            <Tooltip
              label={t("inbox.markAllRead")}
              align="end"
              placement="below"
            >
              {(trigger) => (
                <Button
                  {...trigger}
                  variant="ghost"
                  size="icon"
                  disabled={!online || unread === 0}
                  onClick={markAllRead}
                >
                  <CheckCheck
                    aria-hidden="true"
                    className="
                      size-5
                      lg:size-4
                    "
                  />
                </Button>
              )}
            </Tooltip>
          </span>
        </div>
        <div
          role="group"
          aria-label={t("inbox.filters")}
          className="
            flex flex-wrap gap-0.5
            max-lg:px-2
            lg:-mx-1
          "
        >
          {filters.map((choice) => (
            <Button
              key={choice}
              size="sm"
              variant="ghost"
              aria-pressed={filter === choice}
              className="
                rounded-full
                aria-pressed:bg-selected aria-pressed:text-foreground
                aria-pressed:hover:bg-selected
                aria-pressed:hover:text-foreground
                aria-pressed:active:bg-selected
                max-lg:text-sm
                lg:px-2
              "
              onClick={() => {
                if (filter === choice) return;
                if (mobile) selectionFeedback();
                onView({ filter: choice, unreadOnly });
              }}
            >
              {t(filterLabels[choice])}
              {choice === "pending" && pending > 0 && (
                <span className="text-muted-foreground tabular-nums">
                  {pending}
                </span>
              )}
            </Button>
          ))}
        </div>
      </header>
      <section
        ref={listRef}
        aria-labelledby={titleId}
        tabIndex={0}
        className="
          min-h-0 flex-1 rail-fade overflow-y-auto overscroll-contain px-2
          focus-visible:inset-ring-2 focus-visible:inset-ring-ring
          focus-visible:outline-hidden
          max-lg:pb-4
        "
      >
        <div className="flex w-full flex-col gap-2">
          {!online ? (
            <p
              role="status"
              className="
                px-3 py-2 text-sm text-muted-foreground
                max-lg:text-base
              "
            >
              {t("inbox.offline")}
            </p>
          ) : error ? (
            <div
              className="
                flex flex-wrap items-center justify-between gap-2 rounded-xl
                nest-card-1 p-3
              "
            >
              <p
                role="alert"
                className="
                  text-sm text-destructive
                  max-lg:text-base
                "
              >
                {t("inbox.failed")}
              </p>
              <Button
                size="sm"
                variant="secondary"
                className="max-lg:text-base"
                onClick={state.refresh}
              >
                {t("common.tryAgain")}
              </Button>
            </div>
          ) : loading && items.length === 0 ? (
            <p
              role="status"
              className="
                py-8 text-center text-sm text-muted-foreground
                max-lg:text-base
              "
            >
              {t("inbox.loading")}
            </p>
          ) : null}
          {activity("pending")}
          {filtered || preview ? (
            emptyState
          ) : (
            <InboxIdeas engine={engine} fallback={emptyState} />
          )}
          {timeline.map(activity)}
        </div>
      </section>
      {menu}
    </>
  );
}

/** The pane beside the list until an item is chosen. */
export function NothingChosen({ state }: { readonly state: InboxState }) {
  const t = useT();
  const { pending } = useTotals(state.items);
  if (state.loading) return null;
  return (
    <div
      className="
        flex min-h-0 flex-1 flex-col items-center justify-center gap-3 px-8
        pb-16 text-center
      "
    >
      <span
        aria-hidden="true"
        className="
          flex h-12 w-12 items-center justify-center rounded-full
          bg-surface-raised text-muted-foreground
        "
      >
        <Tray className="size-5" />
      </span>
      <div className="flex flex-col gap-0.5">
        {state.items.length === 0 ? null : (
          <p className="text-base font-medium">{t("inbox.choose")}</p>
        )}
        <p className="text-sm text-muted-foreground">
          {pending === 0
            ? t(empty.pending)
            : t("inbox.pending", { count: pending })}
        </p>
      </div>
    </div>
  );
}
