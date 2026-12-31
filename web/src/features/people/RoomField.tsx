import {
  useEffect,
  useId,
  useImperativeHandle,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type Ref,
} from "react";

import { t } from "../../i18n";
import { Button } from "../../ui";
import {
  carryMentions,
  completeMention,
  draftReferences,
  mentionOf,
  mentionSuggestions,
  type MentionTarget,
} from "../chat/mention";
import { MentionSuggestions } from "../chat/MentionSuggestions";
import {
  FieldBox,
  FieldHint,
  FieldInput,
  FieldOverlay,
  FormattingButton,
  SendButton,
} from "../chat/MessageField";
import { ReplyQuote, type Quoted } from "../chat/ReplyQuote";
import { useMessageField } from "../chat/useMessageField";
import type { RoomDrafts } from "./drafts";
import { roomQuestion, type RoomParticipant } from "./roomMentions";
import { bytes, MAX_POST_BYTES } from "./types";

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

/** What the room can do with its message field. */
export interface RoomFieldHandle {
  /** Addresses the draft to that bot too. */
  readonly mention: (participant: RoomParticipant) => void;
  readonly focus: () => void;
}

/** The bots a post can ask, and how. */
export interface RoomMentions {
  readonly bots: readonly RoomParticipant[];
  readonly title: (bot: RoomParticipant) => string;
  /** Every post asks: all of the bots, or those it names. */
  readonly direct: boolean;
  /** A post can ask only one bot, and `@all` is text. */
  readonly single?: boolean;
  readonly sendersFor: (
    recipient: RoomParticipant,
  ) => readonly RoomParticipant[] | undefined;
  readonly onDelegate: (
    recipient: RoomParticipant,
    sender: RoomParticipant,
  ) => void;
}

/**
 * The message field of a room (see useMessageField), with whom a post asks:
 * a plain one no bot, one with leading mentions those bots. Pressing a single
 * mention offers to ask through a bot of one's own instead. The post that the
 * draft answers shows above its text.
 */
export function RoomField({
  ref,
  room,
  drafts,
  busy,
  label,
  mentions,
  quotedOf,
  onTyping,
  send,
}: {
  readonly ref?: Ref<RoomFieldHandle>;
  readonly room: string;
  readonly drafts: RoomDrafts;
  readonly busy: boolean;
  readonly label: string;
  readonly mentions?: RoomMentions | undefined;
  /** The post with that ID, stable; left out while none can be answered. */
  readonly quotedOf?: ((id: string) => Quoted) | undefined;
  /** Told as the user writes, however often. */
  readonly onTyping?: (() => void) | undefined;
  readonly send: (
    text: string,
    targets: readonly RoomParticipant[],
    /** The ID of the post it answers. */
    quote: string | undefined,
  ) => Promise<unknown>;
}) {
  const hintId = useId();
  const draft = useSyncExternalStore(drafts.subscribe, () => drafts.get(room));
  const bots = mentions?.bots;
  const text =
    draft === undefined ? "" : carryMentions(draft.text, draft.bots, bots);
  const quote = draft?.quote;
  const quoted = useMemo(
    () => (quote === undefined ? undefined : quotedOf?.(quote)),
    [quote, quotedOf],
  );
  const write = (next: string) => {
    drafts.set(room, { text: next, bots, quote });
  };
  const [sending, setSending] = useState(false);
  const locked = busy || sending;

  const long = bytes(text) > MAX_POST_BYTES;
  const question = bots ? roomQuestion(text, bots, mentions.single) : undefined;
  const single = mentions?.single === true;
  const multiple = single && (question?.targets.length ?? 0) > 1;
  const unknown =
    question === null ||
    (mentions?.direct === true && question?.targets.length === 0);
  const invalid =
    unknown || multiple || (mentions?.direct === true && bots?.length === 0);
  const body = question?.text ?? text;
  const disabled =
    locked || long || invalid || question?.empty === true || body.trim() === "";

  const chooser = useRef<HTMLDivElement>(null);
  const [choosing, setChoosing] = useState<string | null>(null);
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

  async function submit() {
    if (disabled) return;
    setSending(true);
    // The room shows the message at once; its draft comes back if it fails.
    drafts.set(room, { text: "", bots });
    try {
      await send(
        body,
        question?.targets ?? (mentions?.direct ? mentions.bots : []),
        quoted?.state === "shown" ? quote : undefined,
      );
    } catch {
      // The shell reports failures. Keep the draft for editing or retry.
      write(text);
    } finally {
      setSending(false);
    }
  }

  const field = useMessageField<MentionTarget>({
    chat: room,
    text,
    onText: (next) => {
      setChoosing(null);
      write(next);
      if (next.trim() !== "") onTyping?.();
    },
    busy: locked,
    suggest: (caret) => {
      if (!bots || open) return null;
      const found = mentionSuggestions(text, caret, bots);
      return single && found !== null
        ? found.filter((target) => target !== "all")
        : found;
    },
    follows: () => bots !== undefined,
    complete: (target, caret) =>
      completeMention(text, caret, target, bots ?? []),
    nameOf: (target) => (target === "all" ? target : String(target.id)),
    onEnter: () => {
      void submit();
    },
  });
  const { options } = field;

  useImperativeHandle(ref, () => ({
    focus: field.focus,
    mention({ key }) {
      if (!bots || locked || field.composing) return;
      const bot = bots.find((item) => item.key === key);
      if (!bot) return;
      // A tap adds an address, never completing over the word at the caret.
      const addressed =
        question === null
          ? draftReferences(text, bots).tokens.some(
              ({ target }) => target === bot || (!single && target === "all"),
            )
          : question?.targets.includes(bot);
      const next = addressed
        ? question?.end === text.length
          ? `${text} `
          : text
        : `${mentionOf(bot, bots)} ${text}`;
      field.edit(next, next.length, true);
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
    if (!delegate || field.composing) return;
    setChoosing(delegate.recipient.key);
  }

  return (
    <form
      aria-label={label}
      onSubmit={(event) => {
        event.preventDefault();
        field.settle();
        void submit();
      }}
      className="
        relative mx-auto w-full thread-width
        composer-narrow:composer-stacked
      "
    >
      <FieldBox
        quote={
          quoted === undefined ? undefined : (
            <ReplyQuote
              to
              quoted={quoted}
              className="rounded-xl"
              onRemove={() => {
                drafts.set(room, { text, bots });
                // The button goes away, and may have the keyboard's focus.
                if (document.activeElement !== document.body) field.focus();
              }}
            />
          )
        }
      >
        <div className="flex flex-wrap items-end gap-x-1">
          <FieldInput
            field={field}
            text={text}
            mentions={question === undefined ? "" : text}
            participants={bots}
            allMentions={!single}
            className="composer-narrow:basis-full"
            aria-label={label}
            aria-describedby={hintId}
            aria-invalid={long}
            placeholder={label}
            autoComplete="off"
            // A truncated paste must still exceed the byte limit, not send a prefix.
            maxLength={MAX_POST_BYTES + 1}
            onClick={(event) => {
              if (
                delegate &&
                hitsMention(event.currentTarget, event.clientX, event.clientY)
              ) {
                chooseSender();
              }
            }}
          >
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
                  className="absolute top-0 left-0 z-sticky max-w-full"
                  aria-expanded={open}
                  onClick={chooseSender}
                >
                  <bdi className="truncate">@{delegate.recipient.label}</bdi>
                </Button>
              </div>
            ) : null}
          </FieldInput>
          <div
            className="
              flex items-end gap-2
              lg:gap-1
              pointer-coarse:gap-1
              composer-narrow:grow
            "
          >
            <FormattingButton field={field} />
            <SendButton
              shows={sending ? "sending" : "send"}
              disabled={disabled}
            />
          </div>
        </div>
      </FieldBox>
      <FieldOverlay>
        <FieldHint
          id={hintId}
          tone={
            long
              ? "problem"
              : multiple || (unknown && options === null)
                ? "note"
                : "quiet"
          }
          alert={long}
        >
          {long
            ? t("people.tooLong")
            : multiple
              ? t("people.field.oneBot")
              : unknown
                ? t(
                    single
                      ? "people.field.chooseBot"
                      : "people.field.chooseBotOrAll",
                  )
                : question && mentions
                  ? t(
                      mentions.direct
                        ? "people.field.asking"
                        : "people.field.askingVisible",
                      { bots: question.targets.map(mentions.title).join(", ") },
                    )
                  : t("people.field.hint")}
        </FieldHint>
        {open ? (
          <div
            ref={chooser}
            role="group"
            aria-label={t("people.field.askWho", {
              name: delegate.recipient.label,
            })}
            className="
              mb-2 flex mention-list w-max max-w-full shrink-0 flex-col
              overflow-y-auto overscroll-contain rounded-xl bg-surface-raised
              p-1 shadow-md
            "
            onKeyDown={(event) => {
              if (event.key !== "Escape") return;
              event.preventDefault();
              event.stopPropagation();
              setChoosing(null);
              field.focus();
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
                <bdi className="truncate">
                  {t("people.field.askThrough", { name: sender.label })}
                </bdi>
              </Button>
            ))}
          </div>
        ) : options && mentions ? (
          <MentionSuggestions
            {...field.listProps}
            options={options}
            labelOf={(target) => {
              if (target === "all") return t("people.field.allBots");
              const bot = mentions.bots.find((item) => item === target);
              return bot ? mentions.title(bot) : t("people.speaker.unknownBot");
            }}
          />
        ) : null}
      </FieldOverlay>
    </form>
  );
}
