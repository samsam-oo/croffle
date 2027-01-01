import { Square, SquareCheck } from "lucide-react";
import {
  Fragment,
  memo,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
  type RefObject,
} from "react";

import { useLocale } from "../../i18n";
import { cn } from "../../ui";
import { chosenChats } from "./chatReferences";
import { draftInk, INK } from "./draftInk";
import { draftMentions, type Participant, type Span } from "./mention";

const NO_ONE: readonly Participant[] = [];

/** The largest difference in height, in lines, that is none in wrapping. */
const LEEWAY = 0.5;

export interface DraftBackdropProps {
  /** The draft, as the field shows it. */
  readonly text: string;
  /** The text whose references can be highlighted. */
  readonly mentions: string;
  readonly participants: readonly Participant[] | undefined;
  readonly allMentions?: boolean;
  /** It shows as written, such as a command. */
  readonly literal: boolean;
  /** The field is the taller one of a new chat. */
  readonly large: boolean;
  /** The message field the backdrop lies under. */
  readonly field: RefObject<HTMLTextAreaElement | null>;
  /** For a field that is laid out otherwise than that of a message. */
  readonly className?: string;
}

/**
 * What a draft with Markdown looks like, drawn over the message field, so
 * the field stays a native one with its own text, caret, selection, undo and
 * input method. It fills the box of the field's wrapper (`relative`), lets
 * every press through to the field, and lays out the same characters the same
 * way: the field's padding and text classes (from
 * MessageField.tsx and Textarea), and nothing that would move one, so the
 * caret is where it seems. Bold is thicker, not wider, and a bullet is drawn
 * over the width of its mark. While it shows (`data-drawn`), the field's own
 * ink is transparent (`draft-backdrop`), its line under what an input method
 * is composing included, so that is drawn here too.
 *
 * A draft without Markdown keeps the field's ink, with only the tint of its
 * references under it, or nothing here at all. So does any draft that
 * wraps differently here than in the field (`data-adrift`).
 *
 * It follows the field's scroll position, and reserves a scrollbar's room
 * while the field shows one that takes some, so lines wrap alike.
 */
export function DraftBackdrop({
  text,
  mentions,
  participants = NO_ONE,
  allMentions = true,
  literal,
  large,
  field,
  className,
}: DraftBackdropProps) {
  const own = useRef<HTMLDivElement>(null);
  const composing = useComposing(field);
  // A chat chosen elsewhere may be one that this text names.
  const chosen = useSyncExternalStore(chosenChats.subscribe, chosenChats.forms);
  const draft = useMemo(() => {
    const named = draftMentions(mentions, participants, allMentions, chosen);
    const read = draftInk(
      literal ? "" : text,
      literal ? [] : named,
      composing?.of === text ? composing : null,
    );
    return read.formatted
      ? read
      : named.length === 0
        ? null
        : { ...draftInk(text, named), formatted: false };
  }, [text, mentions, participants, allMentions, literal, composing, chosen]);

  // After every render: the draft may now scroll, or wrap anew.
  useLayoutEffect(() => {
    follow(field.current, own.current, large);
  });

  // Scrolling, and the field's own growth or narrowing.
  useEffect(() => {
    const input = field.current;
    if (input === null) {
      return;
    }
    const sync = () => {
      follow(input, own.current, large);
    };
    input.addEventListener("scroll", sync, { passive: true });
    const observer =
      typeof ResizeObserver === "undefined" ? null : new ResizeObserver(sync);
    observer?.observe(input);
    return () => {
      input.removeEventListener("scroll", sync);
      observer?.disconnect();
    };
  }, [field, large]);

  if (draft === null) {
    return null;
  }
  return (
    <div
      ref={own}
      aria-hidden="true"
      data-slot="draft-backdrop"
      data-drawn={draft.formatted ? "" : undefined}
      className={cn(
        `
          pointer-events-none draft-backdrop absolute inset-0 overflow-hidden
          px-1 py-2 text-base wrap-break-word whitespace-pre-wrap
          text-transparent select-none
          data-drawn:text-foreground
          max-lg:text-lg
          pointer-coarse:text-lg
        `,
        large ? null : "composer-field",
        className,
      )}
    >
      <div>
        {draft.lines.map(({ start, end, code, quote }, index) => (
          <Line
            // A line's place is its identity.
            key={index}
            text={text.slice(start, end)}
            ink={String.fromCharCode(...draft.ink.subarray(start, end))}
            code={code}
            quote={quote}
          />
        ))}
      </div>
    </div>
  );
}

/**
 * What an input method is composing in `field`, and the text it is `of`; null
 * while nothing is, or where that is not known. No event tells its place: the
 * caret is at its end, or in it where the composition began.
 */
function useComposing(field: RefObject<HTMLTextAreaElement | null>) {
  const [composing, setComposing] = useState<
    (Span & { readonly of: string }) | null
  >(null);
  useEffect(() => {
    const input = field.current;
    if (input === null) {
      return;
    }
    let began = 0;
    let data = "";
    const start = () => {
      began = input.selectionStart;
      data = "";
    };
    const update = (event: CompositionEvent) => {
      data = event.data;
    };
    const typed = (event: Event) => {
      const text = input.value;
      const at =
        data === "" || !(event as InputEvent).isComposing
          ? undefined
          : [input.selectionEnd - data.length, began].find(
              (from) => from >= 0 && text.startsWith(data, from),
            );
      setComposing(
        at === undefined
          ? null
          : { start: at, end: at + data.length, of: text },
      );
    };
    const end = () => {
      setComposing(null);
    };
    input.addEventListener("compositionstart", start);
    input.addEventListener("compositionupdate", update);
    input.addEventListener("input", typed);
    input.addEventListener("compositionend", end);
    return () => {
      input.removeEventListener("compositionstart", start);
      input.removeEventListener("compositionupdate", update);
      input.removeEventListener("input", typed);
      input.removeEventListener("compositionend", end);
    };
  }, [field]);
  return composing;
}

/**
 * One line, whose `ink` has the bits of each character of `text` as one of its
 * own. Memoized on both, so typing in a long draft renders only the lines
 * that look different for it.
 */
const Line = memo(function Line({
  text,
  ink,
  code,
  quote,
}: {
  readonly text: string;
  readonly ink: string;
  readonly code: boolean;
  readonly quote: boolean;
}) {
  useLocale();
  return (
    <div
      data-code={code ? "" : undefined}
      className={cn(code && "draft-code-block", quote && "draft-quote")}
    >
      {text === "" ? (
        <br />
      ) : (
        runs(ink, TINTED).map(({ start, end, bits }) => {
          const words = text.slice(start, end);
          const inside =
            bits === INK.mention ? words : look(words, ink.slice(start, end));
          return bits === 0 ? (
            <Fragment key={start}>{inside}</Fragment>
          ) : (
            <span
              key={start}
              className={cn(
                (bits & INK.mention) !== 0 ? "mention-highlight" : "draft-code",
              )}
            >
              {inside}
            </span>
          );
        })
      )}
    </div>
  );
});

/** What a tint is drawn around as one box, whatever the characters look like. */
const TINTED = INK.code | INK.mention;

interface Run extends Span {
  readonly bits: number;
}

/** The runs of `ink` whose characters are alike in `mask`. */
function runs(ink: string, mask: number): Run[] {
  const found: Run[] = [];
  let start = 0;
  for (let end = 1; end <= ink.length; end += 1) {
    const bits = ink.charCodeAt(start) & mask;
    if (end === ink.length || (ink.charCodeAt(end) & mask) !== bits) {
      found.push({ start, end, bits });
      start = end;
    }
  }
  return found;
}

/** `text` as its `ink` says, but for tints. */
function look(text: string, ink: string): ReactNode {
  return runs(ink, ~TINTED).map(({ start, end, bits }) => {
    const words = text.slice(start, end);
    if (bits === 0) {
      return words;
    }
    const has = (bit: number) => (bits & bit) !== 0;
    const Box = has(INK.done) ? SquareCheck : Square;
    return (
      <span
        key={start}
        className={cn(
          has(INK.strong) && "draft-strong",
          has(INK.slant) && "markdown-emphasis",
          has(INK.struck) && "line-through",
          has(INK.link) && "underline underline-offset-2",
          has(INK.composing) && "underline underline-offset-4",
          has(INK.faint) && "text-muted-foreground",
          has(INK.hidden) && "relative text-transparent",
          has(INK.bullet) && "draft-bullet",
          has(INK.bar) && "draft-bar",
        )}
      >
        {words}
        {has(INK.box) ? (
          <Box className="draft-box size-4 text-foreground" />
        ) : null}
      </span>
    );
  });
}

/**
 * Lines `mirror` up with the field: its scrollbar's room and its scroll. Where
 * their heights tell that the text wraps differently, it is marked, and the
 * field shows its own ink instead. A `large` field may be taller than its
 * text; there only the other cases tell.
 */
function follow(
  input: HTMLTextAreaElement | null,
  mirror: HTMLDivElement | null,
  large: boolean,
) {
  if (input === null || mirror === null) {
    return;
  }
  const scrolls = input.scrollHeight > input.clientHeight;
  mirror.toggleAttribute(
    "data-overflow",
    input.offsetWidth > input.clientWidth,
  );
  mirror.scrollTop = input.scrollTop;
  const style = getComputedStyle(mirror);
  const lines =
    ((mirror.firstElementChild?.clientHeight ?? 0) +
      parseFloat(style.paddingTop) +
      parseFloat(style.paddingBottom) -
      input.scrollHeight) /
    parseFloat(style.lineHeight);
  mirror.toggleAttribute(
    "data-adrift",
    lines > LEEWAY || (lines < -LEEWAY && (scrolls || !large)),
  );
}
