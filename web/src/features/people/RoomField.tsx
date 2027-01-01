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
import { Button, cn } from "../../ui";
import { AttachButton } from "../chat/AttachButton";
import { AttachmentStrip } from "../chat/AttachmentStrip";
import {
  completeChat,
  isLinkedChat,
  useChatSuggestions,
} from "../chat/chatLinks";
import { withChatIds } from "../chat/chatReferences";
import {
  carryMentions,
  completeMention,
  draftReferences,
  mentionOf,
  mentionSuggestions,
} from "../chat/mention";
import {
  ReferenceSuggestions,
  referenceName,
  type Reference,
} from "../chat/MentionSuggestions";
import {
  FieldBox,
  FieldHint,
  FieldInput,
  FieldOverlay,
  FormattingButton,
  SendButton,
} from "../chat/MessageField";
import { PlainText } from "../chat/PlainText";
import { ReplyQuote, type Quoted } from "../chat/ReplyQuote";
import { useMessageField } from "../chat/useMessageField";
import { pastedFiles, usePastedFiles } from "../chat/usePastedFiles";
import type { Attachments, Engine } from "../connection";
import { useRouteParam } from "../shell/navigation";
import { useWide } from "../shell/useWide";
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
    // A chat is named as well, and asked nothing.
    if (highlight.textContent.startsWith("#")) continue;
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
  /** Whether the draft takes images or files now, or says why it does not. */
  readonly canAttach: () => boolean;
  readonly attach: (files: readonly File[]) => void;
}

/** What the images and files of a room's messages need. */
export interface RoomAttaching {
  readonly engine: Pick<Engine, "uploadImage" | "uploadFile">;
  /** The chat that shows the room. */
  readonly chat: bigint;
  /** Why none can be sent now, as shown; null when they can. */
  readonly blocked: string | null;
}

const NO_CHAT = 0n;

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
 * draft answers shows above its text. Images and files are chosen, pasted,
 * dropped and sent as in a chat with bots (see Composer).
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
  attaching,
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
  /** Left out where a chat has no images or files. */
  readonly attaching?: RoomAttaching | undefined;
  readonly send: (
    /** Empty only beside images or files. */
    text: string,
    targets: readonly RoomParticipant[],
    /** The ID of the post it answers. */
    quote: string | undefined,
    uploaded: Attachments | undefined,
  ) => Promise<unknown>;
}) {
  const wide = useWide();
  const form = useRef<HTMLFormElement>(null);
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
  const { attachments } = drafts;
  const { chat = NO_CHAT, blocked = null, engine: uploads } = attaching ?? {};
  const attached = useSyncExternalStore(attachments.subscribe, () =>
    attachments.get(chat),
  );
  const { images, files } = attached;
  const hasAttachments = images.length + files.length > 0;
  const takesFiles = uploads?.uploadFile !== undefined;
  const attaches = takesFiles || uploads?.uploadImage !== undefined;
  // Somebody tried to attach what cannot be sent.
  const [refused, setRefused] = useState(false);
  const refusal =
    blocked !== null && (refused || hasAttachments) ? blocked : null;
  const locked = busy || sending || attached.sending;

  // The chats it names go by their ID and the title chosen: nobody else can
  // open them, and no more of them is told.
  const body = withChatIds(text);
  const long = bytes(body) > MAX_POST_BYTES;
  const question = bots ? roomQuestion(text, bots, mentions.single) : undefined;
  const single = mentions?.single === true;
  const multiple = single && (question?.targets.length ?? 0) > 1;
  const unknown =
    question === null ||
    (mentions?.direct === true && question?.targets.length === 0);
  const invalid =
    unknown || multiple || (mentions?.direct === true && bots?.length === 0);
  const blank = body.trim() === "";
  const disabled =
    locked ||
    long ||
    invalid ||
    attached.reading > 0 ||
    (hasAttachments
      ? blocked !== null || !attaches
      : question?.empty === true || blank);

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

  async function deliver(uploaded: Attachments | undefined) {
    setSending(true);
    // The room shows the message at once; its draft comes back if it fails.
    drafts.set(room, { text: "", bots });
    try {
      await send(
        blank ? "" : body,
        question?.targets ?? (mentions?.direct ? mentions.bots : []),
        quoted?.state === "shown" ? quote : undefined,
        uploaded,
      );
    } catch {
      // The shell reports failures. Keep the draft for editing or retry.
      write(text);
      if (uploaded !== undefined) attachments.restore(chat, uploaded);
    } finally {
      setSending(false);
    }
  }

  async function submit() {
    if (disabled) return;
    if (!hasAttachments || uploads === undefined) {
      await deliver(undefined);
      return;
    }
    await attachments.send(chat, uploads, (uploaded) => {
      void deliver(uploaded);
      return true;
    });
  }

  const suggestChats = useChatSuggestions(chat);
  const field = useMessageField<Reference>({
    chat: room,
    text,
    onText: (next) => {
      setChoosing(null);
      setRefused(false);
      attachments.dismiss(chat);
      write(next);
      if (next.trim() !== "") onTyping?.();
    },
    busy: locked,
    suggest: (caret) => {
      if (open) return null;
      const chats = suggestChats(text, caret);
      if (chats !== null || !bots) return chats;
      const found = mentionSuggestions(text, caret, bots);
      return single && found !== null
        ? found.filter((target) => target !== "all")
        : found;
    },
    complete: (target, caret) =>
      isLinkedChat(target)
        ? completeChat(text, caret, target)
        : completeMention(text, caret, target, bots ?? []),
    nameOf: referenceName,
    onEnter: () => {
      void submit();
    },
  });
  const { options } = field;

  const attach = (chosen: readonly File[]) => {
    if (chosen.length === 0 || !attaches || locked) return;
    if (blocked !== null) {
      setRefused(true);
      return;
    }
    void attachments.add(chat, chosen, takesFiles);
    // Ready for a caption, or Enter.
    field.input.current?.focus();
  };
  // Behind the chat list or the settings it stays, but is not in sight.
  const listed = useRouteParam("chat") === "list" && !wide;
  const covered = useRouteParam("settings") !== null || listed;
  usePastedFiles(attaches && !locked && !covered, form, attach);

  useImperativeHandle(ref, () => ({
    focus: field.focus,
    canAttach: () => attaches && !locked,
    attach,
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

  const attachButton = attaches ? (
    <AttachButton
      takesFiles={takesFiles}
      disabled={locked}
      onFiles={attach}
      className="
        max-lg:mb-1
        max-lg:pointer-coarse:mb-0
      "
    />
  ) : null;
  const problem = attached.problem === null ? refusal : t(attached.problem);

  return (
    <form
      ref={form}
      aria-label={label}
      onSubmit={(event) => {
        event.preventDefault();
        field.settle();
        void submit();
      }}
      className={cn(
        `
          relative mx-auto w-full thread-width
          composer-narrow:composer-stacked
        `,
        hasAttachments && "composer-images",
      )}
    >
      <FieldBox
        bare={!attaches}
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
        <div
          data-slot="composer-content"
          className="flex flex-wrap items-end gap-x-1"
        >
          {hasAttachments ? (
            <>
              <AttachmentStrip
                images={images}
                files={files}
                sending={locked}
                className="composer-strip"
                onRemove={(id, keyboard) => {
                  attachments.remove(chat, id);
                  if (keyboard) field.input.current?.focus();
                }}
              />
              <p role="status" className="sr-only">
                {attached.sending
                  ? t("composer.attach.sending")
                  : attached.reading > 0
                    ? t("composer.attach.reading")
                    : null}
              </p>
            </>
          ) : null}
          {wide ? attachButton : null}
          <FieldInput
            field={field}
            text={text}
            participants={question === undefined ? undefined : bots}
            allMentions={!single}
            className={cn(
              hasAttachments
                ? "composer-narrow:composer-strip-field"
                : "composer-narrow:basis-full",
            )}
            aria-label={label}
            aria-describedby={hintId}
            aria-invalid={long}
            placeholder={label}
            autoComplete="off"
            // A truncated paste must still exceed the byte limit, not send a prefix.
            maxLength={MAX_POST_BYTES + 1}
            onPaste={(event) => {
              const pasted = pastedFiles(event.clipboardData);
              if (attaches && pasted.length > 0) {
                event.preventDefault();
                attach(pasted);
              }
            }}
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
            {wide ? null : attachButton}
            <SendButton
              shows={sending || attached.sending ? "sending" : "send"}
              disabled={disabled}
            />
          </div>
        </div>
      </FieldBox>
      <FieldOverlay>
        <FieldHint
          id={hintId}
          tone={
            long || problem !== null
              ? "problem"
              : multiple || (unknown && options === null)
                ? "note"
                : "quiet"
          }
          alert={long || problem !== null}
        >
          {long ? (
            t("people.tooLong")
          ) : problem !== null ? (
            <PlainText text={problem} strict />
          ) : multiple ? (
            t("people.field.oneBot")
          ) : unknown ? (
            t(single ? "people.field.chooseBot" : "people.field.chooseBotOrAll")
          ) : question && mentions ? (
            t(
              mentions.direct
                ? "people.field.asking"
                : "people.field.askingVisible",
              { bots: question.targets.map(mentions.title).join(", ") },
            )
          ) : (
            t(field.breaksLines ? "composer.hint.return" : "people.field.hint")
          )}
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
        ) : options && (mentions || options.some(isLinkedChat)) ? (
          <ReferenceSuggestions
            {...field.listProps}
            options={options}
            labelOf={(target) => {
              if (target === "all") return t("people.field.allBots");
              const bot = mentions?.bots.find((item) => item === target);
              return bot === undefined
                ? t("people.speaker.unknownBot")
                : (mentions?.title(bot) ?? bot.label);
            }}
          />
        ) : null}
      </FieldOverlay>
    </form>
  );
}
