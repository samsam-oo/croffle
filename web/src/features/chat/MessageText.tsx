import {
  useMemo,
  useState,
  type KeyboardEvent,
  type MouseEvent,
  type TouchEvent,
} from "react";

import { cn } from "../../ui";
import { Kept } from "./kept";
import { Markdown } from "./Markdown";
import {
  mentionRanges,
  shownMentions,
  type Mention,
  type Participant,
} from "./mention";
import { PlainText } from "./PlainText";

/** What may ask a message for its Quick actions, or press it ahead of them. */
export type MessageMenuEvent =
  | MouseEvent<HTMLElement>
  | KeyboardEvent<HTMLElement>
  | TouchEvent<HTMLElement>;

/**
 * A chat message's text bubble, as selectable Markdown, or as plain text
 * when `literal` (a node command, shown exactly as the engine reads it but
 * for the mentions before it, which name who they are to). It takes focus so
 * that its Quick actions open from the keyboard (Shift+F10 or the Menu key)
 * as well as by right click or a long press; presses go along too, so the
 * selection a right click finds is the one from before it. While a finger
 * rests on it, its text cannot be selected (`data-held`). Each event comes
 * with the message's text as written, not as shown. `length` shows only the
 * start of a Markdown text that is still being revealed; meanwhile the
 * bubble is marked busy, so assistive technology waits for the whole piece.
 * `writing` tells that more of the text may still come.
 * Each mention that starts the text and names one of `participants`, or all
 * of a group, shows by name, highlighted. The message a
 * link just opened (`linked`) has a ring around its bubble.
 */
export function MessageText({
  text,
  literal = false,
  length,
  writing,
  participants,
  linked = false,
  className,
  onQuickActions,
}: {
  readonly text: string;
  readonly literal?: boolean;
  /** How much of the text shows, in UTF-16 code units; all when left out. */
  readonly length?: number;
  /** Whether more text may still come; not when left out. */
  readonly writing?: boolean;
  /** Whom its leading mentions can name; left out where they are text. */
  readonly participants?: readonly Participant[] | undefined;
  /** Marks the message a link just opened. */
  readonly linked?: boolean;
  readonly className?: string;
  readonly onQuickActions: (event: MessageMenuEvent, text: string) => void;
}) {
  const open = (event: MessageMenuEvent) => {
    // React also passes on what happens in a dialog that a diagram opened.
    if (
      event.target instanceof Node &&
      event.currentTarget.contains(event.target)
    ) {
      onQuickActions(event, text);
    }
  };
  // Kept while they read the same, so neither revealing more nor a bot
  // renamed that the text does not mention parses it again.
  const [kept] = useState(() => new Kept<readonly Mention[]>());
  const mentions = useMemo(
    () =>
      literal || participants === undefined
        ? undefined
        : kept.of(mentionRanges(text, participants)),
    [kept, literal, participants, text],
  );
  const revealing = length !== undefined && length < text.length;
  return (
    <div
      tabIndex={0}
      aria-keyshortcuts="Shift+F10"
      aria-current={linked || undefined}
      aria-busy={revealing || undefined}
      data-revealing={revealing || undefined}
      onPointerDown={open}
      onTouchStart={open}
      onContextMenu={open}
      onKeyDown={open}
      className={cn(
        `
          transition-shadow duration-300
          focus-visible:outline-2 focus-visible:outline-offset-2
          focus-visible:outline-ring
          data-held:select-none
        `,
        // Focus moves here with the link; its outline sits on the ring.
        linked &&
          `
            ring-2 ring-primary ring-offset-2 ring-offset-background
            focus-visible:outline-primary
          `,
        literal ? null : "flex flex-col gap-2",
        className,
      )}
    >
      {literal ? (
        <PlainText text={shownMentions(text, participants)} />
      ) : (
        <Markdown
          text={text}
          length={length}
          writing={writing}
          mentions={mentions}
        />
      )}
    </div>
  );
}
