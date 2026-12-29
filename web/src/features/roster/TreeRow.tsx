import {
  Archive,
  ChevronRight,
  CircleAlert,
  CircleCheck,
  Cog,
  Ellipsis,
  LoaderCircle,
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

import { Badge, Button, cn, type QuickAction } from "../../ui";
import { chatTime, useToday } from "./chatTime";
import type { Busy, ChatState, RowKey } from "./explorer";
import { Depth, nestedRows } from "./nesting";
import type { ChatSummary } from "./summary";
import type { Mark, TreeDragProps } from "./useTreeDrag";

/** A state a chat row shows; idle shows nothing. */
type ShownState = Exclude<ChatState, "idle">;

/** Every non-idle state's label: in the row's name and its icon's title. */
const stateLabels: Readonly<Record<ShownState, string>> = {
  thinking: "Replying",
  working: "Running",
  asking: "Needs your answer",
  waiting: "Needs approval",
  blocked: "Failed",
  done: "Done",
};

/**
 * The icon's color; its shape keeps the state off color alone. A bot at
 * work turns its icon, held still with reduced motion.
 */
const stateIcons: Readonly<
  Record<ShownState, { readonly Icon: LucideIcon; readonly className: string }>
> = {
  thinking: {
    Icon: LoaderCircle,
    className: "sign-in-spinner text-thinking",
  },
  working: { Icon: Cog, className: "sign-in-spinner text-working" },
  asking: { Icon: MessageCircleQuestionMark, className: "text-waiting" },
  waiting: { Icon: ShieldAlert, className: "text-waiting" },
  blocked: { Icon: CircleAlert, className: "text-blocked" },
  done: { Icon: CircleCheck, className: "text-done" },
};

/** A chat's live state at the end of its row, named for hover and readers. */
function StateIcon({ state }: { readonly state: ShownState }) {
  const { Icon, className } = stateIcons[state];
  return (
    <span title={stateLabels[state]} className="flex shrink-0">
      <span className="sr-only">, {stateLabels[state]}</span>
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
      <span className="sr-only">, {stateLabels[busy]}</span>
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

/**
 * One row of the list as a button: its icon, what it is called, and what it
 * is doing. Its accessible name starts with the `heading`, a bot's name in a
 * direct chat; `aside` follows, shown dimmed. With `details` a chat's row has
 * a second line with its latest message, and on a narrow screen the time of
 * it. The unread count, the time, and the message are read as the row's
 * description.
 *
 * Chats and folders outside any folder stand in one tight list. An open
 * folder is a card a step off the rail, and one in it a second step
 * (`nest-card-*`), so what follows it never reads as its content.
 *
 * A right click, the context-menu key, Shift+F10, or its "Actions for"
 * button opens its actions, that button also on a long press, while one on
 * the row drags it; F2 renames it, and a chat's archive button
 * archives it. The two buttons cover the row's end on hover and focus, but
 * for the icon of what a chat is doing. On touch, and where the list fills a
 * narrow screen, every row always shows its actions button in room of its
 * own, and no archive button: the actions archive too. A folder's chats
 * follow in a labelled group, only while expanded.
 */
export function TreeRow({
  rowKey,
  parentKey,
  title,
  heading = title,
  aside,
  state,
  icon,
  expanded,
  current = false,
  selectedRef,
  description,
  details,
  unread = 0,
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
  /** What names it alone, for its actions. */
  readonly title: string;
  /** Its first words, by default the title. */
  readonly heading?: string | undefined;
  /** What stands dimmed after them. */
  readonly aside?: string | undefined;
  readonly state?: ChatState | undefined;
  readonly icon: ReactNode;
  /** Absent for a row without children. */
  readonly expanded?: boolean | undefined;
  readonly current?: boolean | undefined;
  readonly selectedRef?: Ref<HTMLButtonElement> | undefined;
  readonly description?: string | undefined;
  /** What the second line shows, and the time; absent for a one-line row. */
  readonly details?: ChatSummary | undefined;
  /** How many messages came unseen. */
  readonly unread?: number | undefined;
  readonly busy?: Busy | undefined;
  /** Where a dragged item would land on this row. */
  readonly mark?: Mark | undefined;
  /** Whether the row is being dragged or cut. */
  readonly source?: boolean | undefined;
  /** Whether a lifted copy leaves a faint row here. */
  readonly lifted?: boolean | undefined;
  readonly drag?: TreeDragProps | undefined;
  readonly actions: () => readonly QuickAction[];
  readonly groupLabel?: string | undefined;
  readonly onActivate: (mouseClick: boolean) => void;
  readonly onQuick: (
    event: QuickEvent,
    actions: () => readonly QuickAction[],
  ) => void;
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
  /** A folder at the top is a quiet label, not a row with an icon. */
  const section = folder && depth === 0;
  /** An open folder, down to one in another; a third box would add nothing. */
  const card = expanded === true && depth < 2;
  const childRows = nestedRows(depth + 1);
  const described = [
    unread > 0 ? `${String(unread)} unread` : null,
    time,
    description,
  ]
    .filter((part) => part !== null && part !== undefined)
    .join(". ");
  const tooltip = [heading, aside, time]
    .filter((part) => part !== null && part !== undefined)
    .join(", ");
  const shown = state === undefined || state === "idle" ? null : state;
  const dropping = mark === "into";
  const status = (
    <>
      {unread > 0 ? <UnreadBadge count={unread} /> : null}
      {shown !== null ? (
        <StateIcon state={shown} />
      ) : busy === undefined ? null : (
        <BusyDot busy={busy} />
      )}
    </>
  );
  return (
    <li
      data-folder={
        !folder ? undefined : !expanded ? "shut" : card ? "card" : "open"
      }
      className={cn(
        "relative roster-item flex flex-col",
        card && (depth === 0 ? "nest-card-1" : "nest-card-2"),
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
          current || dropping
            ? "bg-selected cut-selected"
            : section
              ? null
              : folder
                ? "hover:bg-muted/70"
                : `
                  focus-within:bg-muted focus-within:cut-muted
                  hover:bg-muted hover:cut-muted
                `,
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
          aria-haspopup="menu"
          data-drop-key={drag?.["data-drop-key"]}
          draggable={false}
          onDragStart={(event) => {
            event.preventDefault();
          }}
          onTouchStart={drag?.onTouchStart}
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
            onQuick(event, actions);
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
            onQuick(event, actions);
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
              `
                roster-folder font-medium text-muted-foreground
                hover:text-foreground
                max-lg:self-stretch max-lg:py-3
              `,
            section && "text-xs",
            !folder && "font-medium",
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
            <>
              {section ? null : icon}
              <span title={title} className="min-w-0 truncate">
                {title}
              </span>
              {/* An open card already says so. */}
              {expanded && !section ? null : (
                <ChevronRight
                  aria-hidden="true"
                  className={cn(
                    `
                      size-4 shrink-0 roster-chevron duration-150
                      motion-reduce:transition-none
                    `,
                    !section && "-ml-1",
                    expanded &&
                      `
                        rotate-90
                        lg:pointer-fine:opacity-0
                        lg:pointer-fine:group-hover:opacity-100
                        lg:pointer-fine:group-has-focus-visible:opacity-100
                      `,
                  )}
                />
              )}
              {/* Seen through, not gone, or the name would change with it. */}
              {unread === 0 && busy === undefined ? null : (
                <span
                  className="
                    ml-auto flex shrink-0 items-center gap-2 pl-2
                    lg:pointer-fine:group-hover:opacity-0
                    lg:pointer-fine:group-has-focus-visible:opacity-0
                  "
                >
                  {status}
                </span>
              )}
            </>
          ) : details === undefined ? (
            <>
              {icon}
              <span className="flex min-w-0 flex-1 items-baseline gap-2">
                {/* The heading wins the room: the aside gives way first. */}
                <span title={tooltip} className="max-w-full shrink-0 truncate">
                  {heading}
                </span>
                {aside === undefined ? null : (
                  <span
                    className="
                      min-w-0 flex-1 truncate text-xs font-normal
                      text-muted-foreground
                      max-lg:text-base
                    "
                  >
                    <span className="sr-only">, </span>
                    {aside}
                  </span>
                )}
              </span>
              {status}
            </>
          ) : (
            <>
              <span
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
                  <span
                    title={tooltip}
                    className="min-w-0 truncate font-semibold"
                  >
                    {heading}
                  </span>
                  {aside === undefined ? null : (
                    <span
                      className="
                        min-w-0 flex-1 truncate text-xs font-normal
                        text-muted-foreground
                        max-lg:text-base
                      "
                    >
                      <span className="sr-only">, </span>
                      {aside}
                    </span>
                  )}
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
                    {details.preview ?? "No messages yet"}
                  </span>
                  {status}
                </span>
              </span>
            </>
          )}
        </Button>
        {/* With a state shown, a chat's tools stop short of its icon, which
            keeps its place and its hover title. */}
        <div
          className={cn(
            `
              absolute inset-y-0 right-1 hidden items-center
              group-hover:flex
              motion-safe:animate-fade-in
              max-lg:static max-lg:flex max-lg:animate-none
              max-lg:bg-transparent
              pointer-coarse:static pointer-coarse:flex
              pointer-coarse:animate-none pointer-coarse:bg-transparent
            `,
            folder
              ? "group-has-focus-visible:flex"
              : `
                bg-inherit
                group-focus-within:flex
                lg:pointer-fine:row-fade
              `,
            !folder && (shown !== null || busy !== undefined) && "right-8",
          )}
        >
          <Button
            variant="ghost"
            size="icon"
            aria-label={`Actions for ${title}`}
            aria-haspopup="menu"
            onTouchStart={(event) => {
              onQuick(event, actions);
            }}
            onClick={(event) => {
              onQuick(event, actions);
            }}
            className={cn(
              "hover:bg-secondary",
              folder && "lg:pointer-fine:short-control",
            )}
          >
            <Ellipsis aria-hidden="true" className="size-4" />
          </Button>
          {onClose === undefined ? null : (
            <Button
              variant="ghost"
              size="icon"
              aria-label={`Archive ${title}`}
              title="Archive"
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
          className={cn("flex", childRows, card && "px-1 pb-1")}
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
          className={cn(
            `
              pointer-events-none absolute right-0 roster-insertion h-0.5
              rounded-full bg-ring
            `,
            mark === "before" ? "top-0" : "bottom-0",
          )}
        />
      )}
    </li>
  );
}
