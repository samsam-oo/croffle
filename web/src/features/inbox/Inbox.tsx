import {
  AtSign,
  Bell,
  Check,
  CheckCheck,
  ChevronRight,
  CircleAlert,
  CircleCheck,
  Clock,
  Inbox as Tray,
  LockKeyhole,
  MessageCircle,
  MessageCircleQuestionMark,
  MessagesSquare,
  ShieldAlert,
  UserPlus,
  Users,
} from "lucide-react";
import {
  memo,
  useContext,
  useEffectEvent,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { selectionFeedback } from "../../haptics";
import { Badge, Button, Checkbox, cn, Tooltip } from "../../ui";
import type { AskingView } from "../chat/asking/useAsking";
import { PlainText } from "../chat/PlainText";
import type { Engine } from "../connection";
import { chatTime, useToday } from "../roster/chatTime";
import { MobileNavigation, NavigationButton } from "../shell/MobileNavigation";
import type { Item } from "./api";
import { InboxIdeas } from "./InboxIdeas";
import { inlineQuestion, QuickAnswer } from "./QuickAnswer";
import type { InboxState } from "./useInbox";

/** The bell counts outstanding decisions, not messages. Reading one never
 * clears that count. Ordinary unread activity gets a dot instead. */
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

export function InboxButton({
  state,
  active,
  onOpen,
}: {
  readonly state: InboxState;
  readonly active: boolean;
  readonly onOpen: () => void;
}) {
  const status = useId();
  const { pending, unread } = useTotals(state.items);
  const counts = (
    <>
      {pending > 0 && `${String(pending)} pending, `}
      {unread} unread
    </>
  );
  const mobile = useContext(MobileNavigation);
  if (mobile) {
    return (
      <NavigationButton
        icon={Bell}
        label="Open Inbox"
        current={active}
        indicator={pending > 0 ? pending : unread > 0 ? "unread" : undefined}
        description={counts}
        onClick={onOpen}
      />
    );
  }
  return (
    <Tooltip label="Open Inbox" align="start">
      {(trigger) => (
        <Button
          {...trigger}
          size="icon"
          variant="ghost"
          aria-label="Open Inbox"
          aria-describedby={status}
          aria-current={active ? "page" : undefined}
          className={cn("relative", active && "bg-selected text-foreground")}
          onClick={onOpen}
        >
          <Bell aria-hidden="true" className="size-4" />
          <span id={status} className="sr-only">
            {counts}
          </span>
          {pending > 0 ? (
            <Badge
              aria-hidden="true"
              className="
                absolute -top-1 -right-1 min-w-4 justify-center rounded-full
                px-1 py-0 tabular-nums
                pointer-coarse:top-1 pointer-coarse:right-0
              "
            >
              {pending > 99 ? "99+" : pending}
            </Badge>
          ) : unread > 0 ? (
            <span
              aria-hidden="true"
              className="
                absolute top-0.5 right-0.5 h-2 w-2 rounded-full bg-primary
                forced-colors:border forced-colors:border-current
                pointer-coarse:top-2 pointer-coarse:right-2
              "
            />
          ) : null}
        </Button>
      )}
    </Tooltip>
  );
}

const filters = ["All", "Needs attention", "Replies", "Requests"] as const;
type Filter = (typeof filters)[number];
const timeline = ["Today", "Yesterday", "Recent"] as const;
type Heading = "Needs attention" | (typeof timeline)[number];

const sources = {
  reply: { Icon: MessageCircle, label: "Reply", filter: "Replies" },
  mention: { Icon: AtSign, label: "Mention", filter: "Replies" },
  scheduled: { Icon: Clock, label: "Scheduled result", filter: "Replies" },
  question: {
    Icon: MessageCircleQuestionMark,
    label: "Question",
    filter: null,
  },
  choice: { Icon: Users, label: "Account choice", filter: null },
  failure: { Icon: CircleAlert, label: "Failed task", filter: null },
  approval: { Icon: ShieldAlert, label: "Approval", filter: "Requests" },
  friend: { Icon: UserPlus, label: "Friend request", filter: "Requests" },
  request: { Icon: LockKeyhole, label: "Private request", filter: "Requests" },
  offer: {
    Icon: MessagesSquare,
    label: "Follow-up request",
    filter: "Requests",
  },
};

function sourceLabel({ kind, count, session, pending }: Item) {
  if (kind === "reply" && count > 1) return `${String(count)} replies`;
  if (kind === "mention" && count > 1) return `${String(count)} mentions`;
  if (kind === "scheduled" && count > 1)
    return `${String(count)} scheduled results`;
  if (kind === "failure" && !pending) return "Failed task · Resolved";
  if (kind === "approval" && session === "0") {
    return pending ? "Review channel approval" : "Channel approval";
  }
  if (pending) {
    if (kind === "question") return "Answer needed";
    if (kind === "choice") return "Choose an account";
    if (kind === "approval") return "Review approval";
    if (kind === "request") return "Review private request";
    if (kind === "friend") return "Review friend request";
    if (kind === "offer") return "Review follow-up request";
  }
  return sources[kind].label;
}

function groupItems(
  items: readonly Item[],
  today: number,
  filter: Filter,
  unreadOnly: boolean,
) {
  const day = new Date(today);
  const yesterday = day.setDate(day.getDate() - 1);
  const groups: Record<Heading, Item[]> = {
    "Needs attention": [],
    Today: [],
    Yesterday: [],
    Recent: [],
  };
  for (const item of items) {
    if (unreadOnly && item.read) continue;
    if (filter === "Needs attention" && !item.pending) continue;
    if (
      (filter === "Replies" || filter === "Requests") &&
      sources[item.kind].filter !== filter
    )
      continue;
    if (item.pending) groups["Needs attention"].push(item);
    else if (item.at >= today) groups.Today.push(item);
    else if (item.at >= yesterday) groups.Yesterday.push(item);
    else groups.Recent.push(item);
  }
  return { groups, yesterday };
}

/** Only the list's place survives leaving it, never a question or draft. */
export interface InboxPosition {
  readonly filter: Filter;
  readonly unreadOnly: boolean;
  readonly scrollTop: number;
}

interface Props {
  readonly state: InboxState;
  readonly position?: InboxPosition | null;
  readonly remember?: ((position: InboxPosition) => void) | undefined;
  /** Inert under a back swipe. No editors or additional requests. */
  readonly preview?: boolean;
  /** Workspace error for the open Inbox, never its swipe preview. */
  readonly banner?: ReactNode;
  /** Null on mobile, where the bottom bar replaces the back button. */
  readonly back: ReactNode;
  readonly onOpen: (item: Item) => void;
  readonly asking: AskingView;
  readonly engine: Engine;
}

const fullDate = new Intl.DateTimeFormat(undefined, {
  dateStyle: "medium",
  timeStyle: "short",
});

// Streaming a reply elsewhere changes Workspace's callbacks but not the
// timestamps or untrusted text that the activity list needs to format.
const Summary = memo(function Summary({
  item,
  day,
  labelId,
  question,
}: {
  readonly item: Item;
  readonly day: number;
  readonly labelId: string;
  readonly question: string | undefined;
}) {
  const { kind, at, title, pending, read } = item;
  const { Icon } = sources[kind];
  const body = question ?? item.body;
  const time = chatTime(at, day);
  const failure = pending && kind === "failure";
  return (
    <>
      <span
        aria-hidden="true"
        className={cn(
          `
            relative flex h-8 w-8 shrink-0 items-center justify-center
            rounded-full
          `,
          failure
            ? "bg-destructive/10 text-destructive"
            : pending
              ? "bg-waiting/10 text-waiting"
              : "bg-muted text-muted-foreground",
        )}
      >
        <Icon className="size-4" />
        {!read && (
          <span
            className="
              absolute top-0 right-0 h-2 w-2 rounded-full bg-primary
              forced-colors:border forced-colors:border-current
            "
          />
        )}
      </span>
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span
          className="
            flex items-baseline justify-between gap-2 text-xs
            text-muted-foreground
            max-lg:flex-wrap max-lg:gap-y-0
          "
        >
          {!read && <span className="sr-only">Unread</span>}
          <span
            className={cn(
              "max-lg:text-base",
              failure && "text-destructive",
              pending && !failure && "text-waiting",
            )}
          >
            {sourceLabel(item)}
          </span>
          {time !== null && (
            <time
              dateTime={new Date(at).toISOString()}
              title={fullDate.format(at)}
              className="shrink-0 font-normal tabular-nums"
            >
              {time}
            </time>
          )}
        </span>
        <span id={labelId} className="flex min-w-0 flex-col gap-0.5">
          <bdi
            className={cn(
              `
                truncate text-base
                max-lg:text-lg
              `,
              !read && "font-semibold",
            )}
          >
            <PlainText text={title} strict />
          </bdi>
          {body !== "" && (
            <bdi
              className={cn(
                "font-normal wrap-anywhere",
                question === undefined ? "line-clamp-2" : "whitespace-pre-wrap",
                read && !pending && "text-muted-foreground",
              )}
            >
              <PlainText text={body} />
            </bdi>
          )}
        </span>
      </span>
      <ChevronRight
        aria-hidden="true"
        className="size-4 shrink-0 self-center text-muted-foreground"
      />
    </>
  );
});

function Row({
  item,
  day,
  asking,
  onOpen,
  state,
  online,
  preview,
}: Pick<Props, "asking" | "onOpen" | "state" | "preview"> & {
  readonly item: Item;
  readonly day: number;
  readonly online: boolean;
}) {
  const labelId = useId();
  const quick = inlineQuestion(item, asking.requests);
  const failure = item.pending && item.kind === "failure";
  return (
    <li className={cn("rounded-xl", item.pending && "bg-surface")}>
      <Button
        variant="ghost"
        className="
          w-full items-start rounded-xl p-3 text-left whitespace-normal
          text-foreground
          max-lg:text-base
        "
        onClick={() => {
          onOpen(item);
        }}
      >
        <Summary
          item={item}
          day={day}
          labelId={labelId}
          question={quick?.body}
        />
      </Button>
      {!preview && (quick !== null || failure) && (
        <div
          className="
            px-3 pb-3
            sm:ml-10
          "
        >
          {quick ? (
            <QuickAnswer
              key={quick.requestId}
              requestId={quick.requestId}
              question={quick.question}
              labelId={labelId}
              item={item}
              state={state}
              submit={asking.submit}
              online={online}
            />
          ) : (
            <Button
              size="sm"
              variant="secondary"
              className="max-lg:text-base"
              aria-describedby={labelId}
              disabled={!online}
              onClick={() => {
                state.resolve(item.id);
              }}
            >
              <Check aria-hidden="true" className="size-4" />
              Mark resolved
            </Button>
          )}
        </div>
      )}
    </li>
  );
}

const empty = {
  All: "No activity yet",
  "Needs attention": "Nothing needs your attention",
  Replies: "No recent replies or mentions",
  Requests: "No requests",
};

export function Inbox({
  state,
  banner,
  back,
  onOpen,
  asking,
  engine,
  position,
  remember,
  preview = false,
}: Props) {
  const { items, error, loading } = state;
  const online = engine.status === "online";
  const titleId = useId();
  const today = useToday();
  const [filter, setFilter] = useState<Filter>(position?.filter ?? "All");
  const [unreadOnly, setUnreadOnly] = useState(position?.unreadOnly ?? false);
  const mobile = back === null;
  const list = useRef<HTMLElement>(null);
  const [start] = useState(position?.scrollTop ?? 0);
  const leaving = useEffectEvent((element: HTMLElement) => {
    remember?.({ filter, unreadOnly, scrollTop: element.scrollTop });
  });
  useLayoutEffect(() => {
    const element = list.current;
    if (!element) return;
    if (start > 0) element.scrollTop = start;
    return () => {
      leaving(element);
    };
  }, [start]);
  const { pending, unread } = useTotals(items);
  const { groups, yesterday } = useMemo(
    () => groupItems(items, today, filter, unreadOnly),
    [items, today, filter, unreadOnly],
  );
  const filtered = filter !== "All" || unreadOnly;
  const none =
    groups["Needs attention"].length === 0 &&
    timeline.every((heading) => groups[heading].length === 0);
  const emptyState = useMemo(() => {
    if (!online || error || loading || !none) return null;
    const EmptyIcon = filtered ? CircleCheck : Tray;
    return (
      <div className="flex flex-col items-center gap-2 py-12 text-center">
        <span
          className="
            flex h-12 w-12 items-center justify-center rounded-full bg-muted
            text-muted-foreground
          "
        >
          <EmptyIcon aria-hidden="true" className="size-6" />
        </span>
        <p
          role="status"
          className="
            text-base font-medium
            max-lg:text-lg
          "
        >
          {unreadOnly ? "No unread items" : empty[filter]}
        </p>
        {filtered && (
          <Button
            variant="secondary"
            size="sm"
            className="max-lg:text-base"
            onClick={() => {
              if (mobile) selectionFeedback();
              setFilter("All");
              setUnreadOnly(false);
            }}
          >
            Show all activity
          </Button>
        )}
      </div>
    );
  }, [online, error, loading, none, filtered, filter, unreadOnly, mobile]);

  const unreadFilter = (
    <Checkbox
      className={cn(
        `
          gap-2 px-2
          max-lg:text-base
        `,
        mobile
          ? `
            rounded-lg font-medium
            hover:bg-muted
            aria-checked:bg-selected
          `
          : "ml-auto",
      )}
      label="Unread only"
      checked={unreadOnly}
      onCheckedChange={(next) => {
        if (mobile) selectionFeedback();
        setUnreadOnly(next);
      }}
    />
  );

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
        <h3
          className="
            px-2 py-2 text-sm font-semibold text-muted-foreground
            max-lg:text-base max-lg:font-medium
          "
        >
          {heading}
        </h3>
        <ol aria-label={heading} className="flex flex-col gap-1">
          {rows.map((item) => (
            <Row
              key={item.id}
              item={item}
              day={heading === "Yesterday" ? yesterday : today}
              state={state}
              asking={asking}
              online={online}
              onOpen={onOpen}
              preview={preview}
            />
          ))}
        </ol>
      </div>
    );
  }

  return (
    <section
      ref={list}
      aria-labelledby={titleId}
      className={cn(
        `
          min-h-0 flex-1 overflow-y-auto overscroll-contain
          max-lg:bg-sidebar
        `,
        banner ? "scroll-pt-24" : "scroll-pt-16",
      )}
    >
      <div
        className="
          mx-auto flex w-full flex-col gap-3 px-4 pb-4
          lg:thread-width lg:px-6 lg:pt-4 lg:safe-bottom
        "
      >
        <header
          className={cn(
            `
              sticky top-0 z-sticky bg-sidebar
              lg:bg-background
            `,
            !banner && "max-lg:-mb-2",
          )}
        >
          <div
            className="
              flex items-center gap-2
              max-lg:-mx-4 max-lg:tab-header max-lg:bg-sidebar
              lg:min-h-12 lg:py-1
            "
          >
            {back}
            <h2
              id={titleId}
              className="
                mr-auto text-xl font-semibold
                max-lg:text-2xl max-lg:tracking-tight
              "
            >
              Inbox
            </h2>
            {mobile && unreadFilter}
            {mobile ? (
              <Tooltip label="Mark all read" align="end" placement="below">
                {(trigger) => (
                  <Button
                    {...trigger}
                    variant="ghost"
                    size="sm"
                    className="
                      text-base
                      max-sm:w-12 max-sm:px-0
                    "
                    disabled={!online || unread === 0}
                    onClick={markAllRead}
                  >
                    <CheckCheck aria-hidden="true" className="size-5" />
                    <span className="max-sm:hidden">Mark all read</span>
                  </Button>
                )}
              </Tooltip>
            ) : (
              <Button
                variant="ghost"
                size="sm"
                disabled={!online || unread === 0}
                onClick={markAllRead}
              >
                <CheckCheck aria-hidden="true" className="size-4" />
                Mark all read
              </Button>
            )}
          </div>
          {banner}
        </header>
        <div
          className="
            flex flex-wrap items-center justify-between gap-x-2 gap-y-1
          "
        >
          <div
            role="group"
            aria-label="Inbox filters"
            className="
              flex max-w-full rounded-xl bg-muted p-1
              max-sm:grid max-sm:w-full max-sm:grid-cols-2 max-sm:gap-1
            "
          >
            {filters.map((label) => (
              <Button
                key={label}
                size="sm"
                variant="ghost"
                aria-pressed={filter === label}
                className="
                  min-w-0 flex-auto rounded-lg px-2 whitespace-normal
                  hover:bg-secondary
                  max-lg:text-base
                  sm:px-3
                  lg:text-sm
                "
                onClick={() => {
                  if (filter === label) return;
                  if (mobile) selectionFeedback();
                  setFilter(label);
                }}
              >
                {label}
                {label === "Needs attention" && pending > 0 && (
                  <span className="wrap-anywhere tabular-nums">{pending}</span>
                )}
              </Button>
            ))}
          </div>
          {!mobile && unreadFilter}
        </div>
        {!online ? (
          <p
            role="status"
            className="
              px-2 text-sm text-muted-foreground
              max-lg:text-base
            "
          >
            Inbox will update when you reconnect.
          </p>
        ) : error ? (
          <div
            className="
              flex flex-wrap items-center justify-between gap-2 rounded-xl
              bg-surface p-3
            "
          >
            <p
              role="alert"
              className="
                text-sm text-destructive
                max-lg:text-base
              "
            >
              Could not update Inbox. Changes may not have been saved.
            </p>
            <Button
              size="sm"
              variant="secondary"
              className="max-lg:text-base"
              onClick={state.refresh}
            >
              Try again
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
            Loading Inbox…
          </p>
        ) : null}
        {activity("Needs attention")}
        {filtered || preview ? (
          emptyState
        ) : (
          <InboxIdeas engine={engine} fallback={emptyState} />
        )}
        {timeline.map(activity)}
      </div>
    </section>
  );
}
