import {
  useContext,
  useRef,
  useState,
  type FocusEvent,
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
  type Ref,
} from "react";

import { cn } from "../../ui";
import { Arrival } from "./Arrival";
import { Lane } from "./Lane";
import { DimContext, LogItem } from "./LogItem";
import { MessageFoot, type MessageBar } from "./MessageFoot";
import { useSwipeReply } from "./useSwipeReply";

/** What the keyboard is on, not what the page focused by itself. */
const KEYBOARD = ":focus-visible:not([data-quiet-focus])";

/**
 * Whether the pointer is on what `column` holds, or in a gap between that,
 * and not in the empty room beside it.
 */
function isOn(
  column: HTMLElement | null,
  { target, clientX: x }: PointerEvent,
): boolean {
  // React also passes on what happens in a dialog opened from the message.
  if (!(target instanceof Node) || column?.contains(target) !== true) {
    return false;
  }
  return (
    target !== column ||
    Array.from(column.children).some((child) => {
      const { left, right } = child.getBoundingClientRect();
      return left <= x && x <= right;
    })
  );
}

/**
 * One message of a log, in every kind of chat, with all that belongs to it:
 * the user's own (`mine`) at the right, anyone else's, a person's or a
 * bot's, at the left past the column of avatars. Its `children`, one below
 * the other, are its Sender and bubbles, with its `state` on the line below
 * (see MessageFoot). While a mouse or a pen is on those, or the keyboard on
 * it, and while the menu of its bar is open, it has the bar that `barOf`
 * makes; only this row renders for that.
 */
export function MessageRow({
  ref,
  mine,
  start,
  prompted = false,
  named = false,
  avatar,
  arriving = false,
  effect,
  label,
  sought = false,
  state = null,
  note,
  reactions,
  barOf,
  onSwipe,
  children,
}: {
  readonly ref?: Ref<HTMLLIElement> | undefined;
  readonly mine: boolean;
  /** Opens a group of consecutive messages of one author. */
  readonly start: boolean;
  /** Answers the note right above it, so it sits close to it. */
  readonly prompted?: boolean;
  /** Several may speak here, so the avatars also show on a wide screen. */
  readonly named?: boolean;
  /** Whose it is; only the first of a group shows it. */
  readonly avatar?: ReactNode;
  readonly arriving?: boolean;
  readonly effect: "rise" | "send" | "fade";
  /** Makes it an article of this name, for where it holds more than words. */
  readonly label?: string;
  /** The message a link asked for: the article takes the focus. */
  readonly sought?: boolean;
  /** Its time, or what became of sending it; null for none. */
  readonly state?: ReactNode;
  /** More about that, on a line of its own. */
  readonly note?: ReactNode;
  /** Its ReactionChips, right below its bubbles. */
  readonly reactions?: ReactNode;
  /** Called only while the pointer or the keyboard is on the message. */
  readonly barOf?: (() => MessageBar) | undefined;
  /** Answers it as a finger pulls it to the left. */
  readonly onSwipe?: (() => void) | undefined;
  readonly children: ReactNode;
}) {
  const [hovered, setHovered] = useState(false);
  /** The keyboard is on it. */
  const [focused, setFocused] = useState(false);
  const [menu, setMenu] = useState(false);
  // Not on one that is about to go.
  const dim = useContext(DimContext);
  const pointed =
    barOf !== undefined && dim !== "gone" && (hovered || focused || menu);
  const body = useRef<HTMLDivElement>(null);
  const sign = useSwipeReply(body, onSwipe);
  const onPoint = (event: PointerEvent) => {
    // A finger has the menu instead.
    if (event.pointerType !== "touch") setHovered(isOn(body.current, event));
  };
  const pointing =
    barOf === undefined
      ? undefined
      : {
          // Both: the page can also move under a pointer that rests.
          onPointerOver: onPoint,
          onPointerMove: onPoint,
          onPointerLeave: () => {
            setHovered(false);
          },
          onFocus: (event: FocusEvent) => {
            if (event.target.matches(KEYBOARD)) setFocused(true);
          },
          // One that a notification led to has it from the first key on.
          onKeyDown: (event: KeyboardEvent) => {
            if (
              event.target instanceof Element &&
              event.target.matches(KEYBOARD)
            )
              setFocused(true);
          },
          onBlur: (event: FocusEvent) => {
            if (!event.currentTarget.contains(event.relatedTarget)) {
              setFocused(false);
            }
          },
        };
  const space = cn(
    start && (prompted ? "mt-1" : "mt-4"),
    start && !prompted && "sm:max-lg:mt-6",
    // Its bar lies over the messages below.
    pointed && "relative z-sticky",
    // A finger that pulls sideways is no scroll of the page.
    onSwipe !== undefined && "touch-pan-y touch-pinch-zoom",
  );
  const sides = mine
    ? `
      pl-8
      sm:pl-24
    `
    : `
      flex gap-2 pr-8
      sm:gap-3 sm:pr-24
      lg:gap-2 lg:pr-10
    `;
  const content = (
    <>
      {mine ? null : (
        // Centered on a one-line bubble.
        <Lane
          named={named}
          arriving={arriving}
          className="
            pt-1
            lg:pt-0
          "
        >
          {start ? avatar : null}
        </Lane>
      )}
      <Arrival
        ref={body}
        arriving={arriving}
        effect={effect}
        className={cn(
          "relative flex flex-col gap-1",
          mine ? "items-end" : "min-w-0 flex-1 items-start",
        )}
      >
        {children}
        {reactions}
        <MessageFoot
          mine={mine}
          state={state}
          bar={pointed ? barOf() : null}
          onMenu={setMenu}
        />
        {note}
      </Arrival>
      {sign}
    </>
  );
  return label === undefined ? (
    <LogItem
      ref={ref}
      data-mine={mine || undefined}
      {...pointing}
      className={cn(sides, space)}
    >
      {content}
    </LogItem>
  ) : (
    <LogItem
      ref={ref}
      data-mine={mine || undefined}
      {...pointing}
      className={cn(space)}
    >
      <article
        aria-label={label}
        tabIndex={sought ? -1 : undefined}
        className={cn(
          `
            focus-visible:rounded-lg focus-visible:outline-2
            focus-visible:outline-ring
          `,
          sides,
        )}
      >
        {content}
      </article>
    </LogItem>
  );
}

/**
 * Who a message is from, or to, over the first of a group. Not `shown` where
 * that goes without saying, it is for assistive technology only.
 */
export function Sender({
  mine,
  shown = true,
  children,
}: {
  readonly mine: boolean;
  readonly shown?: boolean;
  readonly children: ReactNode;
}) {
  return (
    <span
      className={cn(
        shown
          ? "max-w-full text-xs wrap-anywhere text-muted-foreground"
          : "sr-only",
        shown &&
          (mine
            ? `
              px-3
              lg:px-4
            `
            : "px-1"),
      )}
    >
      {children}
    </span>
  );
}
