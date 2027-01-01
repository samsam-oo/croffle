import {
  Archive,
  CircleAlert,
  CircleCheck,
  Ellipsis,
  GitFork,
  MessageCircleQuestionMark,
  ShieldAlert,
  type LucideIcon,
} from "lucide-react";
import {
  useContext,
  useId,
  useRef,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
  type Ref,
  type TouchEvent,
} from "react";
import { createPortal } from "react-dom";

import { t, type PlainKey } from "../../i18n";
import { Badge, Button, cn, type QuickAction } from "../../ui";
import { JobIcon } from "../jobs/JobIcon";
import type { Work } from "./ChatAvatar";
import { chatTime, useToday } from "./chatTime";
import type { Busy, ChatState, RowKey } from "./explorer";
import { FolderEnd, FolderHead } from "./FolderHead";
import { Depth, nestedRows } from "./nesting";
import type { Latest } from "./summary";
import type { Mark, TreeDragProps } from "./useTreeDrag";

/** A state a chat row shows; idle shows nothing. */
type ShownState = Exclude<ChatState, "idle">;

/** Every non-idle state's label: in the row's name and its icon's title. */
const stateLabels: Readonly<Record<ShownState, PlainKey>> = {
  thinking: "roster.state.thinking",
  working: "roster.state.working",
  asking: "roster.state.asking",
  waiting: "roster.state.waiting",
  blocked: "roster.state.blocked",
  done: "roster.state.done",
};

/**
 * Whether a bot is at work, which shows as the ring on the avatar. What waits
 * for the user, or ended, shows at the end of the row instead.
 */
export function isWork(state: ChatState | undefined): state is Work {
  return state === "thinking" || state === "working";
}

/** The icon's color; its shape keeps the state off color alone. */
const stateIcons: Readonly<
  Record<
    Exclude<ShownState, Work>,
    { readonly Icon: LucideIcon; readonly className: string }
  >
> = {
  asking: { Icon: MessageCircleQuestionMark, className: "text-waiting" },
  waiting: { Icon: ShieldAlert, className: "text-waiting" },
  blocked: { Icon: CircleAlert, className: "text-blocked" },
  done: { Icon: CircleCheck, className: "text-done" },
};

/** A chat's live state at the end of its row, named for hover and readers. */
function StateIcon({ state }: { readonly state: Exclude<ShownState, Work> }) {
  const { Icon, className } = stateIcons[state];
  const label = t(stateLabels[state]);
  return (
    <span title={label} className="flex shrink-0">
      <span className="sr-only">, {label}</span>
      <Icon aria-hidden="true" className={cn("size-4 shrink-0", className)} />
    </span>
  );
}

/** The dot a collapsed folder shows while a chat in it is busy. */
const busyDots: Readonly<Record<Busy, string>> = {
  thinking: "bg-thinking",
  working: "bg-working",
  asking: "bg-waiting",
  waiting: "bg-waiting",
};

function BusyDot({ busy }: { readonly busy: Busy }) {
  return (
    <>
      <span className="sr-only">, {t(stateLabels[busy])}</span>
      <span
        aria-hidden="true"
        className={cn("h-2 w-2 shrink-0 rounded-full", busyDots[busy])}
      />
    </>
  );
}

/** How many messages came unseen; the row's description says it in words. */
function UnreadBadge({ count }: { readonly count: number }) {
  return (
    <Badge
      aria-hidden="true"
      className="min-w-5 justify-center rounded-full px-1 tabular-nums"
    >
      {count > 99 ? "99+" : count}
    </Badge>
  );
}

/**
 * What a row is called, on one line. The title wins the room: an aside with
 * too little left for a few letters wraps out of sight.
 */
function RowName({
  title,
  tooltip,
  aside,
  fork,
  strong = false,
}: {
  readonly title: string;
  readonly tooltip: string;
  readonly aside: string | undefined;
  /** Marks the title as that of a forked chat. */
  readonly fork: boolean;
  readonly strong?: boolean;
}) {
  return (
    <span
      className={cn(
        `
          flex h-5 min-w-0 flex-1 flex-wrap content-start items-baseline gap-2
          overflow-hidden
          max-lg:h-6
        `,
        strong && "lg:roster-name",
      )}
    >
      <span
        title={tooltip}
        className={cn("max-w-full truncate", strong && "font-semibold")}
      >
        {fork ? (
          <GitFork
            aria-hidden="true"
            className="
              mr-1 inline size-4 align-text-bottom text-muted-foreground
            "
          />
        ) : null}
        {title}
        {fork ? (
          <span className="sr-only">, {t("roster.fork.label")}</span>
        ) : null}
      </span>
      {aside === undefined ? null : (
        <span
          className="
            min-w-8 flex-1 truncate text-xs font-normal text-muted-foreground
            max-lg:text-base
          "
        >
          <span className="sr-only">, </span>
          {aside}
        </span>
      )}
    </span>
  );
}

/**
 * The copy of a lifted row: its icon, title, and `detail` line on a small
 * card just above the pointer or finger. Hits pass through it and readers
 * skip it for the row itself.
 */
export function LiftedRow({
  ref,
  icon,
  title,
  detail = "",
}: {
  readonly ref: Ref<HTMLDivElement>;
  readonly icon: ReactNode;
  readonly title: string;
  readonly detail?: string | undefined;
}) {
  return createPortal(
    <div
      ref={ref}
      aria-hidden="true"
      data-lifted="true"
      className="pointer-events-none drag-card z-overlay select-none"
    >
      <div
        className="
          flex drag-card-face items-center gap-2 rounded-lg bg-popover p-2
          text-foreground cut-popover
        "
      >
        {icon}
        <div className="flex min-w-0 flex-col pr-1">
          <span
            className="
              truncate text-sm font-medium
              max-lg:text-lg
            "
          >
            {title}
          </span>
          {detail === "" ? null : (
            <span
              className="
                truncate text-xs text-muted-foreground
                max-lg:text-base
              "
            >
              {detail}
            </span>
          )}
        </div>
      </div>
    </div>,
    document.body,
  );
}

export type QuickEvent =
  | MouseEvent<HTMLElement>
  | KeyboardEvent<HTMLElement>
  | TouchEvent<HTMLElement>;

/** What a row's menu has, in the order of the one a finger opens if `touch`. */
export type RowActions = (touch: boolean) => readonly QuickAction[];

/**
 * One row of the list as a button: its icon, what it is called, and what it
 * is doing. Its accessible name starts with the `title`; `aside` follows,
 * shown dimmed, such as the bot of a chat with a title of its own. With
 * `details` a chat's row has a second line with its latest message, and on a
 * narrow screen the time of it. The unread count, how many background
 * commands run, the time, and the message are read as the row's description.
 *
 * Those commands go on while the bot rests, so their number stands before the
 * message, and gives way to it while the bot replies. The ring for them and for
 * a bot at work is on the avatar, and for them at the head of a folder that is
 * closed over them.
 *
 * A forked chat has an icon before its title, and is indented where it stands
 * `under` its source.
 *
 * An open folder is a card a step off the rail, and one in it a second step
 * (`nest-card-*`), so what follows it never reads as its content. Closed, it
 * is only its head, without a fill at rest, like a chat's row; opening it adds
 * its rows below and moves nothing else.
 *
 * A right click, the context-menu key, Shift+F10, a long press, or its "Actions
 * for" button opens its actions; a finger that moves on after the long press
 * drags the row instead. F2 renames it, and a chat's archive button archives it.
 * The two buttons cover the row's end on hover and focus, but for the icon of
 * what a chat waits for, and the badge and chevron of a folder. Where the list
 * fills a narrow screen beside a mouse, every row always shows its actions
 * button in room of its own, and no archive button: the actions archive too. On
 * touch the actions button shows only to a keyboard, and is there for a screen
 * reader. A folder's chats follow in a labelled group, only while expanded.
 */
export function TreeRow({
  rowKey,
  parentKey,
  title,
  aside,
  fork = false,
  under = false,
  state,
  icon,
  compact = false,
  expanded,
  holdsCurrent = false,
  current = false,
  selectedRef,
  description,
  details,
  tag,
  unread = 0,
  jobs = 0,
  busy,
  mark,
  source = false,
  lifted = false,
  drag,
  actions,
  groupLabel,
  onActivate,
  onQuick,
  onRename,
  onClose,
  children,
}: {
  readonly rowKey: RowKey;
  /** The folder the row lies in, if any. */
  readonly parentKey?: RowKey | undefined;
  /** Its first words, which also name its actions. */
  readonly title: string;
  /** What stands dimmed after them. */
  readonly aside?: string | undefined;
  /** Whether the chat is a copy of another one. */
  readonly fork?: boolean | undefined;
  /** Whether that one is the row above, or its family. */
  readonly under?: boolean | undefined;
  readonly state?: ChatState | undefined;
  /** An avatar, or the faces of a closed folder. */
  readonly icon: ReactNode;
  /** Whether a folder's head is as low as a one-line row. */
  readonly compact?: boolean | undefined;
  /** Absent for a row without children. */
  readonly expanded?: boolean | undefined;
  /** Whether it is closed over the open chat, whose fill it then takes. */
  readonly holdsCurrent?: boolean | undefined;
  readonly current?: boolean | undefined;
  readonly selectedRef?: Ref<HTMLButtonElement> | undefined;
  readonly description?: string | undefined;
  /** What the second line shows, and the time; absent for a one-line row. */
  readonly details?: Latest | undefined;
  /** A word about where it is, before its state. */
  readonly tag?: string | undefined;
  /** How many messages came unseen. */
  readonly unread?: number | undefined;
  /** How many background commands run in it, or in a closed folder. */
  readonly jobs?: number | undefined;
  readonly busy?: Busy | undefined;
  /** Where a dragged item would land on this row. */
  readonly mark?: Mark | undefined;
  /** Whether the row is being dragged or cut. */
  readonly source?: boolean | undefined;
  /** Whether a lifted copy leaves a faint row here. */
  readonly lifted?: boolean | undefined;
  readonly drag?: TreeDragProps | undefined;
  /** Absent for a row without any. */
  readonly actions?: RowActions | undefined;
  readonly groupLabel?: string | undefined;
  readonly onActivate: (mouseClick: boolean) => void;
  readonly onQuick: (event: QuickEvent, actions: RowActions) => void;
  readonly onRename?: (() => void) | undefined;
  /** Archives the chat; absent where it cannot be. */
  readonly onClose?: (() => void) | undefined;
  readonly children?: ReactNode;
}) {
  const descriptionId = useId();
  // Safari can send a plain mouse click after a tap. Keep the pointer
  // that started the press; keyboard and assistive clicks have detail 0.
  const mousePress = useRef(false);
  const today = useToday();
  const time =
    details === undefined ? null : chatTime(details.createdAtMs, today);
  const folder = expanded !== undefined;
  const depth = useContext(Depth);
  /** Open, a card, down to one in another; a third box would add nothing. */
  const nest = !folder || depth >= 2 ? undefined : expanded ? "card" : "closed";
  const childRows = nestedRows(depth + 1);
  const running = jobs > 0 ? t("jobs.running", { count: jobs }) : null;
  const described = [
    unread > 0 ? t("roster.unread", { count: unread }) : null,
    running,
    time,
    holdsCurrent ? t("roster.folder.holdsOpen") : null,
    description,
  ]
    .filter((part) => part !== null && part !== undefined)
    .join(". ");
  const tooltip = [title, aside, time]
    .filter((part) => part !== null && part !== undefined)
    .join(", ");
  const shown =
    state === undefined || state === "idle" || isWork(state) ? null : state;
  /** What the ring on the avatar stands for. */
  const doing = isWork(state) ? t(stateLabels[state]) : (running ?? undefined);
  const dropping = mark === "into";
  const status = (
    <>
      {tag === undefined ? null : (
        <span
          className="
            shrink-0 text-xs font-normal text-muted-foreground
            max-lg:text-base
          "
        >
          {tag}
        </span>
      )}
      {isWork(state) ? (
        <span className="sr-only">, {t(stateLabels[state])}</span>
      ) : null}
      {unread > 0 ? <UnreadBadge count={unread} /> : null}
      {shown !== null ? (
        <StateIcon state={shown} />
      ) : busy === undefined ? null : (
        <BusyDot busy={busy} />
      )}
      {folder && jobs > 0 ? <JobIcon state="running" /> : null}
    </>
  );
  return (
    <li
      data-folder={nest}
      className={cn(
        "relative roster-item flex flex-col",
        under && "nest-fork",
        nest === "card" && (depth === 0 ? "nest-card-1" : "nest-card-2"),
        // Outside a card's inset, the last child shares its bottom edge with
        // its parent. Only the outermost folder at that edge owns the gap.
        folder && depth > 2 && "last:*:data-drop-after:hidden",
      )}
    >
      {/* The row's fill sits on this line, so the tools laid over its end
          take the same fill and cover the title instead of pushing it. */}
      <div
        data-drop-line={drag?.["data-drop-key"] ?? ""}
        className={cn(
          `
            group relative flex min-w-0 items-center roster-line
            transition-colors duration-100 ease-standard
          `,
          current || holdsCurrent || dropping
            ? "bg-selected cut-selected"
            : cn(
                "hover:bg-muted hover:cut-muted",
                // A click that closes a folder leaves no fill behind.
                folder
                  ? "has-focus-visible:bg-muted has-focus-visible:cut-muted"
                  : "focus-within:bg-muted focus-within:cut-muted",
              ),
          dropping && "ring-2 ring-border ring-inset",
          lifted && "opacity-40",
        )}
      >
        <Button
          ref={current ? selectedRef : undefined}
          variant="ghost"
          size="sm"
          data-tree-row={rowKey}
          data-tree-parent={parentKey}
          data-drop={dropping ? "true" : undefined}
          data-source={source ? "true" : undefined}
          aria-expanded={expanded}
          aria-current={current ? "true" : undefined}
          aria-describedby={described === "" ? undefined : descriptionId}
          aria-haspopup={actions === undefined ? undefined : "menu"}
          data-drop-key={drag?.["data-drop-key"]}
          draggable={false}
          onDragStart={(event) => {
            event.preventDefault();
          }}
          onTouchStart={(event) => {
            // A row that can move opens its menu as part of the drag.
            if (drag?.onTouchStart !== undefined) drag.onTouchStart(event);
            else if (actions !== undefined) onQuick(event, actions);
          }}
          onPointerDown={(event) => {
            mousePress.current =
              event.pointerType === "mouse" && event.button === 0;
            drag?.onPointerDown?.(event);
          }}
          onPointerCancel={() => {
            mousePress.current = false;
          }}
          onClick={(event) => {
            const mouseClick = mousePress.current && event.detail > 0;
            mousePress.current = false;
            onActivate(mouseClick);
          }}
          onContextMenu={(event) => {
            mousePress.current = false;
            if (actions !== undefined) onQuick(event, actions);
          }}
          onKeyDown={(event) => {
            // Cut, paste, and reorder keys belong to the drag.
            drag?.onKeyDown(event);
            if (event.defaultPrevented) return;
            if (event.key === "F2" && onRename !== undefined) {
              event.preventDefault();
              onRename();
              return;
            }
            if (actions !== undefined) onQuick(event, actions);
          }}
          // The line above it fades the fill; the text swaps at once.
          className={cn(
            `
              min-w-0 flex-1 justify-start roster-row text-left text-sm
              font-normal text-foreground transition-none native-drag-none
              **:native-drag-none
              hover:bg-transparent
              active:bg-transparent
              max-lg:text-lg
            `,
            folder &&
              cn(
                `
                  roster-folder
                  max-lg:self-stretch
                `,
                !compact && "roster-folder-roomy",
              ),
            "font-medium",
            details !== undefined &&
              `
                py-2
                max-lg:py-3
              `,
            // Dimmed by a muted color, not opacity, to keep its contrast.
            source && "text-muted-foreground",
          )}
        >
          {folder ? (
            <FolderHead
              title={title}
              faces={icon}
              open={expanded}
              status={status}
            />
          ) : details === undefined ? (
            <>
              <span title={doing} className="flex shrink-0">
                {icon}
              </span>
              <RowName
                title={title}
                tooltip={tooltip}
                aside={aside}
                fork={fork}
              />
              {status}
            </>
          ) : (
            <>
              <span
                title={doing}
                className="
                  shrink-0
                  max-lg:mx-2 max-lg:scale-150
                "
              >
                {icon}
              </span>
              <span
                className="
                  flex min-w-0 flex-1 flex-col
                  max-lg:gap-1
                "
              >
                <span
                  className="
                    flex items-baseline
                    max-lg:h-6 max-lg:gap-2
                    lg:roster-name
                  "
                >
                  <RowName
                    title={title}
                    tooltip={tooltip}
                    aside={aside}
                    fork={fork}
                    strong
                  />
                  {time === null ? null : (
                    <time
                      aria-hidden="true"
                      dateTime={new Date(details.createdAtMs).toISOString()}
                      className="
                        ml-auto shrink-0 text-xs font-normal
                        text-muted-foreground
                        lg:hidden
                      "
                    >
                      {time}
                    </time>
                  )}
                </span>
                <span
                  className="
                    flex h-4 items-center gap-2
                    max-lg:h-5
                  "
                >
                  <span
                    aria-hidden="true"
                    className="
                      min-w-0 flex-1 truncate text-xs font-normal
                      text-muted-foreground
                      max-lg:text-base
                    "
                  >
                    {running === null || isWork(state) ? null : (
                      <>
                        <span className="font-medium text-working">
                          {running}
                        </span>
                        {" · "}
                      </>
                    )}
                    {details.preview ?? t("roster.noMessages")}
                  </span>
                  {status}
                </span>
              </span>
            </>
          )}
        </Button>
        {/* With a state shown, a chat's tools stop short of its icon, which
            keeps its place and its hover title. A folder's are seen through
            at rest, not gone, or the button would drop the focus as it moves
            there from the row. */}
        <div
          className={cn(
            folder
              ? `
                flex items-center
                pointer-coarse:not-has-focus-visible:sr-only
                lg:pointer-fine:pointer-events-none lg:pointer-fine:absolute
                lg:pointer-fine:inset-y-0 lg:pointer-fine:right-0
                lg:pointer-fine:roster-folder-tools
                lg:pointer-fine:not-group-hover:not-group-has-focus-visible:opacity-0
              `
              : `
                absolute inset-y-0 right-1 hidden items-center bg-inherit
                group-focus-within:flex
                group-hover:flex
                motion-safe:animate-fade-in
                pointer-coarse:flex
                pointer-coarse:not-has-focus-visible:sr-only
                max-lg:pointer-fine:static max-lg:pointer-fine:flex
                max-lg:pointer-fine:animate-none
                max-lg:pointer-fine:bg-transparent
                lg:pointer-fine:row-fade
              `,
            !folder && (shown !== null || busy !== undefined) && "right-8",
          )}
        >
          {actions === undefined ? null : (
            <Button
              variant="ghost"
              size="icon"
              aria-label={t("roster.actionsFor", { title })}
              aria-haspopup="menu"
              onTouchStart={(event) => {
                onQuick(event, actions);
              }}
              onClick={(event) => {
                onQuick(event, actions);
              }}
              className={cn(
                "hover:bg-secondary",
                folder &&
                  `
                    lg:pointer-fine:pointer-events-auto
                    lg:pointer-fine:short-control lg:pointer-fine:w-6
                  `,
              )}
            >
              <Ellipsis aria-hidden="true" className="size-4" />
            </Button>
          )}
          {/* As wide as the end of the head below, however long its number,
              so the button stands right before it. */}
          {folder ? (
            <span
              aria-hidden="true"
              className="
                invisible flex
                max-lg:hidden
                pointer-coarse:hidden
              "
            >
              <FolderEnd open={expanded} status={status} />
            </span>
          ) : null}
          {onClose === undefined ? null : (
            <Button
              variant="ghost"
              size="icon"
              aria-label={t("roster.archiveOf", { title })}
              title={t("roster.archive")}
              onClick={onClose}
              className="
                hover:bg-secondary
                max-lg:hidden
                pointer-coarse:hidden
              "
            >
              <Archive aria-hidden="true" className="size-4" />
            </Button>
          )}
        </div>
      </div>
      {described === "" ? null : (
        <span id={descriptionId} hidden>
          {described}
        </span>
      )}
      {expanded === true ? (
        // The group wraps a real list, so its rows stay list items.
        <div
          role="group"
          aria-label={groupLabel}
          className={cn("flex", childRows, nest === "card" && "px-1 pb-1")}
        >
          <Depth value={depth + 1}>
            <ul className="flex min-w-0 flex-1 flex-col">{children}</ul>
          </Depth>
        </div>
      ) : null}
      {folder && drag !== undefined ? (
        <span
          aria-hidden="true"
          data-drop-after={rowKey}
          className="pointer-events-none absolute inset-x-0 roster-gap"
        />
      ) : null}
      {/* Where a dragged item lands: above the row, or below it and
          everything under it. Last, so it paints over the rows. */}
      {mark === undefined || mark === "into" ? null : (
        <span
          aria-hidden="true"
          data-edge={mark}
          className="
            pointer-events-none absolute roster-insertion right-0 h-0.5
            rounded-full bg-ring
          "
        />
      )}
    </li>
  );
}
