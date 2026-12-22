import {
  Archive,
  CircleAlert,
  CircleCheck,
  Cog,
  Ellipsis,
  LoaderCircle,
  ShieldAlert,
  type LucideIcon,
} from "lucide-react";
import {
  useId,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
  type Ref,
} from "react";

import { Button, cn, type QuickAction } from "../../ui";
import type { Busy, ChatState, RowKey } from "./explorer";
import type { Mark, TreeDragProps } from "./useTreeDrag";

/** A state a chat row shows; idle shows nothing. */
type ShownState = Exclude<ChatState, "idle">;

/** Every non-idle state's label: in the row's name and its icon's title. */
const stateLabels: Readonly<Record<ShownState, string>> = {
  thinking: "Replying",
  working: "Running",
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

export type QuickEvent = MouseEvent<HTMLElement> | KeyboardEvent<HTMLElement>;

/**
 * One row of the list as a button: its icon, title, and what it is doing.
 * Its accessible name starts with the title; the owner follows, shown
 * dimmed. A right click, the context-menu key, Shift+F10, or its "Actions
 * for" button opens its actions; F2 renames it, and a chat's archive button
 * archives it. The two buttons cover the row's end on hover and focus. On
 * touch they take their own room: the actions on every row, the archive
 * button on the open chat's alone, so titles stay readable and a tap
 * archives no other chat. A folder's chats follow in a labelled group, only
 * while expanded.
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
  busy,
  mark,
  source = false,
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
  readonly busy?: Busy | undefined;
  /** Where a dragged item would land on this row. */
  readonly mark?: Mark | undefined;
  /** Whether the row is being dragged or cut. */
  readonly source?: boolean | undefined;
  readonly drag?: TreeDragProps | undefined;
  readonly actions: () => readonly QuickAction[];
  readonly groupLabel?: string | undefined;
  readonly onActivate: () => void;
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
  const shown = state === undefined || state === "idle" ? null : state;
  const dropping = mark === "into";
  return (
    <li className="relative flex flex-col">
      {/* The row's fill sits on this line, so the tools laid over its end
          take the same fill and cover the title instead of pushing it. */}
      <div
        className={cn(
          `
            group relative flex min-w-0 items-center rounded-md
            focus-within:bg-muted
            hover:bg-muted
          `,
          (current || dropping) &&
            `
              bg-selected
              focus-within:bg-selected
              hover:bg-selected
            `,
          dropping && "ring-2 ring-border ring-inset",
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
          aria-describedby={
            description === undefined ? undefined : descriptionId
          }
          aria-haspopup="menu"
          {...drag}
          onClick={onActivate}
          onContextMenu={(event) => {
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
          // No fade: the fill and the text swap together.
          className={cn(
            `
              min-w-0 flex-1 justify-start gap-2 px-2 text-left text-sm
              font-normal text-foreground transition-none
              hover:bg-transparent
              active:bg-transparent
            `,
            current && "font-medium",
            // Dimmed by a muted color, not opacity, to keep its contrast.
            source && "text-muted-foreground",
          )}
        >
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
                "
              >
                <span className="sr-only">, </span>
                {owner}
              </span>
            )}
          </span>
          {shown !== null ? (
            <StateIcon state={shown} />
          ) : busy === undefined ? null : (
            <BusyDot busy={busy} />
          )}
        </Button>
        {/* With a state shown, the tools stop short of its icon, which
            keeps its place and its hover title. */}
        <div
          className={cn(
            `
              absolute inset-y-0 hidden items-center bg-inherit
              group-focus-within:flex
              group-hover:flex
              pointer-coarse:static pointer-coarse:flex
              pointer-coarse:bg-transparent
            `,
            shown === null && busy === undefined
              ? "right-0 rounded-r-md"
              : "right-6",
          )}
        >
          <Button
            variant="ghost"
            size="icon"
            aria-label={`Actions for ${title}`}
            aria-haspopup="menu"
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
              className={cn(
                `
                  rounded-md
                  hover:bg-secondary
                `,
                !current && "pointer-coarse:hidden",
              )}
            >
              <Archive aria-hidden="true" className="size-4" />
            </Button>
          )}
        </div>
      </div>
      {description === undefined ? null : (
        <span id={descriptionId} hidden>
          {description}
        </span>
      )}
      {expanded === true ? (
        // The group wraps a real list, so its rows stay list items.
        <div role="group" aria-label={groupLabel} className="pl-4">
          <ul className="flex flex-col">{children}</ul>
        </div>
      ) : null}
      {/* Where a dragged item lands: above the row, or below it and
          everything under it. Last, so it paints over the rows. */}
      {mark === undefined || mark === "into" ? null : (
        <span
          aria-hidden="true"
          data-edge={mark}
          className={cn(
            `pointer-events-none absolute inset-x-2 h-0.5 rounded-full bg-ring`,
            mark === "before" ? "top-0" : "bottom-0",
          )}
        />
      )}
    </li>
  );
}
