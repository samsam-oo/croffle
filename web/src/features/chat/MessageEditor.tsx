import { LoaderCircle, Pencil, X } from "lucide-react";
import {
  useId,
  useLayoutEffect,
  useRef,
  type ReactNode,
  type SubmitEvent,
} from "react";

import { useT } from "../../i18n";
import { Button, cn } from "../../ui";
import { completeChat, isLinkedChat, useChatSuggestions } from "./chatLinks";
import {
  completeMention,
  isGuest,
  mentionSuggestions,
  oneToOne,
  participantLabel,
  recipientsOf,
  unmentioned,
  wireText,
  type Participant,
} from "./mention";
import {
  ReferenceSuggestions,
  referenceName,
  type Reference,
} from "./MentionSuggestions";
import {
  FieldBox,
  FieldInput,
  FieldOverlay,
  FormattingButton,
  SendButton,
} from "./MessageField";
import type { TakeBack } from "./takeBacks";
import { byteLength, MAX_MESSAGE_BYTES, parseAction } from "./text";
import { useEscape } from "./useEscape";
import { useMessageField } from "./useMessageField";

/**
 * A message of the user being edited, with its own field: `inline` in place
 * of its bubble, else in place of the message field of a narrow screen, over
 * its `footer`. Enter sends as it does there, and Escape cancels. The `text`
 * belongs to the chat. While the engine takes the message back it is fixed.
 */
export function MessageEditor({
  edit: { text, busy, problem },
  chat,
  inline,
  below,
  attachments,
  online,
  participants,
  quote,
  footer,
  visible,
  onRecipient,
  onText,
  onCancel,
  onSend,
}: {
  readonly edit: TakeBack;
  /** The chat's session. */
  readonly chat: bigint;
  readonly inline: boolean;
  /** How many messages go with it; null when they are not all loaded. */
  readonly below: number | null;
  /** The message has images or files, which stay with it. */
  readonly attachments: boolean;
  readonly online: boolean;
  /** Whom it can mention, the chat's bot or lead first. */
  readonly participants: readonly Participant[];
  /** The ReplyQuote of the message it answers. */
  readonly quote?: ReactNode;
  readonly footer?: ReactNode;
  /** The chat is in sight; out of it, Escape is not for this. */
  readonly visible: boolean;
  /** Told the bot it is to, or null while to several. */
  readonly onRecipient: (id: number | null) => void;
  readonly onText: (text: string) => void;
  readonly onCancel: () => void;
  /** Takes the text as the engine gets it, and whether a guest is to answer. */
  readonly onSend: (message: string, guests: boolean) => void;
}) {
  const t = useT();
  const hintId = useId();
  const titleId = useId();
  const form = useRef<HTMLFormElement>(null);
  const message = wireText(text, participants);
  const recipients = recipientsOf(message, participants);
  const several = (recipients?.length ?? 0) > 1;
  const lead = participants[0]?.id ?? null;
  const recipient = several ? null : (recipients?.[0]?.id ?? lead);
  useLayoutEffect(() => {
    onRecipient(recipient);
  }, [onRecipient, recipient]);
  const invalid =
    byteLength(message) > MAX_MESSAGE_BYTES || text.includes("\0");
  const command = parseAction(unmentioned(message, participants)) !== null;
  const blank = message.trim() === "";
  const refusal = invalid
    ? "chat.edit.tooLong"
    : recipients === null
      ? "chat.edit.unknownMention"
      : command && (several || attachments)
        ? "chat.edit.command"
        : null;
  const canSend =
    online && !busy && refusal === null && (!blank || attachments);
  const send = () => {
    if (canSend) {
      onSend(blank ? "" : message, recipients?.some(isGuest) === true);
    }
  };
  const suggestChats = useChatSuggestions(chat);
  const field = useMessageField<Reference>({
    chat,
    text,
    onText,
    busy,
    suggest: (caret) =>
      (command ? null : suggestChats(text, caret)) ??
      mentionSuggestions(text, caret, participants),
    initial: (options) => options.findIndex((option) => option !== "all"),
    complete: (target, caret) =>
      isLinkedChat(target)
        ? completeChat(text, caret, target)
        : completeMention(text, caret, target, participants),
    nameOf: referenceName,
    onEnter: send,
  });
  const { focus, input, options } = field;
  // It opens to be written in, from its end on.
  const opened = useRef(false);
  useLayoutEffect(() => {
    if (opened.current) return;
    opened.current = true;
    focus();
    const end = input.current?.value.length ?? 0;
    input.current?.setSelectionRange(end, end);
  });
  useEscape(visible && !busy, form, (event) => {
    if (!field.keeps(event)) {
      event.preventDefault();
      onCancel();
    }
  });

  const onSubmit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    field.settle();
    send();
  };
  const shown = refusal ?? problem;
  const consequence =
    below === 0
      ? null
      : below === null
        ? t(inline ? "chat.edit.allBelow" : "chat.edit.allBelowSent")
        : t(inline ? "chat.edit.below" : "chat.edit.belowSent", {
            count: below,
          });
  const hint = (
    <span
      key={shown === null ? "hint" : "alert"}
      id={hintId}
      role={shown === null ? undefined : "alert"}
      className={cn(
        "min-w-0 text-xs wrap-anywhere",
        shown === null ? "text-muted-foreground" : "text-destructive",
      )}
    >
      {shown === null ? consequence : t(shown)}
    </span>
  );
  const entry = (
    <FieldInput
      field={field}
      text={text}
      participants={participants}
      literal={command}
      aria-label={t("chat.edit.field")}
      aria-describedby={hintId}
      aria-invalid={invalid}
      maxLength={MAX_MESSAGE_BYTES + text.length - message.length}
    />
  );
  const suggestions = (
    <FieldOverlay>
      {options === null ? null : (
        <ReferenceSuggestions
          references={oneToOne(participants)}
          {...field.listProps}
          name={t(
            oneToOne(participants)
              ? "composer.mention.bots"
              : "composer.mention.participants",
          )}
          options={options}
          labelOf={(target) =>
            participantLabel(target, oneToOne(participants) ? null : lead)
          }
        />
      )}
    </FieldOverlay>
  );
  if (inline) {
    return (
      <form
        ref={form}
        data-slot="message-editor"
        aria-label={t("chat.edit.title")}
        aria-busy={busy}
        onSubmit={onSubmit}
        className="
          relative flex w-full flex-col gap-2 rounded-xl bg-bubble-self px-3
          pt-1 pb-2 text-bubble-self-foreground message-editor
        "
      >
        {quote === undefined ? null : <div className="pt-2">{quote}</div>}
        <div className="flex items-end">
          {entry}
          <FormattingButton field={field} />
        </div>
        <div className="flex items-center gap-1 pl-1">
          {hint}
          <Button
            variant="ghost"
            size="sm"
            disabled={busy}
            onClick={onCancel}
            className="ml-auto"
          >
            {t("chat.edit.cancel")}
          </Button>
          <Button type="submit" size="sm" disabled={!canSend}>
            {busy ? (
              <LoaderCircle
                aria-hidden="true"
                className="size-4 sign-in-spinner"
              />
            ) : null}
            {t("chat.edit.send")}
          </Button>
        </div>
        {suggestions}
      </form>
    );
  }
  return (
    <form
      ref={form}
      data-slot="message-editor"
      aria-labelledby={titleId}
      aria-busy={busy}
      onSubmit={onSubmit}
      className="relative mx-auto flex w-full thread-width flex-col gap-2"
    >
      <div className="rounded-2xl message-editor">
        <FieldBox
          quote={
            <div className="flex items-start gap-2 pl-3">
              <Pencil
                aria-hidden="true"
                className="mt-2 size-4 shrink-0 text-foreground"
              />
              <span className="flex min-w-0 flex-1 flex-col pt-1">
                <span
                  id={titleId}
                  className="text-sm font-semibold text-foreground"
                >
                  {t("chat.edit.title")}
                </span>
                {hint}
              </span>
              <Button
                variant="ghost"
                size="icon"
                aria-label={t("chat.edit.cancelLabel")}
                disabled={busy}
                onMouseDown={(event) => {
                  event.preventDefault();
                }}
                onClick={onCancel}
                className="pointer-coarse:-my-1"
              >
                <X aria-hidden="true" className="size-4 text-foreground" />
              </Button>
            </div>
          }
        >
          <div className="flex items-end gap-1">
            {entry}
            <FormattingButton field={field} />
            <SendButton
              label={t("chat.edit.send")}
              shows={busy ? "sending" : "send"}
              disabled={!canSend}
            />
          </div>
        </FieldBox>
      </div>
      {footer}
      {suggestions}
    </form>
  );
}
