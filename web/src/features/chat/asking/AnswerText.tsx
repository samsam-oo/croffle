import {
  createContext,
  useContext,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ComponentProps,
  type KeyboardEvent,
  type ReactNode,
  type RefObject,
  type SyntheticEvent,
} from "react";
import { flushSync } from "react-dom";

import { onAppleTouch } from "../../../computer";
import { useT } from "../../../i18n";
import { cn, composes, Input, Textarea } from "../../../ui";
import { completeChat, isLinkedChat, useChatSuggestions } from "../chatLinks";
import { DraftBackdrop } from "../DraftBackdrop";
import {
  completeMention,
  draftText,
  mentionSuggestions,
  participantLabel,
  participantsOf,
  wireText,
  type Participant,
} from "../mention";
import {
  ReferenceSuggestions,
  referenceName,
  type Reference,
} from "../MentionSuggestions";

/** What the written answers of a question card can refer to. */
export interface AnswerMentions {
  /** The chat that asks. */
  readonly chat: bigint;
  /** The bots `@` names, the one that asks first. None of them answers. */
  readonly participants: readonly Participant[];
  /** Whether `#` names chats: what a bot in a group could not read is text. */
  readonly chats: boolean;
}

/** Without it an answer is text alone. */
export const AnswerMentionsContext = createContext<AnswerMentions | null>(null);

/**
 * Around the written answers to the bot `botId` in the chat `chat`. They go to
 * that bot alone: others are only named. In a `group` it could not read a chat
 * named there.
 */
export function AnswerTo({
  chat,
  botId,
  group,
  bots,
  children,
}: {
  readonly chat: bigint;
  readonly botId: number;
  readonly group: boolean;
  readonly bots: readonly { readonly id: number; readonly name: string }[];
  readonly children: ReactNode;
}) {
  const say = useT();
  const mentions = useMemo(
    () => ({
      chat,
      participants: participantsOf(botId, [], bots, say),
      chats: !group,
    }),
    [chat, botId, group, bots, say],
  );
  return (
    <AnswerMentionsContext value={mentions}>{children}</AnswerMentionsContext>
  );
}

const NO_ONE: readonly Participant[] = [];

type Field = HTMLInputElement | HTMLTextAreaElement;

/** Between the field and its suggestions, and their most height, in pixels. */
const GAP = 8;
const MOST = 192;

/**
 * The part of the window that `element` can show in, without what floats over
 * the top of a log.
 */
function viewOf(element: Element): {
  readonly top: number;
  readonly bottom: number;
} {
  let top = 0;
  let bottom = window.visualViewport?.height ?? window.innerHeight;
  for (let box = element.parentElement; box !== null; box = box.parentElement) {
    const style = getComputedStyle(box);
    if (style.overflowY !== "visible") {
      const view = box.getBoundingClientRect();
      const covered = Number.parseFloat(style.scrollPaddingTop) || 0;
      top = Math.max(top, view.top + covered);
      bottom = Math.min(bottom, view.bottom);
    }
  }
  return { top, bottom };
}

/**
 * Where the suggestions float: above the field as those of a message do, or
 * below it where what scrolls around it ends too close. They move nothing.
 */
function ListPlace({
  field,
  children,
}: {
  readonly field: RefObject<Field | null>;
  readonly children: ReactNode;
}) {
  const place = useRef<HTMLDivElement>(null);
  const [below, setBelow] = useState(false);
  const shown = children !== null;
  // Before the list is painted where it would be cut off, as over the
  // on-screen keyboard. It takes the room there is (`mention-list`).
  useLayoutEffect(() => {
    const input = field.current;
    const box = place.current;
    const list = box?.firstElementChild;
    if (!shown || input === null || list === null || list === undefined) return;
    const { top, bottom } = input.getBoundingClientRect();
    const view = viewOf(input);
    const above = top - view.top - GAP;
    const under = view.bottom - bottom - GAP;
    const flips = above < list.scrollHeight && above < MOST && under > above;
    setBelow(flips);
    box?.style.setProperty(
      "--mention-room",
      `${String(Math.max(0, flips ? under : above))}px`,
    );
  }, [field, shown]);
  return (
    <div
      ref={place}
      className={cn(
        "absolute inset-x-0 z-sticky flex h-0 items-start",
        below ? "-bottom-2 flex-col" : "top-0 flex-col-reverse",
      )}
    >
      {children}
    </div>
  );
}

/**
 * An answer in the user's own words with the suggestions of a message field for
 * `@` and `#`. `value` is what is sent; the field shows what people read. Only
 * a suggestion takes Enter. Else it does what it does in any field, and never
 * while an input method composes.
 */
function useAnswerText<T extends Field>(
  value: string,
  onValue: (value: string) => void,
) {
  const mentions = useContext(AnswerMentionsContext);
  const participants = mentions?.participants;
  const suggestChats = useChatSuggestions(mentions?.chat ?? 0n);
  const listId = useId();
  const fieldId = useId();
  const field = useRef<T>(null);
  // What was typed stays as it is; any other value reads as a draft does.
  const [typed, setTyped] = useState({
    value,
    text: draftText(value, participants),
  });
  const text =
    typed.value === value ? typed.text : draftText(value, participants);
  const [caret, setCaret] = useState<number | null>(null);
  const [active, setActive] = useState<number | null>(null);
  const [dismissed, setDismissed] = useState(false);

  const write = (next: string) => {
    const sent = wireText(next, participants);
    setTyped({ value: sent, text: next });
    onValue(sent);
    setDismissed(false);
  };
  const follow = (element: T) => {
    const at = element.selectionStart;
    if (at !== caret) {
      setCaret(at);
      setActive(null);
    }
  };
  const options: readonly Reference[] | null =
    mentions === null || caret === null || dismissed
      ? null
      : ((mentions.chats ? suggestChats(text, caret) : null) ??
        mentionSuggestions(text, caret, mentions.participants));
  const at = options === null ? -1 : Math.min(active ?? 0, options.length - 1);
  const chosen = options?.[at];
  const optionId = (target: Reference) => `${listId}-${referenceName(target)}`;
  const pick = (target: Reference) => {
    const from = field.current?.selectionStart ?? text.length;
    const next = isLinkedChat(target)
      ? completeChat(text, from, target)
      : completeMention(text, from, target, participants ?? NO_ONE);
    // Committed now, so the caret can be placed in the new text.
    flushSync(() => {
      write(next.text);
      setCaret(next.caret);
      setActive(null);
    });
    field.current?.focus();
    field.current?.setSelectionRange(next.caret, next.caret);
  };
  const close = () => {
    setCaret(null);
    setDismissed(false);
  };

  const onKeyDown = (event: KeyboardEvent<T>) => {
    if (options === null || composes(event.nativeEvent)) return;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      setDismissed(true);
      return;
    }
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey)
      return;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const by = event.key === "ArrowDown" ? 1 : options.length - 1;
      setActive((at + by) % options.length);
      return;
    }
    // As in a message, the on-screen keyboard's Enter is a new line.
    if (
      event.key === "Enter" &&
      chosen !== undefined &&
      (active !== null || !onAppleTouch())
    ) {
      event.preventDefault();
      if (!event.repeat) pick(chosen);
    }
  };
  const onSelect = (event: SyntheticEvent<T>) => {
    follow(event.currentTarget);
  };

  const listProps = {
    id: listId,
    controls: fieldId,
    active: at,
    optionId,
    onActive: setActive,
    onPick: pick,
    onDismiss: () => {
      setDismissed(true);
    },
    onClose: close,
  };
  const list =
    options === null || options.length === 0 ? null : (
      <ReferenceSuggestions
        references
        {...listProps}
        options={options}
        labelOf={(target) => participantLabel(target, null)}
      />
    );
  return {
    text,
    participants,
    field,
    list,
    props: {
      id: fieldId,
      ref: field,
      value: text,
      onChange: (event: { readonly currentTarget: T }) => {
        write(event.currentTarget.value);
        follow(event.currentTarget);
      },
      onSelect,
      onKeyDown,
      onBlur: (event: { readonly relatedTarget: EventTarget | null }) => {
        const next = event.relatedTarget;
        // Focus may move into the suggestions, to scroll them.
        if (
          !(next instanceof Node) ||
          document.getElementById(listId)?.contains(next) !== true
        )
          close();
      },
      ...(mentions === null
        ? {}
        : {
            "aria-autocomplete": "list" as const,
            "aria-controls": list === null ? undefined : listId,
            "aria-activedescendant":
              chosen === undefined ? undefined : optionId(chosen),
          }),
    },
  };
}

type Written<T> = Omit<T, "value" | "onChange" | "id" | "ref"> & {
  readonly value: string;
  readonly onValue: (value: string) => void;
};

/** Native line breaks and IME behavior: typing never sends an answer. */
export function AnswerField({
  long = false,
  value,
  onValue,
  ...props
}: Written<ComponentProps<typeof Textarea>> & { readonly long?: boolean }) {
  const t = useT();
  const answer = useAnswerText<HTMLTextAreaElement>(value, onValue);
  const size = cn("asking-text", long && "asking-text-long");
  return (
    <div
      className="
        relative min-w-0 rounded-lg bg-input
        has-disabled:opacity-50
      "
    >
      <ListPlace field={answer.field}>{answer.list}</ListPlace>
      <DraftBackdrop
        text={answer.text}
        mentions={answer.text}
        participants={answer.participants}
        literal
        large
        field={answer.field}
        className="
          px-3
          max-lg:pointer-fine:text-base max-lg:pointer-fine:tracking-normal
        "
      />
      <Textarea
        {...props}
        {...answer.props}
        className={cn(
          `
            relative bg-transparent
            disabled:opacity-100
          `,
          size,
        )}
        aria-description={t("chatAsking.field.newline")}
        enterKeyHint="enter"
      />
    </div>
  );
}

/** An answer on a single line. */
export function AnswerLineField({
  value,
  onValue,
  ...props
}: Written<ComponentProps<typeof Input>>) {
  const answer = useAnswerText<HTMLInputElement>(value, onValue);
  return (
    <div className="relative min-w-0">
      <ListPlace field={answer.field}>{answer.list}</ListPlace>
      <Input {...props} {...answer.props} />
    </div>
  );
}
