import type { ReactNode, Ref } from "react";

import { cn } from "../../ui";
import { Arrival } from "./Arrival";
import { Lane } from "./Lane";

/**
 * One message of a log, in every kind of chat, with all that belongs to it:
 * the user's own (`mine`) at the right, anyone else's, a person's or a
 * bot's, at the left past the column of avatars. Its `children`, one below
 * the other, are its Sender, bubbles, and state.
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
  readonly children: ReactNode;
}) {
  const space = cn(
    start && (prompted ? "mt-1" : "mt-4"),
    start && !prompted && "sm:max-lg:mt-6",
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
        arriving={arriving}
        effect={effect}
        className={cn(
          "flex flex-col gap-1",
          mine ? "items-end" : "min-w-0 flex-1 items-start",
        )}
      >
        {children}
      </Arrival>
    </>
  );
  return label === undefined ? (
    <li ref={ref} className={cn(sides, space)}>
      {content}
    </li>
  ) : (
    <li ref={ref} className={cn(space)}>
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
    </li>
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
