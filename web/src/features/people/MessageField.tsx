import { ArrowUp, LoaderCircle } from "lucide-react";
import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { flushSync } from "react-dom";

import { Button, cn, composes, Textarea } from "../../ui";
import { Caution, ExactText } from "../chat/ApprovalFrame";
import {
  completeMention,
  mentionSuggestions,
  type MentionTarget,
} from "../chat/mention";
import { MentionBackdrop } from "../chat/MentionBackdrop";
import { MentionSuggestions } from "../chat/MentionSuggestions";
import { roomQuestion, type RoomParticipant } from "./roomMentions";
import { bytes } from "./types";

/** A private brief is never a public message. Remount on a change of sender or destination. */
export function MessageField({
  busy,
  chatComposer,
  label,
  describedBy,
  confirmation,
  mentions,
  send,
}: {
  readonly busy: boolean;
  readonly chatComposer?: boolean;
  readonly label: string;
  readonly describedBy?: string | undefined;
  readonly confirmation?: ReactNode;
  readonly mentions?:
    | {
        readonly bots: readonly RoomParticipant[];
        readonly title: (bot: RoomParticipant) => string;
        readonly selected: string;
        readonly direct: boolean;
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
  const editing = useRef(false);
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
      ? roomQuestion(text, mentions.bots)
      : undefined;
  const conflict =
    mentions !== undefined &&
    mentions.selected !== "" &&
    question !== undefined &&
    (question?.targets.length !== 1 ||
      question.targets[0]?.key !== mentions.selected);
  const body = question?.text ?? text;
  const showHint = question !== undefined || mentions?.direct;
  const disabled =
    locked || long || question === null || conflict || body.trim() === "";
  const options =
    !mentions || dismissed || locked || caret === null
      ? null
      : mentionSuggestions(text, caret, mentions.bots);
  const active = options ? Math.min(index, options.length - 1) : -1;
  const chosen = options?.[active];
  const optionId = (target: MentionTarget) =>
    `${listId}-${target === "all" ? "all" : String(target.id)}`;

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
    try {
      await send(
        body,
        question?.targets ?? (mentions?.direct ? mentions.bots : []),
      );
      setText("");
      setReview(false);
    } catch {
      // The shell reports failures. Keep the draft for editing or retry.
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
          Your bot and its AI provider get the brief. The bot posts its question
          without another review and could reveal private details.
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
      <div className="flex min-w-0 flex-1 items-end gap-2">
        <div className="relative flex min-w-0 flex-1">
          {mentions && question !== undefined ? (
            <MentionBackdrop
              text={text}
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
            aria-describedby={showHint ? hint : describedBy}
            autoComplete="off"
            // A truncated paste must still exceed the byte limit, not send a prefix.
            maxLength={4097}
            aria-label={label}
            placeholder={
              mentions?.selected === "" && !mentions.direct
                ? "Message everyone or @ a bot"
                : label
            }
            aria-invalid={long}
            value={text}
            readOnly={locked}
            enterKeyHint={confirmation === undefined ? "send" : "next"}
            onChange={(event) => {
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
            <ArrowUp aria-hidden="true" className="size-4" />
          )}
        </Button>
      </div>
      {options && mentions ? (
        <div
          className="
            absolute inset-x-0 top-0 z-sticky flex h-0 flex-col-reverse px-3
            sm:px-6
          "
        >
          <div className="mx-auto w-full thread-width shrink-0">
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
          </div>
        </div>
      ) : null}
      {mentions && showHint ? (
        <p
          id={hint}
          className="w-full px-1 text-xs wrap-anywhere text-muted-foreground"
        >
          {conflict
            ? "Clear the selected bot to address other bots with @."
            : question === null
              ? "Choose a bot by name or use @all."
              : question === undefined
                ? "Start with @ to choose who answers."
                : `Asking ${question.targets.map(mentions.title).join(", ")}.`}
          {mentions.direct
            ? " Each bot sees only its own exchanges with you."
            : question && !conflict
              ? " Everyone sees the question and replies."
              : null}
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
