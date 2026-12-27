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
 * The copy of a row that a finger holds up: its icon, title, and `detail`
 * line on a small card that follows the finger from just above it. Only a
 * picture: touches pass through it, and readers skip it for the row itself.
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
          text-foreground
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
 * One row of the list as a button: its icon, title, and what it is doing.
 * Its accessible name starts with the title; the owner follows, shown
 * dimmed. With `details` a chat's row has two lines instead: the title and
 * the time of its latest message, then that message and what the chat is
 * doing; the owner is left to the name and the title's tooltip. The unread
 * count, the time, and the message are read as the row's description.
 *
 * A right click, the context-menu key, Shift+F10, or its "Actions for"
 * button opens its actions, that button also on a long press, while one on
 * the row drags it; F2 renames it, and a chat's archive button
 * archives it. The two buttons cover the row's end on hover and focus, of
 * two lines only the first. On touch, and where the list fills a narrow
 * screen, every row always shows its actions button in room of its own, and
 * no archive button: the actions archive too. A folder's chats follow in a
 * labelled group, only while expanded.
 */
export function TreeRow({
  rowKey,
  parentKey,
  title,
  owner,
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
  readonly title: string;
  /** Who the chat talks to. */
  readonly owner?: string | undefined;
  readonly state?: ChatState | undefined;
  readonly icon: ReactNode;
  /** Absent for a row without children. */
  readonly expanded?: boolean | undefined;
  readonly current?: boolean | undefined;
  readonly selectedRef?: Ref<HTMLButtonElement> | undefined;
  readonly description?: string | undefined;
  /** What the second line and the time show; absent for a one-line row. */
  readonly details?: ChatSummary | undefined;
  /** How many messages came unseen. */
  readonly unread?: number | undefined;
  readonly busy?: Busy | undefined;
  /** Where a dragged item would land on this row. */
  readonly mark?: Mark | undefined;
  /** Whether the row is being dragged or cut. */
  readonly source?: boolean | undefined;
  /** Whether a finger holds the row up, which leaves a faint one here. */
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
  const described = [
    unread > 0 ? `${String(unread)} unread` : null,
    time,
    description,
  ]
    .filter((part) => part !== null && part !== undefined)
    .join(". ");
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
      className={cn(
        "relative flex flex-col",
        folder &&
          `
            mb-2
            last:mb-0
          `,
        // The last child shares its bottom edge with its parent. Only the
        // outermost folder at that edge owns the gap, even at the list end.
        folder && parentKey !== undefined && "last:*:data-drop-after:hidden",
      )}
    >
      {/* The row's fill sits on this line, so the tools laid over its end
          take the same fill and cover the title instead of pushing it. */}
      <div
        data-drop-line={drag?.["data-drop-key"] ?? ""}
        onDragEnter={drag?.onDragEnter}
        onDragOver={drag?.onDragOver}
        onDragLeave={drag?.onDragLeave}
        onDrop={drag?.onDrop}
        className={cn(
          `
            group relative flex min-w-0 items-center rounded-md
            transition-colors duration-100 ease-standard
            focus-within:bg-muted
            hover:bg-muted
            max-lg:rounded-xl
          `,
          // During a drag the full line, including tools and side gutters,
          // takes drops. Its children and nested rows keep their own layout.
          drag !== undefined &&
            `
              group-data-dragging/roster:after:absolute
              group-data-dragging/roster:after:-inset-x-2
              group-data-dragging/roster:after:inset-y-0
            `,
          !current &&
            !dropping &&
            folder &&
            `
              bg-muted/40
              focus-within:bg-muted/60
              hover:bg-muted/60
            `,
          (current || dropping) &&
            `
              bg-selected
              focus-within:bg-selected
              hover:bg-selected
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
          draggable={drag?.draggable}
          onDragStart={drag?.onDragStart}
          onDragEnd={drag?.onDragEnd}
          onTouchStart={drag?.onTouchStart}
          onPointerDown={(event) => {
            mousePress.current =
              event.pointerType === "mouse" && event.button === 0;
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
              min-w-0 flex-1 justify-start gap-2 px-2 text-left text-sm
              font-normal text-foreground transition-none
              hover:bg-transparent
              active:bg-transparent
              data-held:native-drag-none
              max-lg:text-lg
            `,
            folder
              ? `
                font-semibold
                max-lg:pr-2
                lg:pr-10
                pointer-coarse:pr-2
              `
              : (current || unread > 0 || details !== undefined) &&
                  "font-medium",
            // Actions shown beside it for good bring their own room.
            details !== undefined &&
              `
                py-2
                max-lg:gap-3 max-lg:rounded-xl max-lg:py-3 max-lg:pr-0
                max-lg:font-semibold
                pointer-coarse:pr-0
              `,
            // Dimmed by a muted color, not opacity, to keep its contrast.
            source && "text-muted-foreground",
          )}
        >
          {folder ? (
            <ChevronRight
              aria-hidden="true"
              className={cn(
                `
                  size-4 shrink-0 transition-transform duration-150
                  motion-reduce:transition-none
                `,
                expanded && "rotate-90",
              )}
            />
          ) : null}
          {details === undefined ? (
            <>
              {icon}
              <span className="flex min-w-0 flex-1 items-baseline gap-2">
                {/* The title wins the room: the owner gives way first. */}
                <span title={title} className="max-w-full shrink-0 truncate">
                  {title}
                </span>
                {owner === undefined ? null : (
                  <span
                    className="
                      min-w-0 flex-1 truncate text-xs text-muted-foreground
                      max-lg:text-base
                    "
                  >
                    <span className="sr-only">, </span>
                    {owner}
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
                  max-lg:mx-1 max-lg:scale-125
                "
              >
                {icon}
              </span>
              <span className="flex min-w-0 flex-1 flex-col gap-1">
                {/* One line tall: where the title would get less than 4rem,
                  the time wraps out of sight and leaves it the line. */}
                <span
                  className="
                    flex h-5 flex-wrap items-baseline gap-x-2 overflow-hidden
                    max-lg:h-6
                  "
                >
                  <span
                    title={owner === undefined ? title : `${title}, ${owner}`}
                    className="min-w-16 flex-1 truncate"
                  >
                    {title}
                  </span>
                  {time === null ? null : (
                    <time
                      aria-hidden="true"
                      dateTime={new Date(details.createdAtMs).toISOString()}
                      className="
                        shrink-0 text-xs font-normal text-muted-foreground
                      "
                    >
                      {time}
                    </time>
                  )}
                </span>
                {owner === undefined ? null : (
                  <span className="sr-only">, {owner}</span>
                )}
                <span className="flex h-5 items-center gap-2">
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
        {/* On one line with a state shown, the tools stop short of its icon,
            which keeps its place and its hover title. On two lines they
            cover the first alone, as tall as it and the padding above. */}
        <div
          className={cn(
            `
              absolute hidden items-center bg-inherit
              group-focus-within:flex
              group-hover:flex
              motion-safe:animate-fade-in
              max-lg:static max-lg:flex max-lg:animate-none
              max-lg:bg-transparent
              pointer-coarse:static pointer-coarse:flex
              pointer-coarse:animate-none pointer-coarse:bg-transparent
            `,
            details !== undefined
              ? "top-0 right-0 rounded-tr-md"
              : shown === null && busy === undefined
                ? "inset-y-0 right-0 rounded-r-md"
                : "inset-y-0 right-6",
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
            className="
              rounded-md
              hover:bg-secondary
            "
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
                rounded-md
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
        <div role="group" aria-label={groupLabel} className="relative pl-3">
          <span
            aria-hidden="true"
            className="
              pointer-events-none absolute inset-y-0 left-2 border-l
              border-border/50
            "
          />
          <ul className="flex flex-col">{children}</ul>
        </div>
      ) : null}
      {folder && drag !== undefined ? (
        <span
          aria-hidden="true"
          data-drop-after={rowKey}
          className="
            pointer-events-none absolute -inset-x-2 -bottom-2 h-2
            group-data-dragging/roster:pointer-events-auto
          "
          onDragEnter={drag.onDragEnter}
          onDragOver={drag.onDragOver}
          onDragLeave={drag.onDragLeave}
          onDrop={drag.onDrop}
        />
      ) : null}
      {/* Where a dragged item lands: above the row, or below it and
          everything under it. Last, so it paints over the rows. */}
      {mark === undefined || mark === "into" ? null : (
        <span
          aria-hidden="true"
          data-edge={mark}
          className={cn(
            `pointer-events-none absolute inset-x-0 h-0.5 rounded-full bg-ring`,
            mark === "before" ? "top-0" : "bottom-0",
          )}
        />
      )}
    </li>
  );
}
