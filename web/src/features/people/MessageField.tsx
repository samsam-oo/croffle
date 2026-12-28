import { ArrowUp, LoaderCircle } from "lucide-react";
import {
  useEffect,
  useId,
  useImperativeHandle,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import { flushSync } from "react-dom";

import { Button, cn, composes, Textarea } from "../../ui";
import { Caution, ExactText } from "../chat/ApprovalFrame";
import {
  completeMention,
  draftAddresses,
  mentionOf,
  mentionSuggestions,
  type MentionTarget,
} from "../chat/mention";
import { MentionBackdrop } from "../chat/MentionBackdrop";
import { MentionSuggestions } from "../chat/MentionSuggestions";
import { roomQuestion, type RoomParticipant } from "./roomMentions";
import { bytes } from "./types";

// A textarea has no child hit targets. Its mirror tracks wrapping and
// scrolling, so even a wrapped name has precise hit areas on each line.
function hitsMention(input: HTMLTextAreaElement, x: number, y: number) {
  const highlights =
    input.parentElement?.querySelectorAll(".mention-highlight");
  if (!highlights || input.selectionStart !== input.selectionEnd) return false;
  for (const highlight of highlights) {
    for (const rect of highlight.getClientRects()) {
      if (
        x >= rect.left &&
        x <= rect.right &&
        y >= rect.top &&
        y <= rect.bottom
      ) {
        return true;
      }
    }
  }
  return false;
}

export interface MentionHandle {
  readonly mention: (participant: RoomParticipant) => void;
  readonly focus: () => void;
}

/** A private brief is never a public message. Remount on a change of sender or destination. */
export function MessageField({
  busy,
  chatComposer,
  label,
  describedBy,
  confirmation,
  mentions,
  mentionRef,
  send,
}: {
  readonly busy: boolean;
  readonly chatComposer?: boolean;
  readonly label: string;
  readonly describedBy?: string | undefined;
  readonly confirmation?: ReactNode;
  readonly mentionRef?: RefObject<MentionHandle | null> | undefined;
  readonly mentions?:
    | {
        readonly bots: readonly RoomParticipant[];
        readonly title: (bot: RoomParticipant) => string;
        readonly direct: boolean;
        readonly single?: boolean;
        readonly sendersFor: (
          recipient: RoomParticipant,
        ) => readonly RoomParticipant[] | undefined;
        readonly onDelegate: (
          recipient: RoomParticipant,
          sender: RoomParticipant,
        ) => void;
      }
    | undefined;
  readonly send: (
    text: string,
    targets: readonly RoomParticipant[],
  ) => Promise<unknown>;
}) {
  const [text, setText] = useState("");
  const [review, setReview] = useState(false);
  const [sending, setSending] = useState(false);
  const compositionEnd = useRef(Number.NEGATIVE_INFINITY);
  const composing = useRef(false);
  const reviewPanel = useRef<HTMLDivElement>(null);
  const field = useRef<HTMLTextAreaElement>(null);
  const editing = useRef(chatComposer === true && confirmation !== undefined);
  const chooser = useRef<HTMLDivElement>(null);
  const [choosing, setChoosing] = useState<string | null>(null);
  const fieldId = useId();
  const listId = useId();
  const hint = useId();
  const [caret, setCaret] = useState<number | null>(null);
  const [index, setIndex] = useState(0);
  const [dismissed, setDismissed] = useState(false);
  useLayoutEffect(() => {
    if (review) reviewPanel.current?.focus();
    else if (editing.current) {
      editing.current = false;
      field.current?.focus();
    }
  }, [review]);
  const long = bytes(text) > 4096;
  const locked = busy || sending;
  const question =
    mentions && /^\p{White_Space}*@/u.test(text)
      ? roomQuestion(text, mentions.bots, mentions.single)
      : undefined;
  const single = mentions?.single === true;
  const multiple = single && (question?.targets.length ?? 0) > 1;
  const invalid = question === null || multiple;
  const body = question?.text ?? text;
  const disabled = locked || long || invalid || body.trim() === "";
  const recipient =
    !locked && !mentions?.direct && question?.targets.length === 1
      ? question.targets[0]
      : undefined;
  const senders = recipient && mentions?.sendersFor(recipient);
  const delegate =
    recipient && mentions && senders?.length
      ? { recipient, senders, choose: mentions.onDelegate }
      : undefined;
  const open = choosing !== null && choosing === delegate?.recipient.key;
  if (choosing !== null && !open) setChoosing(null);
  const suggestions =
    !mentions ||
    dismissed ||
    locked ||
    caret === null ||
    open ||
    (single && question === undefined)
      ? null
      : mentionSuggestions(text, caret, mentions.bots);
  const options =
    single && suggestions?.at(-1) === "all"
      ? suggestions.slice(0, -1)
      : suggestions;
  const active = options ? Math.min(index, options.length - 1) : -1;
  const chosen = options?.[active];
  const optionId = (target: MentionTarget) =>
    `${listId}-${target === "all" ? "all" : String(target.id)}`;

  useImperativeHandle(mentionRef, () => ({
    focus() {
      field.current?.focus({ preventScroll: true });
    },
    mention(participant: RoomParticipant) {
      const input = field.current;
      if (!input || !mentions || locked || composing.current) return;
      const bot = mentions.bots.find((item) => item.key === participant.key);
      if (!bot) return;
      // A tap adds an address, never completing over the word at the caret.
      const addressed =
        question === null
          ? draftAddresses(text, mentions.bots).tokens.some(
              ({ target }) => target === bot || (!single && target === "all"),
            )
          : question?.targets.includes(bot);
      const next = addressed
        ? question?.end === text.length
          ? `${text} `
          : text
        : `${mentionOf(bot, mentions.bots)} ${text}`;
      flushSync(() => {
        setChoosing(null);
        setDismissed(true);
        setText(next);
      });
      input.focus({ preventScroll: true });
      input.setSelectionRange(next.length, next.length);
    },
  }));

  useLayoutEffect(() => {
    if (open)
      chooser.current?.querySelector("button")?.focus({ preventScroll: true });
  }, [open]);
  useEffect(() => {
    if (!open) return;
    function outside(event: Event) {
      if (
        event.target instanceof Node &&
        !chooser.current?.contains(event.target)
      ) {
        setChoosing(null);
      }
    }
    document.addEventListener("pointerdown", outside, true);
    document.addEventListener("focusin", outside, true);
    return () => {
      document.removeEventListener("pointerdown", outside, true);
      document.removeEventListener("focusin", outside, true);
    };
  }, [open]);

  function chooseSender() {
    if (!delegate || composing.current) return;
    setDismissed(true);
    setChoosing(delegate.recipient.key);
  }

  function follow(input: HTMLTextAreaElement) {
    if (!mentions) return;
    setCaret(
      input.selectionStart === input.selectionEnd ? input.selectionStart : null,
    );
    setIndex(0);
  }

  function pick(target: MentionTarget) {
    const input = field.current;
    if (locked || !mentions || !input) return;
    const next = completeMention(
      text,
      input.selectionStart,
      target,
      mentions.bots,
    );
    flushSync(() => {
      setText(next.text);
      setCaret(next.caret);
      setIndex(0);
    });
    input.focus({ preventScroll: true });
    input.setSelectionRange(next.caret, next.caret);
  }

  async function submit() {
    if (disabled) return;
    if (confirmation !== undefined && !review) {
      setReview(true);
      return;
    }
    setSending(true);
    // A chat shows the message at once; its draft comes back if it fails.
    if (chatComposer && confirmation === undefined) setText("");
    try {
      await send(
        body,
        question?.targets ?? (mentions?.direct ? mentions.bots : []),
      );
      setText("");
      setReview(false);
    } catch {
      // The shell reports failures. Keep the draft for editing or retry.
      setText(text);
      setReview(false);
    } finally {
      setSending(false);
    }
  }

  if (review) {
    return (
      <div
        ref={reviewPanel}
        tabIndex={-1}
        role="group"
        aria-label="Review private brief"
        className="
          flex w-full min-w-0 flex-col gap-2 rounded-xl bg-surface p-3
          focus-visible:outline-2 focus-visible:outline-ring
        "
      >
        {confirmation}
        <p className="text-sm font-medium">Private brief</p>
        <ExactText>{text}</ExactText>
        <Caution>
          Your AI provider sees the brief. Your bot posts without further review
          and may reveal private details.
        </Caution>
        <div className="flex flex-wrap justify-end gap-2">
          <Button
            variant="ghost"
            disabled={locked}
            onClick={() => {
              editing.current = true;
              setReview(false);
            }}
          >
            Edit brief
          </Button>
          <Button
            disabled={disabled}
            onClick={() => {
              void submit();
            }}
          >
            {sending ? "Asking…" : "Confirm and ask"}
          </Button>
        </div>
      </div>
    );
  }

  return (
    <>
      <div
        className="
          flex min-w-0 flex-1 items-end gap-1
          lg:gap-2
        "
      >
        <div className="relative flex min-w-0 flex-1">
          {mentions && question !== undefined ? (
            <MentionBackdrop
              text={single && question ? text.slice(0, question.end) : text}
              participants={mentions.bots}
              field={field}
            />
          ) : null}
          <Textarea
            ref={field}
            id={fieldId}
            aria-autocomplete={mentions ? "list" : undefined}
            aria-controls={chosen === undefined ? undefined : listId}
            aria-activedescendant={
              chosen === undefined ? undefined : optionId(chosen)
            }
            className={cn(
              "relative w-full",
              chatComposer &&
                `
                  composer-field composer-placeholder bg-transparent px-1
                  focus-visible:outline-none
                  aria-invalid:inset-ring-transparent
                `,
            )}
            data-chat-composer={chatComposer ? "" : undefined}
            aria-describedby={question === undefined ? describedBy : hint}
            autoComplete="off"
            // A truncated paste must still exceed the byte limit, not send a prefix.
            maxLength={4097}
            aria-label={label}
            placeholder={label}
            aria-invalid={long}
            value={text}
            readOnly={locked}
            enterKeyHint={confirmation === undefined ? "send" : "next"}
            onClick={(event) => {
              if (
                delegate &&
                hitsMention(event.currentTarget, event.clientX, event.clientY)
              ) {
                chooseSender();
              }
            }}
            onChange={(event) => {
              setChoosing(null);
              setText(event.currentTarget.value);
              setDismissed(false);
              follow(event.currentTarget);
            }}
            onFocus={(event) => {
              follow(event.currentTarget);
            }}
            onSelect={(event) => {
              follow(event.currentTarget);
            }}
            onCompositionStart={() => {
              composing.current = true;
            }}
            onCompositionEnd={(event) => {
              composing.current = false;
              compositionEnd.current = event.timeStamp;
            }}
            onBlur={(event) => {
              composing.current = false;
              compositionEnd.current = Number.NEGATIVE_INFINITY;
              if (event.relatedTarget?.id !== listId) setCaret(null);
            }}
            onKeyDown={(event) => {
              if (composing.current || composes(event.nativeEvent)) return;
              if (options && event.key === "Escape") {
                event.preventDefault();
                event.stopPropagation();
                setDismissed(true);
                return;
              }
              if (
                options &&
                options.length > 0 &&
                !event.altKey &&
                !event.ctrlKey &&
                !event.metaKey &&
                !event.shiftKey &&
                (event.key === "ArrowDown" || event.key === "ArrowUp")
              ) {
                event.preventDefault();
                const step = event.key === "ArrowDown" ? 1 : options.length - 1;
                setIndex((active + step) % options.length);
                return;
              }
              if (event.key === "Enter" && !event.shiftKey) {
                event.preventDefault();
                // Safari can finish composition just before its confirming Enter.
                if (
                  !event.repeat &&
                  event.timeStamp - compositionEnd.current > 100
                ) {
                  if (chosen !== undefined) pick(chosen);
                  else void submit();
                }
              }
            }}
          />
          {delegate ? (
            <div
              className="
                sr-only
                focus-within:not-sr-only
              "
            >
              <Button
                variant="secondary"
                size="sm"
                className="absolute top-0 left-0 max-w-full"
                aria-expanded={open}
                onClick={chooseSender}
              >
                <bdi className="truncate">@{delegate.recipient.label}</bdi>
              </Button>
            </div>
          ) : null}
        </div>
        <Button
          size={confirmation === undefined ? "icon" : "md"}
          aria-label={confirmation === undefined ? "Send message" : undefined}
          disabled={disabled}
          className={cn(
            confirmation === undefined &&
              `
                mb-1
                pointer-coarse:mb-0
              `,
          )}
          onMouseDown={(event) => {
            event.preventDefault();
          }}
          onClick={() => {
            void submit();
          }}
        >
          {confirmation !== undefined ? (
            "Review"
          ) : sending ? (
            <LoaderCircle
              aria-hidden="true"
              className="size-4 sign-in-spinner"
            />
          ) : (
            <ArrowUp
              aria-hidden="true"
              className="
                size-5
                lg:size-4
              "
            />
          )}
        </Button>
      </div>
      {options || open ? (
        <div
          className="
            absolute inset-x-0 top-0 z-sticky flex h-0 flex-col-reverse px-3
            sm:px-6
          "
        >
          <div className="mx-auto w-full thread-width shrink-0">
            {open ? (
              <div
                ref={chooser}
                role="group"
                aria-label={`Ask @${delegate.recipient.label}`}
                className="
                  mb-2 flex mention-list w-max max-w-full flex-col
                  overflow-y-auto overscroll-contain rounded-xl
                  bg-surface-raised p-1 shadow-md
                "
                onKeyDown={(event) => {
                  if (event.key !== "Escape") return;
                  event.preventDefault();
                  event.stopPropagation();
                  setChoosing(null);
                  field.current?.focus({ preventScroll: true });
                }}
              >
                {delegate.senders.map((sender) => (
                  <Button
                    key={sender.key}
                    variant="ghost"
                    className="justify-start"
                    onClick={() => {
                      setChoosing(null);
                      delegate.choose(delegate.recipient, sender);
                    }}
                  >
                    <bdi className="truncate">{`Ask through ${sender.label}`}</bdi>
                  </Button>
                ))}
              </div>
            ) : options && mentions ? (
              <MentionSuggestions
                id={listId}
                controls={fieldId}
                options={options}
                active={active}
                optionId={optionId}
                labelOf={(target) => {
                  if (target === "all") return "All bots (@all)";
                  const bot = mentions.bots.find((item) => item === target);
                  return bot ? mentions.title(bot) : "Unknown bot";
                }}
                onActive={setIndex}
                onPick={pick}
                onDismiss={() => {
                  setDismissed(true);
                }}
                onClose={() => {
                  setCaret(null);
                }}
              />
            ) : null}
          </div>
        </div>
      ) : null}
      {mentions && question !== undefined ? (
        <p
          id={hint}
          className={cn(
            invalid
              ? "w-full px-1 text-xs wrap-anywhere text-muted-foreground"
              : "sr-only",
          )}
        >
          {multiple
            ? "Mention only one bot in this chat."
            : question === null
              ? single
                ? "Choose a bot."
                : "Choose a bot or use @all."
              : `Asking ${question.targets.map(mentions.title).join(", ")}`}
          {!invalid && !mentions.direct ? " · Visible to everyone" : null}
        </p>
      ) : null}
      {long ? (
        <p role="alert" className="w-full text-sm text-destructive">
          Shorten this to 4,096 bytes or less.
        </p>
      ) : null}
    </>
  );
}
