import { AtSign, Paperclip, Users } from "lucide-react";
import {
  useCallback,
  useEffect,
  useEffectEvent,
  useId,
  useImperativeHandle,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
  type Ref,
  type RefObject,
  type SubmitEvent,
} from "react";

import type { Bot, Engine, ModelOverride, PendingSend } from "../connection";
import { t, type PlainKey } from "../../i18n";
import { haptic } from "../../ios";
import { useWide } from "../shell/useWide";
import {
  Button,
  cn,
  Input,
  modalOpen,
  useQuickActions,
  useWorkspaceShortcut,
} from "../../ui";
import { attachmentsOf } from "./attachments";
import { AttachmentStrip } from "./AttachmentStrip";
import { ChatContext, type ContextHandle } from "./ChatContext";
import {
  commandSuggestions,
  completeCommand,
  descriptions,
  isLocalCommand,
  type Command,
} from "./commands";
import {
  carryMentions,
  completeMention,
  isGuest,
  membersOf,
  mentionSuggestions,
  oneToOne,
  participantLabel,
  recipientsOf,
  shownMentions,
  unmentioned,
  wireText,
  type MentionTarget,
  type Participant,
} from "./mention";
import { MentionSuggestions, Suggestions } from "./MentionSuggestions";
import {
  FieldBox,
  FieldHint,
  FieldInput,
  FieldOverlay,
  FormattingButton,
  SendButton,
} from "./MessageField";
import {
  byteLength,
  MAX_MESSAGE_BYTES,
  parseAction,
  truncatedNote,
} from "./text";
import { ReplyQuote, type Quoted } from "./ReplyQuote";
import { useMessageField } from "./useMessageField";

/** Controls among the messages, which keep their own Escape. */
const CONTROL = "a, button, input, select, textarea, [contenteditable]";

/** Fields that take a paste themselves. */
const EDITABLE = "input, select, textarea, [contenteditable]";

/** The files of a paste, none when it is of text. */
function pastedFiles(data: DataTransfer | null): readonly File[] {
  // Text copied from a document brings a picture of itself.
  return data === null ||
    (data.types.includes("text/plain") && data.types.includes("text/html"))
    ? []
    : Array.from(data.files);
}

/**
 * Why sending is not possible right now, or null when it is. An open reply
 * never blocks: the engine runs a session's follow-ups after it, in order.
 */
function blocker(status: Engine["status"]): PlainKey | null {
  switch (status) {
    case "online":
      return null;
    case "connecting":
    case "pairing":
      return "composer.hint.connecting";
    case "offline":
      return "composer.hint.offline";
    case "suspended":
    case "replaced":
    case "unpaired":
      return "composer.hint.unpaired";
  }
}

/** Whether a suggestion is a command; the others are whom to mention. */
function isCommand(option: MentionTarget | Command): option is Command {
  return typeof option === "string" && option !== "all";
}

/** An unsent message as the field shows it. */
interface Draft {
  readonly sessionId: bigint;
  readonly text: string;
  /** The participants its mentions were written for. */
  readonly participants: readonly Participant[] | undefined;
  /** `Attached.sent` as it was written: another value means it is gone. */
  readonly sent: number;
}

/** Whether `draft` is the one chat `sessionId` has now. */
function isWritten(draft: Draft, sessionId: bigint, sent: number): boolean {
  return draft.sessionId === sessionId && draft.sent === sent;
}

/** What the field of chat `sessionId` shows, from `draft` or else `drafts`. */
function textOf(
  draft: Draft,
  sessionId: bigint,
  sent: number,
  participants: readonly Participant[] | undefined,
  drafts: ReadonlyMap<bigint, string> | undefined,
): string {
  return isWritten(draft, sessionId, sent)
    ? carryMentions(draft.text, draft.participants, participants)
    : shownMentions(drafts?.get(sessionId) ?? "", participants);
}

/** A message that goes back into the draft. */
export type Returned = Pick<
  PendingSend,
  "text" | "images" | "files" | "replyTo"
>;

/** What the conversation can do with the message field. */
export interface ComposerHandle {
  /**
   * Has the draft answer the message at `cursor` instead of any other, and
   * focuses the field. Does nothing while the draft's attachments are being
   * sent.
   */
  answer(cursor: bigint): void;
  /**
   * Puts a message that was not sent, or was taken back, before the draft,
   * its images and files and what it answers too, and focuses the field after
   * its text. False, with nothing changed, while the draft's attachments are
   * being sent.
   */
  restore(message: Returned): boolean;
  /**
   * Takes what `restore` put before the draft out of it again, and has it
   * answer `replyTo`, unless that text was changed since.
   */
  withdraw(given: {
    readonly message: Returned;
    readonly replyTo: bigint;
  }): void;
  /** Whether the draft takes images or files now. */
  canAttach(): boolean;
  /** Attaches what it can of `files` to the draft, if that takes any now. */
  attach(files: readonly File[]): void;
}

/**
 * The message field of a chat with bots, as every kind of chat has it
 * (useMessageField, MessageField.tsx), with what only bots take: images and
 * files, commands, a model, and Stop. Enter sends also while a reply is on its way:
 * the engine answers follow-ups after it, in order. A press on Send or Stop
 * leaves focus, and with it the on-screen keyboard, where it was. The draft
 * is kept until the engine accepts the message, and belongs to one session.
 * The main button is Stop while an AI turn is open and nothing is entered,
 * neither text nor an attachment, and Send otherwise; Enter in the field never
 * stops. Escape stops too, whatever the draft, which it keeps: from the
 * field, the messages (`log`), or with nothing focused, unless an input
 * method or something open takes it. With no reply to stop, Escape in the
 * field lets go of the message the draft answers (`replyTo`), which shows over
 * the text until it is sent, also without any. On a phone, a group's buttons take a row
 * under the field, as do a direct chat's on the smallest ones. The message is
 * sent as typed, Markdown included. On a narrow screen the chat's model,
 * effort, and Fast choices and its context sit right under the field; from
 * `lg` up the choices are in the chat's header, and the context beside Send.
 * In a group chat, "Mention a participant" addresses the draft to one more of
 * its bots, or everyone with `@all`, keeping the mentions already there;
 * without a mention it goes to the lead, which can bring in others. A group's
 * bots, and the account's other bots a draft names as guests in any chat,
 * answer with their own saved choices, so the row under the field is empty,
 * as tall as in a direct chat, unless the one bot the draft goes to has no
 * model set up.
 * A node command to several cannot be sent, as it would run once per bot.
 * Typing or editing a leading `@`, also after earlier mentions, lists the
 * participants not mentioned yet that match it, then everyone, then the
 * guests. In a group, a mention of no one only keeps the message from being
 * sent; in a direct chat it is text, and lists nothing. A mention in the
 * field never shows an ID; one the engine knows only by ID becomes that in
 * the message sent and in `drafts`.
 * A leading slash offers commands in the same list. Enter, Tab or a press
 * fills in the command without sending. A complete local command instead
 * opens its controls on Enter.
 * With `onStep`, Tab and Shift+Tab step through the bots instead of moving
 * focus, unless suggestions or the formatting tools are open. Escape, when
 * nothing else takes it, gives Tab back until the field is typed in or
 * focused again, so the keyboard is never held in the field.
 * Stop ends every reply of the open batch, and says so while several are
 * open. Unsent drafts
 * outlive the chat in `drafts`, one per session, for as long as the page.
 * To an engine that takes them, images and files (see `identify`) chosen,
 * pasted, or dropped anywhere on the chat (`attach`) stand above the field
 * until they are removed or sent, with text or alone. They are uploaded on
 * Send, which goes on in another chat; meanwhile the draft is fixed, and a
 * failure keeps all of it. A node command takes none.
 * While `held`, another text is written elsewhere: the field shows that in
 * place of the draft, which comes back afterwards, and takes nothing.
 * With `onSend`, the draft of a chat that does not exist yet goes there
 * instead of to the engine. While `sending` the field is empty and fixed; the
 * draft is back in it afterwards, unless it was sent.
 * `large`, on a narrow screen, gives the field a row of its own and room to
 * write, and problems a line of their own above it, clear of what stands
 * above the form.
 */
export function Composer({
  ref,
  engine,
  bot,
  name = bot.name,
  participants,
  drafts,
  replyTo = 0n,
  quoted,
  onReply,
  turn,
  replies = 1,
  model,
  modelRow = false,
  contextAccounts,
  override,
  onRecipient,
  onStep,
  autoFocus = false,
  unsent = false,
  large = false,
  compact = false,
  onSend,
  sending = false,
  held,
  visible = true,
  log,
}: {
  readonly ref?: Ref<ComposerHandle>;
  readonly engine: Engine;
  /** The direct chat's bot, or the lead of a group, with the chat's session. */
  readonly bot: Bot;
  /** What the field is labelled to message: the bot, or the group's title. */
  readonly name?: string;
  /**
   * Whom the draft can mention, `bot` first (see `participantsOf`); without
   * them an `@` is text.
   */
  readonly participants?: readonly Participant[] | undefined;
  /**
   * Unsent drafts by session, as they would be sent, kept above the chat
   * for this page only, with their images and files (`attachmentsOf`). One
   * with those alone is an empty text.
   */
  readonly drafts?: Map<bigint, string> | undefined;
  /** The cursor of the message the draft answers, 0 for none. */
  readonly replyTo?: bigint;
  /** That message. */
  readonly quoted?: Quoted | undefined;
  /**
   * Changes what the draft answers, also once it was sent from here while
   * another chat shows. Without it, it answers none.
   */
  readonly onReply?: ((cursor: bigint) => void) | undefined;
  /**
   * An open AI turn of the session, or 0 when there is none to stop. Stop
   * ends it and every other reply open with it.
   */
  readonly turn: bigint;
  /** How many replies are open at once, all of which Stop ends. */
  readonly replies?: number;
  /**
   * Below `lg`, the model, effort, and Fast choices of a direct chat, shown
   * under the field, or the way to set a model up, if any. Hidden from a
   * draft to several bots. A wide chat has them in its header.
   */
  readonly model?: ReactNode;
  /** The row of `model` keeps its place while there is nothing in it. */
  readonly modelRow?: boolean;
  /** Only for an existing direct chat. Null until its AI choices are known. */
  readonly contextAccounts?: ReadonlyMap<number, string> | null | undefined;
  /**
   * What a message asks for instead of the bot's saved first step; never
   * given in a group, and never sent with a message that names a guest.
   */
  readonly override?: ModelOverride | undefined;
  /**
   * Told the ID of the bot the draft is to whenever it changes: the one its
   * leading mention names, else `bot`; null while it is to several.
   */
  readonly onRecipient?: ((id: number | null) => void) | undefined;
  /**
   * Changes the bot a new chat is to, to the next (1) or previous (-1) one.
   * Without it Tab moves focus, as in any field.
   */
  readonly onStep?: ((by: 1 | -1) => void) | undefined;
  /** Focuses the field as it appears, for a chat just created to write in. */
  readonly autoFocus?: boolean;
  /** The draft it opens with was refused by the engine: the field says so. */
  readonly unsent?: boolean;
  /** Room for a first message, in a pane with no messages above. */
  readonly large?: boolean;
  /** The quick window's text-only field, without attachment or mention buttons. */
  readonly compact?: boolean;
  /** Takes the message, with its override, instead of the engine. */
  readonly onSend?:
    ((text: string, override: ModelOverride | undefined) => void) | undefined;
  /** `onSend` is still at work: the draft can be neither edited nor sent. */
  readonly sending?: boolean;
  /** Why the field cannot be used now, said in it. */
  readonly held?: string | undefined;
  /** Whether the chat is in sight; out of it, Escape stops nothing. */
  readonly visible?: boolean;
  /** The chat's messages, from where Escape stops a reply too. */
  readonly log?: RefObject<HTMLElement | null>;
}) {
  const wide = useWide();
  const hintId = useId();
  const context = useRef<ContextHandle>(null);
  const form = useRef<HTMLFormElement>(null);
  const chooser = useRef<HTMLInputElement>(null);
  /** Send, or Stop in its place. */
  const mainButton = useRef<HTMLButtonElement>(null);
  // A group's participants to mention, in a menu under its button.
  const mentions = useQuickActions();
  // Stands in for `drafts`, to which the attachments belong.
  const [ownDrafts] = useState(() => new Map<bigint, string>());
  const attachments = attachmentsOf(drafts ?? ownDrafts);
  const attached = useSyncExternalStore(attachments.subscribe, () =>
    attachments.get(bot.sessionId),
  );
  const { images, files, sent } = attached;
  const hasAttachments = images.length + files.length > 0;
  const takesImages = !compact && engine.uploadImage !== undefined;
  const takesFiles = !compact && engine.uploadFile !== undefined;
  const attaches = takesImages || takesFiles;
  const working = sending || attached.sending;
  const busy = working || held !== undefined;
  // The message shows above already, but its draft is kept until it is sent.
  const handed = (sending && onSend !== undefined) || held !== undefined;
  const showsAttachments = hasAttachments && !handed;
  const [draft, setDraft] = useState<Draft>(() => ({
    sessionId: bot.sessionId,
    // Design preview only: the first bot starts with a multi-line draft.
    text: shownMentions(
      drafts?.get(bot.sessionId) ??
        (import.meta.env.DEV &&
        window.location.hash === "#design-preview-app" &&
        bot.sessionId === 1n
          ? "Keep the last two versions.\nSummarize the backup for us.\nLeave the originals in place."
          : ""),
      participants,
    ),
    participants,
    sent,
  }));
  const write = (next: string) => {
    setDraft({ sessionId: bot.sessionId, text: next, participants, sent });
  };
  const [failed, setFailed] = useState(unsent);
  // The draft changed: why it was not sent no longer shows.
  const clearProblem = useCallback(() => {
    setFailed(false);
    attachments.dismiss(bot.sessionId);
  }, [attachments, bot.sessionId]);
  // The turn a stop was requested for; it is not asked for again.
  const [stopping, setStopping] = useState(0n);
  const group = participants !== undefined && !oneToOne(participants);
  const text = textOf(draft, bot.sessionId, sent, participants, drafts);
  // The engine refuses an answer to a message that is gone.
  const answers = quoted?.state === "gone" ? 0n : replyTo;
  // What the engine gets, and so what its limits apply to.
  const message = wireText(text, participants);
  const written = isWritten(draft, bot.sessionId, sent);
  // The draft outlives the chat: switching away and back finds it again.
  useEffect(() => {
    // Text not written here came from `drafts`.
    if (drafts === undefined || (!written && message !== "")) {
      return;
    }
    if (message === "" && !hasAttachments) {
      drafts.delete(bot.sessionId);
    } else {
      drafts.set(bot.sessionId, message);
    }
  }, [drafts, written, bot.sessionId, message, hasAttachments]);
  const bytes = byteLength(message);
  const tooLong = bytes > MAX_MESSAGE_BYTES;
  // The engine rejects NUL characters; say so instead of a vague failure.
  const hasNul = text.includes("\0");
  // Who the message goes to; null in a group for a mention of no one, which
  // is not an error while it is being typed, but cannot be sent.
  const recipients =
    participants === undefined
      ? undefined
      : recipientsOf(message, participants);
  const several = (recipients?.length ?? 0) > 1;
  // Guests answer with their saved models, so the engine takes no choice.
  const guests = recipients?.some(isGuest) === true;
  const choice = guests ? undefined : override;
  const contextShown = contextAccounts !== undefined && !guests;
  const modelShown =
    !several && ((model !== null && model !== undefined) || contextShown);
  // On a phone, a group's buttons take a row of their own under the field,
  // which stands in for the model's while that one is empty.
  const stacked = group && !large && !compact;
  const buttonRow = stacked && !modelShown;
  const direct = !group && !large;
  // On touch phones with the field beside its actions, leave the field
  // room by reserving the last touch target of the model row for Attach.
  const attachBelow = attaches && direct && (modelShown || modelRow);
  // Before the next paint, so the way to set a model up is the addressed
  // bot's; an unfinished mention leaves the lead's.
  const recipientId = recipients?.[0]?.id ?? bot.id;
  useLayoutEffect(() => {
    onRecipient?.(several ? null : recipientId);
  }, [onRecipient, several, recipientId]);
  const unknownMention = recipients === null;
  const trimmed = message.trim();
  const local =
    contextAccounts !== undefined && isLocalCommand(trimmed) ? trimmed : null;
  // A node command runs once, by one bot: the lead when it names none.
  const action = parseAction(unmentioned(message, participants)) !== null;
  const command = (several || hasAttachments) && (local !== null || action);
  const sharedCommand = several && command;
  const attachedCommand = hasAttachments && command;
  const refused: PlainKey | null =
    images.length > 0 && !takesImages
      ? "composer.hint.noImages"
      : files.length > 0 && !takesFiles
        ? "composer.hint.noFiles"
        : null;
  const invalid = tooLong || hasNul;
  const blocked = blocker(engine.status);
  const canSend =
    blocked === null &&
    !busy &&
    attached.reading === 0 &&
    !invalid &&
    !unknownMention &&
    !command &&
    refused === null &&
    (trimmed !== "" || hasAttachments);
  // Anything entered, or a file still being read, keeps the button Send, also
  // while it cannot be sent.
  const showsStop =
    turn > 0n &&
    (held !== undefined ||
      (trimmed === "" && !hasAttachments && attached.reading === 0));
  const canStop = turn > 0n && stopping !== turn && engine.status === "online";
  const cut = truncatedNote(files);
  const refusal: PlainKey | null = hasNul
    ? "composer.hint.nul"
    : (attached.problem ??
      (failed
        ? "composer.send.failed"
        : (refused ??
          (unknownMention
            ? "composer.hint.unknownMention"
            : sharedCommand
              ? "composer.hint.commandShared"
              : attachedCommand
                ? "composer.hint.commandAttached"
                : blocked))));
  const hint = tooLong
    ? t("composer.hint.tooLong", {
        bytes: String(bytes),
        max: String(MAX_MESSAGE_BYTES),
      })
    : refusal !== null
      ? t(refusal)
      : (cut ?? t("composer.hint.keys"));
  // About attachments, where focus need not be in the field it describes.
  const alerting = !invalid && attached.problem !== null;
  const field = useMessageField<MentionTarget | Command>({
    chat: bot.sessionId,
    text,
    onText: (next) => {
      write(next);
      clearProblem();
    },
    busy,
    suggest: (caret, composing) => {
      const commands =
        caret === text.length &&
        !composing &&
        !hasAttachments &&
        attached.reading === 0 &&
        !several &&
        !unknownMention &&
        local === null
          ? commandSuggestions(
              text,
              participants,
              contextAccounts !== undefined,
            )
          : null;
      return (
        commands ??
        (participants === undefined
          ? null
          : mentionSuggestions(text, caret, participants))
      );
    },
    // Only in direct chats for a possible command or mention.
    follows: (written, caret) =>
      group ||
      (caret === written.length && /^[ \t]*\//u.test(written)) ||
      (participants !== undefined && /^\p{White_Space}*@/u.test(written)),
    initial: (options) => options.findIndex((option) => option !== "all"),
    tabPicks: isCommand,
    complete: (target, caret) => {
      if (isCommand(target)) {
        const next = completeCommand(text, target);
        return { text: next, caret: next.length };
      }
      return participants === undefined
        ? { text, caret }
        : completeMention(text, caret, target, participants);
    },
    nameOf: (target) =>
      typeof target === "string" ? target : target.id.toString(),
    onEnter: () => {
      send();
    },
    onStep,
  });
  const { options } = field;
  const commands =
    options !== null && options.length > 0 && options.every(isCommand)
      ? options
      : null;
  const targets =
    options === null || commands !== null
      ? null
      : options.filter((option): option is MentionTarget => !isCommand(option));
  // Problems show. The keyboard hint, and waiting for the engine that the
  // connection strip at the top already shows, stay for assistive technology.
  const quiet =
    held !== undefined ||
    (!invalid && !failed && !command && refused === null && !alerting);

  /** Puts a text before the draft and the caret after it, unless fixed. */
  const prepend = (textBefore: string): boolean => {
    if (busy) {
      return false;
    }
    field.edit(textBefore + text, textBefore.length);
    return true;
  };

  const attach = (chosen: readonly File[]) => {
    if (chosen.length === 0 || !attaches || busy) {
      return;
    }
    setFailed(false);
    void attachments.add(bot.sessionId, chosen, takesFiles);
    // Ready for a caption, or Enter.
    field.input.current?.focus();
  };
  // Outside of any field, a paste is for the chat in sight.
  const onPagePaste = useEffectEvent((event: ClipboardEvent) => {
    const { target } = event;
    if (
      event.defaultPrevented ||
      !(target instanceof Element) ||
      target.closest(EDITABLE) !== null ||
      (target !== document.body &&
        form.current?.closest("section")?.contains(target) !== true) ||
      modalOpen()
    ) {
      return;
    }
    const pasted = pastedFiles(event.clipboardData);
    if (attaches && pasted.length > 0) {
      event.preventDefault();
      attach(pasted);
    }
  });
  useEffect(() => {
    if (!visible) {
      return;
    }
    const listener = (event: ClipboardEvent) => {
      onPagePaste(event);
    };
    window.addEventListener("paste", listener);
    return () => {
      window.removeEventListener("paste", listener);
    };
  }, [visible]);

  useImperativeHandle(ref, () => ({
    answer(cursor) {
      if (!busy) {
        onReply?.(cursor);
        field.focus();
      }
    },
    restore({
      text: returned,
      images: pictures,
      files: originals = [],
      replyTo: answered = 0n,
    }) {
      const restored = prepend(
        shownMentions(returned, participants) +
          (returned === "" || text === "" ? "" : "\n\n"),
      );
      if (restored && pictures.length + originals.length > 0) {
        attachments.restore(bot.sessionId, {
          images: pictures,
          files: originals,
        });
      }
      if (restored && answered !== 0n) {
        onReply?.(answered);
      }
      return restored;
    },
    withdraw({ message, replyTo: before }) {
      const given = shownMentions(message.text, participants);
      const whole = text === given;
      if (
        busy ||
        (given !== "" && !whole && !text.startsWith(`${given}\n\n`))
      ) {
        return;
      }
      if (given !== "") {
        write(whole ? "" : text.slice(given.length + 2));
      }
      const { images: pictures, files: originals = [] } = message;
      attachments.withdraw(bot.sessionId, {
        images: pictures,
        files: originals,
      });
      onReply?.(before);
    },
    canAttach: () => attaches && !busy,
    attach,
  }));

  // Everyone comes last, so a quick pick never reaches the whole group.
  const mentionActions = (list: readonly Participant[]) =>
    [...list, ...(list.length > 1 ? (["all"] as const) : [])].map((target) => ({
      label: participantLabel(target, bot.id),
      icon: target === "all" ? Users : AtSign,
      onSelect: () => {
        field.pick(target);
      },
    }));

  const send = () => {
    if (!canSend) {
      return;
    }
    if (local !== null) {
      context.current?.show(local);
      setFailed(false);
      write("");
      field.closeTools();
      return;
    }
    const { sessionId } = bot;
    // Beside attachments, blank text is none.
    const body = hasAttachments && message.trim() === "" ? "" : message;
    if (onSend !== undefined) {
      field.closeTools();
      onSend(body, choice);
      return;
    }
    if (hasAttachments) {
      setFailed(false);
      field.closeTools();
      void attachments.send(sessionId, engine, (uploaded) => {
        const taken =
          answers === 0n
            ? engine.send(sessionId, body, choice, uploaded)
            : engine.send(sessionId, body, choice, uploaded, answers);
        if (taken) {
          haptic("impact");
          onReply?.(0n);
        }
        return taken;
      });
      return;
    }
    const accepted =
      answers !== 0n
        ? engine.send(bot.sessionId, message, choice, undefined, answers)
        : choice === undefined
          ? engine.send(bot.sessionId, message)
          : engine.send(bot.sessionId, message, choice);
    setFailed(!accepted);
    if (accepted) {
      haptic("impact");
      write("");
      onReply?.(0n);
      field.closeTools();
    }
  };
  const stop = () => {
    setStopping(turn);
    void engine.cancel(bot.sessionId, turn).then((accepted) => {
      if (!accepted) {
        setStopping(0n);
      }
    });
  };
  useWorkspaceShortcut("stop", visible && canStop ? stop : null);
  const onEscape = useEffectEvent((event: globalThis.KeyboardEvent) => {
    const { target } = event;
    if (
      event.key !== "Escape" ||
      event.repeat ||
      event.altKey ||
      event.ctrlKey ||
      event.metaKey ||
      event.shiftKey ||
      event.defaultPrevented ||
      field.keeps(event) ||
      !(target instanceof Element)
    ) {
      return;
    }
    const ours =
      target === document.body ||
      target === field.input.current ||
      target === mainButton.current ||
      (log?.current?.contains(target) === true &&
        target.closest(CONTROL) === null);
    if (!ours || modalOpen()) {
      return;
    }
    if (canStop) {
      event.preventDefault();
      stop();
    } else if (target === field.input.current) {
      event.preventDefault();
      onReply?.(0n);
    }
  });
  // Last, on the window: whatever Escape closes or cancels handles it before.
  const escapes = visible && (canStop || replyTo !== 0n);
  useEffect(() => {
    if (!escapes) {
      return;
    }
    const listener = (event: globalThis.KeyboardEvent) => {
      onEscape(event);
    };
    window.addEventListener("keydown", listener);
    return () => {
      window.removeEventListener("keydown", listener);
    };
  }, [escapes]);
  const onSubmit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    // A press on Send leaves focus in the field, where an input method may
    // still compose the last syllable.
    field.settle();
    send();
  };
  const attachLabel = t(
    takesFiles ? "composer.attach.files" : "composer.attach.images",
  );
  const attachButton = attaches ? (
    <>
      <Input
        ref={chooser}
        type="file"
        // Any text file may be code, whatever its name.
        accept={takesFiles ? undefined : "image/*"}
        multiple
        hidden
        onChange={(event) => {
          const input = event.currentTarget;
          attach(Array.from(input.files ?? []));
          // The same file can be chosen again once removed.
          input.value = "";
        }}
      />
      <Button
        size="icon"
        variant="ghost"
        aria-label={attachLabel}
        title={attachLabel}
        disabled={busy}
        onMouseDown={(event) => {
          event.preventDefault();
        }}
        onClick={() => {
          chooser.current?.click();
        }}
        className={cn(
          `
            max-lg:mb-1
            max-lg:pointer-coarse:mb-0
          `,
          attachBelow &&
            `
              composer-beside:absolute composer-beside:right-0
              composer-beside:bottom-0
            `,
        )}
      >
        <Paperclip aria-hidden="true" className="size-4" />
      </Button>
    </>
  ) : null;

  const contextMeter = contextShown ? (
    <ChatContext
      key={`${String(bot.sessionId)}:${String(override?.accountId)}`}
      ref={context}
      engineKey={engine.key}
      sessionId={bot.sessionId}
      bot={bot.name}
      pin={override?.accountId}
      accounts={contextAccounts}
      replying={turn !== 0n}
      events={engine.events}
    />
  ) : null;

  const problem = (
    <FieldHint
      id={hintId}
      tone={!quiet ? "problem" : hint === cut ? "note" : "quiet"}
      alert={alerting}
      inline={large}
    >
      {hint}
      {onStep === undefined || alerting ? null : (
        <span className="sr-only"> {t("composer.hint.tab")}</span>
      )}
    </FieldHint>
  );

  return (
    <form
      ref={form}
      aria-label={t("composer.fieldFor", { name })}
      onSubmit={onSubmit}
      className={cn(
        `
          relative mx-auto flex w-full thread-width flex-col gap-2
          chat-flat:flex-row chat-flat:flex-wrap chat-flat:items-end
        `,
        showsAttachments && "composer-images",
        held !== undefined && !showsStop && "opacity-50",
        stacked && modelShown && "pointer-coarse:max-sm:composer-stacked",
        direct && "composer-narrow:composer-stacked",
      )}
    >
      {large ? problem : null}
      <FieldBox
        bare={!attaches}
        compact={compact}
        quote={
          replyTo === 0n || handed ? undefined : (
            <ReplyQuote
              to
              quoted={quoted ?? { state: "loading" }}
              onRemove={
                busy
                  ? undefined
                  : () => {
                      onReply?.(0n);
                    }
              }
              className="rounded-xl"
            />
          )
        }
      >
        {/* On a phone, a group's buttons would leave the field narrow, as a
            direct chat's do on the smallest ones, so they take a row of
            their own under it. A group's stands in for the empty one of the
            model, spaced to put the field where a direct chat has it. The
            attachments have the line over the field, or on a very short
            screen a place beside it. */}
        <div
          className={cn(
            `flex flex-wrap items-end gap-x-1`,
            buttonRow &&
              "pointer-coarse:max-sm:gap-y-1 pointer-coarse:max-sm:pt-1",
          )}
        >
          {showsAttachments ? (
            <>
              <AttachmentStrip
                images={images}
                files={files}
                sending={busy}
                className={cn(
                  large
                    ? `
                      mb-1 w-full shrink-0
                      new-chat-row:mb-0 new-chat-row:w-1/3
                    `
                    : "composer-strip",
                )}
                onRemove={(id, keyboard) => {
                  setFailed(false);
                  attachments.remove(bot.sessionId, id);
                  if (keyboard) {
                    field.input.current?.focus();
                  }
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
            text={handed ? "" : text}
            participants={participants}
            literal={action}
            large={large}
            compact={compact}
            aria-label={t("composer.field")}
            aria-describedby={hintId}
            aria-invalid={invalid && held === undefined}
            autoFocus={autoFocus}
            placeholder={held ?? t("composer.fieldFor", { name })}
            maxLength={MAX_MESSAGE_BYTES + text.length - message.length}
            onPaste={(event) => {
              const pasted = pastedFiles(event.clipboardData);
              if (attaches && pasted.length > 0) {
                event.preventDefault();
                attach(pasted);
              }
            }}
            className={cn(
              large
                ? `
                  basis-full
                  new-chat-row:basis-0
                `
                : stacked
                  ? showsAttachments
                    ? "pointer-coarse:max-sm:composer-strip-field"
                    : "pointer-coarse:max-sm:basis-full"
                  : showsAttachments
                    ? "composer-narrow:composer-strip-field"
                    : "composer-narrow:basis-full",
            )}
          />
          <div
            className={cn(
              `
                flex items-end gap-2
                lg:gap-1
                pointer-coarse:gap-1
              `,
              large
                ? `
                  grow
                  new-chat-row:grow-0
                `
                : stacked
                  ? "pointer-coarse:max-sm:grow"
                  : "composer-narrow:grow",
            )}
          >
            {compact ? null : <FormattingButton field={field} />}
            {group && !compact ? (
              <Button
                size="icon"
                variant="ghost"
                aria-label={t("composer.mention")}
                title={t("composer.mention")}
                aria-haspopup="menu"
                disabled={held !== undefined}
                onClick={(event) => {
                  mentions.open(event, () =>
                    mentionActions(membersOf(participants) ?? []),
                  );
                }}
                className="
                  max-lg:mb-1
                  max-lg:pointer-coarse:mb-0
                "
              >
                <AtSign aria-hidden="true" className="size-4" />
              </Button>
            ) : null}
            {wide ? null : attachButton}
            {wide && modelShown ? contextMeter : null}
            <SendButton
              ref={mainButton}
              compact={compact}
              label={t(
                showsStop
                  ? replies > 1
                    ? "composer.stop.all"
                    : "composer.stop"
                  : "composer.send",
              )}
              shows={
                showsStop
                  ? "stop"
                  : hasAttachments && working
                    ? "sending"
                    : "send"
              }
              disabled={showsStop ? !canStop : !canSend}
              onClick={
                showsStop
                  ? (event) => {
                      // Nor does the second click of a double click on Send.
                      if (event.detail < 2) {
                        stop();
                      }
                    }
                  : undefined
              }
            />
          </div>
        </div>
      </FieldBox>
      {wide ? null : modelShown ? (
        <div
          className={cn(
            `
              relative -mt-1 flex min-h-12 min-w-0 items-center
              chat-flat:mb-1 chat-flat:basis-1/2
            `,
            attachBelow && "composer-beside:mr-12",
          )}
        >
          {model}
          {contextMeter}
        </div>
      ) : modelRow ? (
        // As tall as the choices, so the field stays put when they show, and
        // is in the same place in a group, which has none.
        <div
          data-slot="model-row"
          aria-hidden="true"
          className={cn(
            `
              -mt-1 h-12
              chat-flat:hidden
            `,
            buttonRow && "pointer-coarse:max-sm:hidden",
          )}
        />
      ) : null}
      <FieldOverlay>
        {large ? null : problem}
        {commands !== null ? (
          <Suggestions<Command>
            {...field.listProps}
            name={t("composer.command.list")}
            options={commands}
            labelOf={(verb) => verb}
            descriptionOf={(verb) => t(descriptions[verb])}
          />
        ) : targets !== null ? (
          <MentionSuggestions
            {...field.listProps}
            name={t(
              group ? "composer.mention.participants" : "composer.mention.bots",
            )}
            options={targets}
            labelOf={(target) =>
              participantLabel(target, group ? bot.id : null)
            }
          />
        ) : null}
      </FieldOverlay>
      {group ? mentions.menu : null}
    </form>
  );
}
