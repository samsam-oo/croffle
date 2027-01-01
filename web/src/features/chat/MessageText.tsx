import {
  useMemo,
  useState,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
  type TouchEvent,
} from "react";

import { cn } from "../../ui";
import { chatLabel, chatReferences } from "./chatReferences";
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

/** A reference in a message, and the chat it opens, if that is known here. */
export interface ShownReference extends Mention {
  readonly chat?: string;
}

/**
 * What stored prose refers to, in order: `participants`, or all of a group, by
 * name, and chats by the title they had when they were chosen. Only an ID that
 * one of our own accounts wrote is that of a chat here, not in a `foreign`
 * text.
 */
export function referencesIn(
  text: string,
  participants: readonly Participant[] | undefined,
  allMentions = true,
  foreign = false,
): readonly ShownReference[] {
  const bots =
    participants === undefined
      ? []
      : mentionRanges(text, participants, allMentions);
  const chats = chatReferences(text).map(({ start, end, id, title }) => ({
    start,
    end,
    label: chatLabel(title),
    ...(foreign ? {} : { chat: id }),
  }));
  return chats.length === 0
    ? bots
    : [...bots, ...chats].sort((a, b) => a.start - b.start);
}

/**
 * The place of a ReplyQuote in a bubble (see `bubble`): nearer to its edges
 * than the text, as wide as the bubble, and wide enough to be read where that
 * holds only a word.
 */
export function BubbleQuote({ children }: { readonly children: ReactNode }) {
  return (
    <div
      className="
        -mx-2 -mt-1
        only:-mb-1
        lg:-mx-3
      "
    >
      <div className="quote-width max-w-full min-w-full">{children}</div>
    </div>
  );
}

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
 * References anywhere in prose to `participants`, or all of a group, show
 * by name, highlighted, and so do chats, as links that open them but where the
 * text is `foreign`. The message a
 * link just opened (`linked`) has a ring around its bubble. The `quote` of
 * the message it answers stands at the top of the bubble.
 */
export function MessageText({
  text,
  literal = false,
  length,
  writing,
  participants,
  allMentions = true,
  foreign = false,
  linked = false,
  quote,
  className,
  onQuickActions,
}: {
  readonly text: string;
  readonly literal?: boolean;
  /** How much of the text shows, in UTF-16 code units; all when left out. */
  readonly length?: number;
  /** Whether more text may still come; not when left out. */
  readonly writing?: boolean;
  /** Whom references can name; left out where mentions are literal. */
  readonly participants?: readonly Participant[] | undefined;
  /** False in single-recipient shared rooms, where @all stays literal. */
  readonly allMentions?: boolean;
  /** Another person, or a bot for them, wrote it: its IDs mean nothing here. */
  readonly foreign?: boolean;
  /** Marks the message a link just opened. */
  readonly linked?: boolean;
  /** A ReplyQuote. */
  readonly quote?: ReactNode;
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
  const [kept] = useState(() => new Kept<readonly ShownReference[]>());
  const mentions = useMemo(
    () =>
      literal
        ? undefined
        : kept.of(referencesIn(text, participants, allMentions, foreign)),
    [kept, literal, participants, allMentions, foreign, text],
  );
  const revealing = length !== undefined && length < text.length;
  return (
    <div
      data-slot="bubble"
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
        literal && quote === undefined ? null : "flex flex-col gap-2",
        className,
      )}
    >
      {quote === undefined ? null : <BubbleQuote>{quote}</BubbleQuote>}
      {literal ? (
        <span>
          <PlainText text={shownMentions(text, participants)} />
        </span>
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
