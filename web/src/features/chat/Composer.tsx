import {
  ArrowUp,
  AtSign,
  ImagePlus,
  LoaderCircle,
  Square,
  Type,
  Users,
} from "lucide-react";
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
  type KeyboardEvent,
  type ReactNode,
  type Ref,
  type RefObject,
  type SubmitEvent,
} from "react";
import { flushSync } from "react-dom";

import type { Bot, Engine, ModelOverride, PendingSend } from "../connection";
import { haptic } from "../../ios";
import {
  Button,
  cn,
  composes,
  Input,
  modalOpen,
  Textarea,
  useQuickActions,
  type Anchor,
} from "../../ui";
import { attachmentsOf, IMAGE_TYPES } from "./attachments";
import { AttachmentStrip } from "./AttachmentStrip";
import { ChatContext, type ContextHandle } from "./ChatContext";
import {
  commandSuggestions,
  completeCommand,
  descriptions,
  isLocalCommand,
  type Command,
} from "./commands";
import { blockquote, format, type Format } from "./format";
import { FormatTools, shortcutFormat } from "./FormatTools";
import {
  carryMentions,
  completeMention,
  isGuest,
  membersOf,
  mentionSuggestions,
  oneToOne,
  recipientsOf,
  shownMentions,
  unmentioned,
  wireText,
  type MentionTarget,
  type Participant,
} from "./mention";
import { MentionBackdrop } from "./MentionBackdrop";
import { MentionSuggestions, Suggestions } from "./MentionSuggestions";
import { byteLength, MAX_MESSAGE_BYTES, parseAction } from "./text";
import { useFileDrop } from "./useFileDrop";

/**
 * Whether the user agent is desktop macOS, not iOS or iPadOS.
 */
function isDesktopMac(): boolean {
  if (navigator.maxTouchPoints > 1) {
    return false;
  }
  return (
    /Macintosh|Mac OS X/u.test(navigator.userAgent) &&
    !/iPhone|iPad|iPod/u.test(navigator.userAgent)
  );
}

/** How long Safari's confirming Enter can follow compositionend. */
const CONFIRM_WINDOW_MS = 100;

/** Controls among the messages, which keep their own Escape. */
const CONTROL = "a, button, input, select, textarea, [contenteditable]";

/**
 * Why sending is not possible right now, or null when it is. An open reply
 * never blocks: the engine runs a session's follow-ups after it, in order.
 */
function blocker(status: Engine["status"]): string | null {
  switch (status) {
    case "online":
      return null;
    case "connecting":
    case "pairing":
      return "Connecting to the engine…";
    case "offline":
      return "Offline. You can send once the engine reconnects.";
    case "suspended":
    case "replaced":
    case "unpaired":
      return "Pair this device to send messages.";
  }
}

/**
 * How `target` is listed to mention: everyone as `@all`, and a participant
 * by its label, with "(lead)" for the `lead` of a group.
 */
function participantLabel(target: MentionTarget, lead: number | null): string {
  if (target === "all") {
    return "Everyone (@all)";
  }
  return target.id === lead ? `${target.label} (lead)` : target.label;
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

/** What the conversation can do with the message field. */
export interface ComposerHandle {
  /**
   * Puts `text` as a blockquote and a blank line before the draft, in full,
   * and focuses the field after it. Nothing is sent; a long quote shows the
   * size limit. Does nothing while the draft's images are being sent.
   */
  quote(text: string): void;
  /**
   * Puts a message that was not sent back before the draft, its images too,
   * and focuses the field after its text. False, with nothing changed, while
   * the draft's images are being sent.
   */
  restore(message: Pick<PendingSend, "text" | "images">): boolean;
}

/**
 * Message field and its main button. Enter sends and Shift+Enter adds a line,
 * also while a reply is on its way: the engine answers follow-ups after it,
 * in order. An on-screen keyboard labels its Enter key Send. An Enter that
 * confirms an input method's composition only confirms it, Safari's
 * included. A press on Send or Stop leaves focus, and with it the on-screen
 * keyboard, where it was. The draft is kept until the engine accepts the
 * message, and belongs to one session. The main button is Stop while an AI
 * turn is open and nothing is entered, neither text nor an image, and Send
 * otherwise; Enter in the field never stops. Escape stops too, whatever the
 * draft, which it keeps: from the field, the messages (`log`), or with
 * nothing focused, unless an input method or something open takes it. On a
 * phone, a group's buttons take a row under the field, as do a direct
 * chat's on the smallest ones. Ctrl or Command
 * with B or I, and the formatting tools, put Markdown into the draft, which
 * is sent as typed. The tools open just above
 * the field: at the pointer on a right-click in the field, which keeps its
 * selection, and at its start on Shift+F10, the ContextMenu key, or a
 * Formatting button shown on touch screens only; Shift+right-click and a
 * touch long-press keep the browser's own menu. Any edit to the draft
 * closes them. The chat's model, effort, and Fast choices sit right under
 * the field. In a group chat, "Mention a participant" addresses the draft
 * to one more of its bots, or everyone with `@all`, keeping the mentions
 * already there; without a mention it goes to the lead, which can bring in
 * others. A group's bots, and the account's other bots a draft names as
 * guests in any chat, answer with their own saved choices, so the row
 * under the field is empty, as tall as in a direct chat, unless the one bot
 * the draft goes to has no model set up.
 * A node command to several cannot be sent, as it would run once per bot.
 * Typing or editing a leading `@`, also after earlier mentions, lists the
 * participants not mentioned yet that match it, then everyone, then the
 * guests, just above the field, focus staying in the field: the arrow keys
 * choose, Enter or a press puts the mention in, and Escape, a press outside,
 * or the formatting tools close the list until the next edit. In a group, a
 * mention of no one only keeps the message from being sent; in a direct chat
 * it is text, and lists nothing. Each valid mention is highlighted in the
 * field. A mention there never shows an ID; one the engine knows only by ID
 * becomes that in the message sent and in `drafts`.
 * A leading slash offers commands in the same list. Enter, Tab or a press
 * fills in the command without sending. A complete local command instead
 * opens its controls on Enter.
 * Stop ends every reply of the open batch, and says so while several are
 * open. Unsent drafts
 * outlive the chat in `drafts`, one per session, for as long as the page.
 * To an engine that takes images, JPEG and PNG files chosen, pasted into the
 * field, or dropped on the form stand above it until they are removed or
 * sent, with text or alone. They are uploaded on Send, which goes on in
 * another chat; meanwhile the draft is fixed, and a failure keeps all of it.
 * A node command takes none.
 * With `onSend`, the draft of a chat that does not exist yet goes there
 * instead of to the engine. While `sending` the field is empty and fixed; the
 * draft is back in it afterwards, unless it was sent.
 * `large` gives the field a row of its own and room to write, and problems a
 * line of their own above it, clear of what stands above the form.
 */
export function Composer({
  ref,
  engine,
  bot,
  name = bot.name,
  participants,
  drafts,
  turn,
  replies = 1,
  model,
  modelRow = false,
  contextAccounts,
  override,
  onRecipient,
  autoFocus = false,
  unsent = false,
  large = false,
  onSend,
  sending = false,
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
   * for this page only, with their images (`attachmentsOf`). One with images
   * alone is an empty text.
   */
  readonly drafts?: Map<bigint, string> | undefined;
  /**
   * An open AI turn of the session, or 0 when there is none to stop. Stop
   * ends it and every other reply open with it.
   */
  readonly turn: bigint;
  /** How many replies are open at once, all of which Stop ends. */
  readonly replies?: number;
  /**
   * The model, effort, and Fast choices of a direct chat, shown under the
   * field, or the way to set a model up, if any. Hidden from a draft to
   * several bots.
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
   * Told the ID of the bot the draft is to whenever it changes: in a group,
   * the first participant its leading mentions name, else the lead (`bot`).
   */
  readonly onRecipient?: ((id: number) => void) | undefined;
  /** Focuses the field as it appears, for a chat just created to write in. */
  readonly autoFocus?: boolean;
  /** The draft it opens with was refused by the engine: the field says so. */
  readonly unsent?: boolean;
  /** Room for a first message, in a pane with no messages above. */
  readonly large?: boolean;
  /** Takes the message, with its override, instead of the engine. */
  readonly onSend?:
    ((text: string, override: ModelOverride | undefined) => void) | undefined;
  /** `onSend` is still at work: the draft can be neither edited nor sent. */
  readonly sending?: boolean;
  /** Whether the chat is in sight; out of it, Escape stops nothing. */
  readonly visible?: boolean;
  /** The chat's messages, from where Escape stops a reply too. */
  readonly log?: RefObject<HTMLElement | null>;
}) {
  const hintId = useId();
  const fieldId = useId();
  const toolsId = useId();
  const listId = useId();
  const field = useRef<HTMLTextAreaElement>(null);
  const context = useRef<ContextHandle>(null);
  const chooser = useRef<HTMLInputElement>(null);
  /** Send, or Stop in its place. */
  const mainButton = useRef<HTMLButtonElement>(null);
  /** The kind of pointer that last pressed the field. */
  const pointer = useRef("");
  /**
   * Safari may report compositionend before the Enter keydown that confirmed
   * it. Chromium can report the confirming Enter as composing, followed by a
   * normal Enter keydown or only its keyup. A normal keydown may follow an
   * Escape the input method took, at `escapedAt`, just as closely.
   */
  const composition = useRef({
    active: false,
    keyed: false,
    endedAt: Number.NEGATIVE_INFINITY,
    pendingSession: null as bigint | null,
    escapedAt: Number.NEGATIVE_INFINITY,
  });
  // A group's participants to mention, in a menu under its button.
  const mentions = useQuickActions();
  // Stands in for `drafts`, to which the images belong.
  const [ownDrafts] = useState(() => new Map<bigint, string>());
  const attachments = attachmentsOf(drafts ?? ownDrafts);
  const attached = useSyncExternalStore(attachments.subscribe, () =>
    attachments.get(bot.sessionId),
  );
  const { images, sent } = attached;
  const hasImages = images.length > 0;
  const takesImages = engine.uploadImage !== undefined;
  const busy = sending || attached.sending;
  // The message shows above already, but its draft is kept until it is sent.
  const handed = sending && onSend !== undefined;
  const showsImages = hasImages && !handed;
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
  // The open formatting tools; they belong to one session's draft.
  const [tools, setTools] = useState<{
    readonly sessionId: bigint;
    readonly anchor: Anchor;
    readonly keyboard: boolean;
  } | null>(null);
  const closeTools = () => {
    setTools(null);
  };
  const openTools = (anchor: Anchor, keyboard: boolean) => {
    setTools({ sessionId: bot.sessionId, anchor, keyboard });
  };
  const toolsOpen = tools?.sessionId === bot.sessionId;
  // Where the caret is in the focused field and which suggestion is active.
  const [composing, setComposing] = useState(false);
  const [cursor, setCursor] = useState<{
    readonly sessionId: bigint;
    readonly at: number;
    /** Null until one is chosen: the first that is not everyone. */
    readonly active: number | null;
  } | null>(null);
  // Escape closed the suggestions; the next edit opens them again.
  const [dismissed, setDismissed] = useState(false);
  const group = participants !== undefined && !oneToOne(participants);
  // Only follow the caret in direct chats for a possible command or mention.
  const follow = (input: HTMLTextAreaElement) => {
    const at = input.selectionStart;
    if (
      !group &&
      (at !== input.value.length || !/^[ \t]*\//u.test(input.value)) &&
      (participants === undefined || !/^\p{White_Space}*@/u.test(input.value))
    ) {
      setCursor(null);
      return;
    }
    setCursor((current) =>
      current?.sessionId === bot.sessionId && current.at === at
        ? current
        : { sessionId: bot.sessionId, at, active: null },
    );
  };

  const text = textOf(draft, bot.sessionId, sent, participants, drafts);
  // What the engine gets, and so what its limits apply to.
  const message = wireText(text, participants);
  const written = isWritten(draft, bot.sessionId, sent);
  // The draft outlives the chat: switching away and back finds it again.
  useEffect(() => {
    // Text not written here came from `drafts`.
    if (drafts === undefined || (!written && message !== "")) {
      return;
    }
    if (message === "" && !hasImages) {
      drafts.delete(bot.sessionId);
    } else {
      drafts.set(bot.sessionId, message);
    }
  }, [drafts, written, bot.sessionId, message, hasImages]);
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
  const stacked = group && !large;
  const buttonRow = stacked && !modelShown;
  const direct = !group && !large;
  // On touch phones with the field beside its actions, leave the field
  // room by reserving the last touch target of the model row for Attach.
  const attachBelow = takesImages && direct && (modelShown || modelRow);
  // Before the next paint, so the way to set a model up is the addressed
  // bot's; an unfinished mention leaves the lead's.
  const recipientId = recipients?.[0]?.id ?? bot.id;
  useLayoutEffect(() => {
    onRecipient?.(recipientId);
  }, [onRecipient, recipientId]);
  const unknownMention = recipients === null;
  const trimmed = message.trim();
  const local =
    contextAccounts !== undefined && isLocalCommand(trimmed) ? trimmed : null;
  // A node command runs once, by one bot: the lead when it names none.
  const command =
    (several || hasImages) &&
    (local !== null ||
      parseAction(unmentioned(message, participants)) !== null);
  const sharedCommand = several && command;
  const imageCommand = hasImages && command;
  const refusedImages = hasImages && !takesImages;
  const invalid = tooLong || hasNul;
  const blocked = blocker(engine.status);
  const canSend =
    blocked === null &&
    !busy &&
    attached.reading === 0 &&
    !invalid &&
    !unknownMention &&
    !command &&
    !refusedImages &&
    (trimmed !== "" || hasImages);
  // Anything entered, or an image still being read, keeps the button Send,
  // also while it cannot be sent.
  const showsStop =
    turn > 0n && trimmed === "" && !hasImages && attached.reading === 0;
  const canStop = turn > 0n && stopping !== turn && engine.status === "online";
  const hint = tooLong
    ? `Too long: ${bytes.toString()} of ${MAX_MESSAGE_BYTES.toString()} bytes.`
    : hasNul
      ? "Remove the NUL character (U+0000) to send."
      : (attached.problem ??
        (failed
          ? "Not sent. Check the connection and try again."
          : refusedImages
            ? "This engine takes no images. Remove them to send."
            : unknownMention
              ? "Start with @ and a bot's name, or @all to send."
              : sharedCommand
                ? "A command goes to one participant. Mention only one."
                : imageCommand
                  ? "A command takes no images. Remove them or the command."
                  : (blocked ??
                    (participants === undefined
                      ? "Enter to send, Shift+Enter for a new line."
                      : "Enter to send, Shift+Enter for a new line. The lead answers and can bring in others."))));
  // About images, where focus need not be in the field it describes.
  const alerting = hint === attached.problem;
  const suggesting =
    cursor?.sessionId === bot.sessionId && !dismissed && !toolsOpen && !busy;
  const commands =
    suggesting &&
    cursor.at === text.length &&
    !composing &&
    !hasImages &&
    attached.reading === 0 &&
    !several &&
    !unknownMention &&
    local === null
      ? commandSuggestions(text, participants, contextAccounts !== undefined)
      : null;
  const targets =
    suggesting && commands === null && participants !== undefined
      ? mentionSuggestions(text, cursor.at, participants)
      : null;
  const suggestions = commands ?? targets;
  const active =
    suggestions === null || cursor === null
      ? -1
      : Math.min(
          cursor.active ??
            Math.max(
              0,
              suggestions.findIndex((option) => option !== "all"),
            ),
          suggestions.length - 1,
        );
  const activeOption = suggestions?.[active];
  const optionId = (target: MentionTarget | Command) =>
    `${listId}-${typeof target === "string" ? target : target.id.toString()}`;
  // Focus left the field and the suggestions.
  const closeSuggestions = () => {
    setCursor(null);
    setDismissed(false);
  };
  // Problems show. The keyboard hint, and waiting for the engine that the
  // connection strip at the top already shows, stay for assistive technology.
  const quiet = !invalid && !failed && !command && !refusedImages && !alerting;

  useImperativeHandle(ref, () => {
    /** Puts text before the draft and the caret after it, unless fixed. */
    const prepend = (textBefore: (draft: string) => string): boolean => {
      const { sending: fixed, sent: now } = attachments.get(bot.sessionId);
      if (fixed) {
        return false;
      }
      let caret = 0;
      // Committed now, so the caret can be placed in the new text.
      flushSync(() => {
        setDraft((current) => {
          const old = textOf(current, bot.sessionId, now, participants, drafts);
          const prefix = textBefore(old);
          caret = prefix.length;
          return {
            sessionId: bot.sessionId,
            text: prefix + old,
            participants,
            sent: now,
          };
        });
        clearProblem();
        setTools(null);
      });
      field.current?.focus();
      field.current?.setSelectionRange(caret, caret);
      return true;
    };
    return {
      // Quoted first, so a quote never becomes part of a command in the draft.
      quote(quoted) {
        prepend(() => blockquote(quoted));
      },
      restore({ text: returned, images: pictures }) {
        const restored = prepend(
          (old) =>
            shownMentions(returned, participants) +
            (returned === "" || old === "" ? "" : "\n\n"),
        );
        if (restored && pictures.length > 0) {
          attachments.restore(bot.sessionId, pictures);
        }
        return restored;
      },
    };
  }, [attachments, bot.sessionId, clearProblem, drafts, participants]);

  // A completion edits the draft and places the caret without submitting.
  const complete = (next: string, caret: number) => {
    flushSync(() => {
      write(next);
      clearProblem();
      setTools(null);
      setCursor({ sessionId: bot.sessionId, at: caret, active: null });
      setDismissed(false);
    });
    field.current?.focus();
    field.current?.setSelectionRange(caret, caret);
  };
  const pick = (target: MentionTarget | Command) => {
    if (busy) {
      return;
    }
    if (typeof target === "string" && target !== "all") {
      const next = completeCommand(text, target);
      complete(next, next.length);
    } else if (participants !== undefined) {
      const next = completeMention(
        text,
        field.current?.selectionStart ?? 0,
        target,
        participants,
      );
      complete(next.text, next.caret);
    }
  };
  const listProps = {
    id: listId,
    controls: fieldId,
    active,
    optionId,
    onActive: (index: number) => {
      setCursor((current) =>
        current === null ? null : { ...current, active: index },
      );
    },
    onPick: pick,
    onDismiss: () => {
      setDismissed(true);
    },
    onClose: closeSuggestions,
  };
  // Everyone comes last, so a quick pick never reaches the whole group.
  const mentionActions = (list: readonly Participant[]) =>
    [...list, ...(list.length > 1 ? (["all"] as const) : [])].map((target) => ({
      label: participantLabel(target, bot.id),
      icon: target === "all" ? Users : AtSign,
      onSelect: () => {
        pick(target);
      },
    }));

  const attach = (files: readonly File[]) => {
    if (files.length === 0 || !takesImages || busy) {
      return;
    }
    setFailed(false);
    void attachments.add(bot.sessionId, files);
    // Ready for a caption, or Enter.
    field.current?.focus();
  };
  const drop = useFileDrop(takesImages && !busy, attach);

  const send = () => {
    if (!canSend) {
      return;
    }
    if (local !== null) {
      context.current?.show(local);
      setFailed(false);
      write("");
      setTools(null);
      return;
    }
    const { sessionId } = bot;
    const { uploadImage } = engine;
    // Beside images, blank text is none.
    const body = hasImages && message.trim() === "" ? "" : message;
    if (onSend !== undefined) {
      setTools(null);
      onSend(body, choice);
      return;
    }
    if (hasImages && uploadImage !== undefined) {
      setFailed(false);
      setTools(null);
      void attachments.send(sessionId, uploadImage, (ids) => {
        const taken = engine.send(sessionId, body, choice, ids, images);
        if (taken) {
          haptic("impact");
        }
        return taken;
      });
      return;
    }
    const accepted =
      choice === undefined
        ? engine.send(bot.sessionId, message)
        : engine.send(bot.sessionId, message, choice);
    setFailed(!accepted);
    if (accepted) {
      haptic("impact");
      write("");
      setTools(null);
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
      composes(event) ||
      composition.current.active ||
      event.timeStamp - composition.current.escapedAt < CONFIRM_WINDOW_MS ||
      toolsOpen ||
      !(target instanceof Element)
    ) {
      return;
    }
    const ours =
      target === document.body ||
      target === field.current ||
      target === mainButton.current ||
      (log?.current?.contains(target) === true &&
        target.closest(CONTROL) === null);
    if (ours && !modalOpen()) {
      event.preventDefault();
      stop();
    }
  });
  // Last, on the window: whatever Escape closes or cancels handles it before.
  const escapeStops = visible && canStop;
  useEffect(() => {
    if (!escapeStops) {
      return;
    }
    const listener = (event: globalThis.KeyboardEvent) => {
      onEscape(event);
    };
    window.addEventListener("keydown", listener);
    return () => {
      window.removeEventListener("keydown", listener);
    };
  }, [escapeStops]);
  const onSubmit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    composition.current.pendingSession = null;
    // A press on Send leaves focus in the field, where an input method may
    // still compose the last syllable; committed first, it cannot come back
    // into the cleared field.
    const input = field.current;
    if (
      composition.current.active &&
      input !== null &&
      document.activeElement === input
    ) {
      input.blur();
      input.focus({ preventScroll: true });
      composition.current.keyed = false;
      composition.current.endedAt = Number.NEGATIVE_INFINITY;
      composition.current.pendingSession = null;
    }
    send();
  };
  // The text and selection change together, so the caret lands in the new
  // text and the field keeps focus. The tools close, as after any edit.
  const applyFormat = (kind: Format) => {
    setTools(null);
    const input = field.current;
    if (input === null || busy) {
      return;
    }
    const next = format(
      { text, start: input.selectionStart, end: input.selectionEnd },
      kind,
    );
    if (next.text !== text) {
      flushSync(() => {
        write(next.text);
        clearProblem();
      });
    }
    input.focus();
    input.setSelectionRange(next.start, next.end);
  };
  const activateEnter = () => {
    if (activeOption !== undefined) {
      pick(activeOption);
    } else {
      send();
    }
  };
  const onKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    const ime = composition.current;
    const composingKey = event.nativeEvent.isComposing;
    ime.pendingSession =
      ime.active &&
      composingKey &&
      event.key === "Enter" &&
      !event.shiftKey &&
      !event.repeat
        ? bot.sessionId
        : null;
    if (composingKey) {
      ime.keyed = true;
    }
    const confirming = event.timeStamp - ime.endedAt < CONFIRM_WINDOW_MS;
    ime.endedAt = Number.NEGATIVE_INFINITY;
    const imeKey = composes(event.nativeEvent);
    if (event.key === "Escape" && (confirming || imeKey)) {
      ime.escapedAt = event.timeStamp;
    }
    if (
      event.key === "ContextMenu" ||
      (event.key === "F10" && event.shiftKey)
    ) {
      event.preventDefault();
      openTools(event.currentTarget.getBoundingClientRect(), true);
      return;
    }
    if (event.key === "Escape" && toolsOpen) {
      event.preventDefault();
      event.stopPropagation();
      closeTools();
      return;
    }
    const shortcut = shortcutFormat(event);
    if (shortcut !== null) {
      event.preventDefault();
      // Held down, it formats once instead of toggling back and forth.
      if (!event.repeat) {
        applyFormat(shortcut);
      }
      return;
    }
    // Never take a key from an input method's composition.
    if (imeKey || ime.active) {
      return;
    }
    if (suggestions !== null) {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        setDismissed(true);
        return;
      }
      const count = suggestions.length;
      const plain =
        !event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey;
      if (commands !== null && plain && event.key === "Tab") {
        event.preventDefault();
        if (!event.repeat && activeOption !== undefined) {
          pick(activeOption);
        }
        return;
      }
      if (
        count > 0 &&
        plain &&
        (event.key === "ArrowDown" || event.key === "ArrowUp")
      ) {
        event.preventDefault();
        const step = event.key === "ArrowDown" ? 1 : count - 1;
        listProps.onActive((active + step) % count);
        return;
      }
    }
    // Enter that confirms the input method's text only confirms it, without
    // a new line; the next Enter sends.
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      if (!confirming && !event.repeat) {
        activateEnter();
      }
    }
  };

  const problem = (
    // An element of its own for an alert, or it would not be announced.
    <p
      key={alerting ? "alert" : "hint"}
      id={hintId}
      role={alerting ? "alert" : undefined}
      className={cn(
        `
          text-base wrap-anywhere text-destructive
          lg:text-xs
        `,
        large
          ? "w-full px-1"
          : "mb-2 max-w-full rounded-xl bg-surface-raised px-3 py-1 shadow-sm",
        quiet && "sr-only",
      )}
    >
      {hint}
    </p>
  );

  return (
    <form
      aria-label={`Message ${name}`}
      onSubmit={onSubmit}
      {...drop.bind}
      className={cn(
        `
          relative mx-auto flex w-full thread-width flex-col gap-2
          chat-flat:flex-row chat-flat:flex-wrap chat-flat:items-end
        `,
        showsImages && "composer-images",
        stacked && modelShown && "pointer-coarse:max-sm:composer-stacked",
        direct && "composer-narrow:composer-stacked",
      )}
    >
      {large ? problem : null}
      <div
        className={cn(
          `
            rounded-2xl bg-input py-2 pr-2 pl-3
            has-aria-invalid:inset-ring-2
            has-aria-invalid:inset-ring-destructive
            pointer-coarse:py-1 pointer-coarse:pr-1
            chat-flat:min-w-0 chat-flat:flex-1
          `,
          drop.over
            ? "outline-2 outline-offset-2 outline-field-ring"
            : "composer-focus",
        )}
      >
        {/* On a phone, a group's buttons would leave the field narrow, as a
            direct chat's do on the smallest ones, so they take a row of
            their own under it. A group's stands in for the empty one of the
            model, spaced to put the field where a direct chat has it. The
            images have the line over the field, or on a very short screen a
            place beside it. */}
        <div
          className={cn(
            `
              flex flex-wrap items-end gap-x-1
              lg:gap-x-2
            `,
            buttonRow &&
              "pointer-coarse:max-sm:gap-y-1 pointer-coarse:max-sm:pt-1",
          )}
        >
          {showsImages ? (
            <>
              <AttachmentStrip
                images={images}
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
                    field.current?.focus();
                  }
                }}
              />
              <p role="status" className="sr-only">
                {attached.sending ? "Sending images…" : null}
              </p>
            </>
          ) : null}
          {/* The highlight of a valid mention lies under the field's own
              text, which stays a native field for typing and input methods. */}
          <div
            className={cn(
              "relative min-w-0 flex-1",
              large
                ? `
                  basis-full
                  new-chat-row:basis-0
                `
                : stacked
                  ? showsImages
                    ? "pointer-coarse:max-sm:composer-strip-field"
                    : "pointer-coarse:max-sm:basis-full"
                  : showsImages
                    ? "composer-narrow:composer-strip-field"
                    : "composer-narrow:basis-full",
            )}
          >
            {participants === undefined ? null : (
              <MentionBackdrop
                text={handed ? "" : text}
                participants={participants}
                field={field}
              />
            )}
            <Textarea
              ref={field}
              id={fieldId}
              className={cn(
                `
                  relative w-full composer-placeholder bg-transparent px-1
                  focus-visible:outline-none
                  aria-invalid:inset-ring-transparent
                  max-lg:text-lg
                `,
                large ? "composer-field-large" : "composer-field",
              )}
              data-workspace-shortcuts=""
              aria-label="Message"
              aria-describedby={hintId}
              aria-autocomplete="list"
              aria-controls={
                suggestions === null || suggestions.length === 0
                  ? undefined
                  : listId
              }
              aria-activedescendant={
                activeOption === undefined ? undefined : optionId(activeOption)
              }
              data-chat-composer=""
              autoFocus={autoFocus}
              readOnly={busy}
              aria-invalid={invalid}
              placeholder={`Message ${name}`}
              rows={large ? 3 : 1}
              maxLength={MAX_MESSAGE_BYTES + text.length - message.length}
              enterKeyHint="send"
              value={handed ? "" : text}
              onCompositionStart={() => {
                setComposing(true);
                const ime = composition.current;
                ime.active = true;
                ime.keyed = false;
                ime.endedAt = Number.NEGATIVE_INFINITY;
                ime.pendingSession = null;
              }}
              onCompositionEnd={(event) => {
                setComposing(false);
                const ime = composition.current;
                ime.active = false;
                const macHangul =
                  isDesktopMac() && /\p{Script=Hangul}/u.test(event.data);
                if (!macHangul) {
                  ime.pendingSession = null;
                }
                ime.endedAt =
                  ime.keyed || macHangul
                    ? Number.NEGATIVE_INFINITY
                    : event.timeStamp;
              }}
              onKeyUp={(event) => {
                const ime = composition.current;
                const pendingSession = ime.pendingSession;
                ime.keyed = false;
                ime.endedAt = Number.NEGATIVE_INFINITY;
                ime.pendingSession = null;
                ime.escapedAt = Number.NEGATIVE_INFINITY;
                if (
                  !ime.active &&
                  event.key === "Enter" &&
                  !event.shiftKey &&
                  pendingSession === bot.sessionId
                ) {
                  activateEnter();
                }
              }}
              onChange={(event) => {
                write(event.currentTarget.value);
                clearProblem();
                setTools(null);
                setDismissed(false);
                follow(event.currentTarget);
              }}
              onSelect={(event) => {
                follow(event.currentTarget);
              }}
              onFocus={(event) => {
                follow(event.currentTarget);
              }}
              onKeyDown={onKeyDown}
              onPaste={(event) => {
                const { files, types } = event.clipboardData;
                // Text copied from a document brings a picture of itself.
                const rich =
                  types.includes("text/plain") && types.includes("text/html");
                if (takesImages && files.length > 0 && !rich) {
                  event.preventDefault();
                  attach(Array.from(files));
                }
              }}
              onPointerDown={(event) => {
                pointer.current = event.pointerType;
              }}
              onMouseDown={(event) => {
                // A right press keeps the selection for the tools to format;
                // without one, the caret goes where the press lands.
                const input = event.currentTarget;
                if (
                  event.button === 2 &&
                  !event.shiftKey &&
                  input.selectionStart !== input.selectionEnd
                ) {
                  event.preventDefault();
                }
              }}
              onContextMenu={(event) => {
                // Shift and a touch long-press keep the browser's menu.
                if (event.shiftKey || pointer.current === "touch") {
                  return;
                }
                event.preventDefault();
                const input = event.currentTarget;
                input.focus({ preventScroll: true });
                // Above the whole field, so the selection stays in view.
                const { top, bottom } = input.getBoundingClientRect();
                const x = event.clientX;
                openTools({ left: x, right: x, top, bottom }, false);
              }}
              onBlur={(event) => {
                setComposing(false);
                composition.current.active = false;
                composition.current.keyed = false;
                composition.current.endedAt = Number.NEGATIVE_INFINITY;
                composition.current.pendingSession = null;
                const next = event.relatedTarget;
                // Focus may move into the suggestions, to scroll them.
                if (
                  next === null ||
                  document.getElementById(listId)?.contains(next) !== true
                ) {
                  closeSuggestions();
                }
                if (
                  next === null ||
                  document.getElementById(toolsId)?.contains(next) !== true
                ) {
                  closeTools();
                }
              }}
            />
          </div>
          {toolsOpen ? (
            <FormatTools
              id={toolsId}
              controls={fieldId}
              anchor={tools.anchor}
              keyboard={tools.keyboard}
              onFormat={applyFormat}
              onClose={closeTools}
            />
          ) : null}
          <div
            className={cn(
              `
                flex items-end gap-2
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
            {/* Touch screens have no right-click; a long-press keeps the
                system's selection controls. */}
            <Button
              size="icon"
              variant="ghost"
              aria-label="Formatting"
              aria-expanded={toolsOpen}
              aria-controls={toolsOpen ? toolsId : undefined}
              onMouseDown={(event) => {
                // Keep focus, and with it the selection, in the field.
                event.preventDefault();
              }}
              onClick={(event) => {
                if (toolsOpen) {
                  closeTools();
                } else {
                  const input = field.current;
                  if (input !== null) {
                    openTools(
                      input.getBoundingClientRect(),
                      event.detail === 0,
                    );
                  }
                }
              }}
              className="
                hidden
                pointer-coarse:inline-flex
              "
            >
              <Type aria-hidden="true" className="size-4" />
            </Button>
            {participants === undefined ? null : (
              <Button
                size="icon"
                variant="ghost"
                aria-label="Mention a participant"
                title="Mention a participant"
                aria-haspopup="menu"
                onClick={(event) => {
                  mentions.open(event, () =>
                    mentionActions(membersOf(participants) ?? []),
                  );
                }}
                className="
                  mb-1
                  pointer-coarse:mb-0
                "
              >
                <AtSign aria-hidden="true" className="size-4" />
              </Button>
            )}
            {takesImages ? (
              <>
                <Input
                  ref={chooser}
                  type="file"
                  accept={IMAGE_TYPES}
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
                  aria-label="Attach images"
                  title="Attach images"
                  disabled={busy}
                  onMouseDown={(event) => {
                    event.preventDefault();
                  }}
                  onClick={() => {
                    chooser.current?.click();
                  }}
                  className={cn(
                    `
                      mb-1
                      pointer-coarse:mb-0
                    `,
                    attachBelow &&
                      `
                        composer-beside:absolute composer-beside:right-0
                        composer-beside:bottom-0
                      `,
                  )}
                >
                  <ImagePlus aria-hidden="true" className="size-4" />
                </Button>
              </>
            ) : null}
            {/* Level with the last line. One element for Send and Stop, so
                it keeps its place, and a keyboard's focus, as it changes. A
                press keeps focus, and the on-screen keyboard, where it was. */}
            <Button
              ref={mainButton}
              type={showsStop ? "button" : "submit"}
              size="icon"
              aria-label={
                showsStop
                  ? replies > 1
                    ? "Stop all replies"
                    : "Stop the reply"
                  : "Send message"
              }
              disabled={showsStop ? !canStop : !canSend}
              onMouseDown={(event) => {
                event.preventDefault();
              }}
              onKeyDown={(event) => {
                // Enter held down on Send must not go on to press Stop.
                if (event.key === "Enter" && event.repeat) {
                  event.preventDefault();
                }
              }}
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
              className="
                mb-1 ml-auto
                pointer-coarse:mb-0
              "
            >
              {showsStop ? (
                <Square aria-hidden="true" className="size-4 fill-current" />
              ) : hasImages && busy ? (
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
        </div>
      </div>
      {modelShown ? (
        <div
          className={cn(
            `
              -mt-1 flex min-w-0 items-center
              max-lg:relative max-lg:min-h-12
              lg:h-8 lg:px-1
              lg:pointer-coarse:h-12
              chat-flat:mb-1 chat-flat:basis-1/2
            `,
            attachBelow && "composer-beside:mr-12",
          )}
        >
          {model}
          {contextAccounts !== undefined ? (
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
          ) : null}
        </div>
      ) : modelRow ? (
        // As tall as the choices, so the field stays put when they show, and
        // is in the same place in a group, which has none.
        <div
          data-slot="model-row"
          aria-hidden="true"
          className={cn(
            `
              -mt-1 h-8
              max-lg:h-12
              pointer-coarse:h-12
              chat-flat:hidden
            `,
            buttonRow && "pointer-coarse:max-sm:hidden",
          )}
        />
      ) : null}
      {/* A problem floats just above the field, over the end of the log, so
          the field never moves when one comes or goes: this zero-height strip
          at the top of the form stacks it upward from there. */}
      <div
        className="
          absolute inset-x-0 top-0 z-sticky flex h-0 flex-col-reverse
          items-start
        "
      >
        {large ? null : problem}
        {commands !== null ? (
          <Suggestions<Command>
            {...listProps}
            name="Commands"
            options={commands}
            labelOf={(verb) => verb}
            descriptionOf={(verb) => descriptions[verb]}
          />
        ) : targets !== null ? (
          <MentionSuggestions
            {...listProps}
            name={group ? "Participants" : "Bots"}
            options={targets}
            labelOf={(target) =>
              participantLabel(target, group ? bot.id : null)
            }
          />
        ) : null}
      </div>
      {group ? mentions.menu : null}
    </form>
  );
}
