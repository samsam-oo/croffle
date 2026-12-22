import { ArrowUp, AtSign, Square, Type, Users } from "lucide-react";
import {
  useCallback,
  useEffect,
  useId,
  useImperativeHandle,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
  type Ref,
  type SubmitEvent,
} from "react";
import { flushSync } from "react-dom";

import type { Bot, Engine, ModelOverride } from "../connection";
import { Button, cn, Textarea, useQuickActions, type Anchor } from "../../ui";
import { blockquote, format, type Format } from "./format";
import { FormatTools, shortcutFormat } from "./FormatTools";
import {
  carryMentions,
  completeMention,
  mentionSuggestions,
  recipientsOf,
  shownMentions,
  unmentioned,
  wireText,
  type MentionTarget,
  type Participant,
} from "./mention";
import { MentionBackdrop } from "./MentionBackdrop";
import { MentionSuggestions } from "./MentionSuggestions";
import { byteLength, MAX_MESSAGE_BYTES, parseAction } from "./text";

/**
 * How soon after a composition ends Safari's keydown of the key that ended
 * it arrives, in milliseconds: the same press, well under any second one.
 */
const CONFIRM_WINDOW_MS = 100;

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
    case "unpaired":
      return "Pair this device to send messages.";
  }
}

/**
 * How `target` is listed to mention: everyone as `@all`, and a participant
 * by its label, with "(lead)" for the lead.
 */
function participantLabel(target: MentionTarget, lead: number): string {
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
}

/** What the field of chat `sessionId` shows, from `draft` or else `drafts`. */
function textOf(
  draft: Draft,
  sessionId: bigint,
  participants: readonly Participant[] | undefined,
  drafts: ReadonlyMap<bigint, string> | undefined,
): string {
  return draft.sessionId === sessionId
    ? carryMentions(draft.text, draft.participants, participants)
    : shownMentions(drafts?.get(sessionId) ?? "", participants);
}

/** What the conversation can do with the message field. */
export interface ComposerHandle {
  /**
   * Puts `text` as a blockquote and a blank line before the draft, in full,
   * and focuses the field after it. Nothing is sent; a long quote shows the
   * size limit.
   */
  quote(text: string): void;
}

/**
 * Message field and send button. Enter sends and Shift+Enter adds a line,
 * also while a reply is on its way: the engine answers follow-ups after it,
 * in order. An on-screen keyboard labels its Enter key Send. An Enter that
 * confirms an input method's composition only confirms it, Safari's
 * included. A press on Send or Stop leaves focus, and with it the on-screen
 * keyboard, where it was. The draft is kept until the engine accepts the
 * message, and belongs to one session. While an AI turn is open, a Stop
 * button sits beside Send; on a phone, a group's buttons take a row under
 * the field. Ctrl or Command with B or I, and the formatting tools, put
 * Markdown into the draft, which is sent as typed. The tools open just above
 * the field: at the pointer on a right-click in the field, which keeps its
 * selection, and at its start on Shift+F10, the ContextMenu key, or a
 * Formatting button shown on touch screens only; Shift+right-click and a
 * touch long-press keep the browser's own menu. Any edit to the draft
 * closes them. The chat's model, effort, and Fast choices sit right under
 * the field. In a group chat, "Mention a participant" addresses the draft
 * to one more of its bots, or everyone with `@all`, keeping the mentions
 * already there; without a mention it goes to the lead, which can bring in
 * others. The choices under the field are those of the bot it goes to.
 * Addressed to several, who all answer at once, each bot answers with its
 * own saved choices, so none are sent and nothing shows under the field.
 * A node command to several cannot be sent, as it would run once per bot.
 * Typing or editing a leading `@`, also after earlier mentions, lists the
 * participants not mentioned yet that match it, then everyone, just above
 * the field, focus staying in the field: the arrow keys choose, Enter or a
 * press puts the mention in, and Escape, a press outside, or the formatting
 * tools close the list until the next edit. A mention of no participant only
 * keeps the message from being sent; each valid mention is highlighted in
 * the field. A mention there never shows an ID; one the engine knows only
 * by ID becomes that in the message sent and in `drafts`.
 * Stop ends every reply of the open batch, and says so while several are
 * open. Unsent drafts
 * outlive the chat in `drafts`, one per session, for as long as the page.
 * With `onSend`, the draft of a chat that does not exist yet goes there
 * instead of to the engine, and stays in the field, fixed while `sending`.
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
  modelLoading = false,
  override,
  onRecipient,
  autoFocus = false,
  unsent = false,
  large = false,
  onSend,
  sending = false,
}: {
  readonly ref?: Ref<ComposerHandle>;
  readonly engine: Engine;
  /** The direct chat's bot, or the lead of a group, with the chat's session. */
  readonly bot: Bot;
  /** What the field is labelled to message: the bot, or the group's title. */
  readonly name?: string;
  /** A group chat's bots, the lead (`bot`) first; absent in a direct chat. */
  readonly participants?: readonly Participant[] | undefined;
  /**
   * Unsent drafts by session, as they would be sent, kept above the chat
   * for this page only.
   */
  readonly drafts?: Map<bigint, string> | undefined;
  /**
   * An open AI turn of the session, or 0 when there is none to stop. Stop
   * ends it and every other reply open with it.
   */
  readonly turn: bigint;
  /** How many replies are open at once, all of which Stop ends. */
  readonly replies?: number;
  /** The model, effort, and Fast choices shown under the field, if any. */
  readonly model?: ReactNode;
  /** Those choices are not known yet: their row keeps its place meanwhile. */
  readonly modelLoading?: boolean;
  /**
   * What a message to one bot asks for instead of its saved first step;
   * never sent with a group message to several.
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
}) {
  const hintId = useId();
  const fieldId = useId();
  const toolsId = useId();
  const listId = useId();
  const field = useRef<HTMLTextAreaElement>(null);
  /** The kind of pointer that last pressed the field. */
  const pointer = useRef("");
  /**
   * The input method, for Enter. Chrome and Firefox mark the keydown that
   * ends a composition as composing (Chrome then sends a real Enter for
   * Korean); Safari ends the composition first, so that keydown does not
   * look composing. `keyed`: a composing keydown came since the last keyup;
   * `endedAt`: when a composition ended without one, kept for the next key
   * only and only within `CONFIRM_WINDOW_MS`, so a later Enter (after a tap
   * ended the composition, say) still sends.
   */
  const composition = useRef({
    active: false,
    keyed: false,
    endedAt: Number.NEGATIVE_INFINITY,
  });
  // A group's participants to mention, in a menu under its button.
  const mentions = useQuickActions();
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
  }));
  const write = (next: string) => {
    setDraft({ sessionId: bot.sessionId, text: next, participants });
  };
  const [failed, setFailed] = useState(unsent);
  // The turn a stop was requested for; Stop stays disabled until it ends.
  const [stopping, setStopping] = useState(0n);
  // The open formatting tools; they belong to one session's draft.
  const [tools, setTools] = useState<{
    readonly sessionId: bigint;
    readonly anchor: Anchor;
    readonly keyboard: boolean;
  } | null>(null);
  const closeTools = useCallback(() => {
    setTools(null);
  }, []);
  const openTools = (anchor: Anchor, keyboard: boolean) => {
    setTools({ sessionId: bot.sessionId, anchor, keyboard });
  };
  const toolsOpen = tools?.sessionId === bot.sessionId;
  // In a group, where the caret is in the focused field and which mention
  // suggestion is active; null while the field is not focused.
  const [cursor, setCursor] = useState<{
    readonly sessionId: bigint;
    readonly at: number;
    readonly active: number;
  } | null>(null);
  // Escape closed the suggestions; the next edit opens them again.
  const [dismissed, setDismissed] = useState(false);
  // Only a group follows the caret, so a direct chat never renders for it;
  // the same caret keeps the active suggestion.
  const follow = (input: HTMLTextAreaElement) => {
    if (participants === undefined) {
      return;
    }
    const at = input.selectionStart;
    setCursor((current) =>
      current?.sessionId === bot.sessionId && current.at === at
        ? current
        : { sessionId: bot.sessionId, at, active: 0 },
    );
  };

  const text = textOf(draft, bot.sessionId, participants, drafts);
  // What the engine gets, and so what its limits apply to.
  const message = wireText(text, participants);
  const written = draft.sessionId === bot.sessionId;
  // The draft outlives the chat: switching away and back finds it again.
  useEffect(() => {
    if (drafts === undefined || !written) {
      return;
    }
    if (message === "") {
      drafts.delete(bot.sessionId);
    } else {
      drafts.set(bot.sessionId, message);
    }
  }, [drafts, written, bot.sessionId, message]);
  const bytes = byteLength(message);
  const tooLong = bytes > MAX_MESSAGE_BYTES;
  // The engine rejects NUL characters; say so instead of a vague failure.
  const hasNul = text.includes("\0");
  // In a group, who the message goes to; null for a mention of no one, which
  // is not an error while it is being typed, but cannot be sent.
  const recipients =
    participants === undefined
      ? undefined
      : recipientsOf(message, participants);
  const several = (recipients?.length ?? 0) > 1;
  // Before the next paint or key, so the model shown and sent is the
  // addressed bot's; an unfinished mention leaves the lead's.
  const recipientId = recipients?.[0]?.id ?? bot.id;
  useLayoutEffect(() => {
    onRecipient?.(recipientId);
  }, [onRecipient, recipientId]);
  const unknownMention = recipients === null;
  // A node command runs once, by one bot: the lead when it names none.
  const sharedCommand =
    several && parseAction(unmentioned(message, participants)) !== null;
  const invalid = tooLong || hasNul;
  const blocked = blocker(engine.status);
  const canSend =
    blocked === null &&
    !sending &&
    !invalid &&
    !unknownMention &&
    !sharedCommand &&
    text.trim() !== "";
  const hint = tooLong
    ? `Too long: ${bytes.toString()} of ${MAX_MESSAGE_BYTES.toString()} bytes.`
    : hasNul
      ? "Remove the NUL character (U+0000) to send."
      : failed
        ? "Not sent. Check the connection and try again."
        : unknownMention
          ? "Start with @ and a participant's name, or @all to send."
          : sharedCommand
            ? "A command goes to one participant. Mention only one."
            : (blocked ??
              (participants === undefined
                ? "Enter to send, Shift+Enter for a new line."
                : "Enter to send, Shift+Enter for a new line. The lead answers and can bring in others. To choose who answers, start with participants' @names or @all."));
  // The participants the leading `@` at the caret can mention, while the
  // field has focus and the formatting tools are closed; null otherwise.
  const suggestions =
    participants === undefined ||
    cursor?.sessionId !== bot.sessionId ||
    dismissed ||
    toolsOpen
      ? null
      : mentionSuggestions(text, cursor.at, participants);
  const active =
    suggestions === null || cursor === null
      ? -1
      : Math.min(cursor.active, suggestions.length - 1);
  const activeOption = suggestions?.[active];
  const optionId = (target: MentionTarget) =>
    `${listId}-${target === "all" ? "all" : target.id.toString()}`;
  // Focus left the field and the suggestions.
  const closeSuggestions = () => {
    setCursor(null);
    setDismissed(false);
  };
  // Problems show. The keyboard hint, and waiting for the engine that the
  // connection strip at the top already shows, stay for assistive technology.
  const quiet = !invalid && !failed && !sharedCommand;

  // Quoted first, so a quote never becomes part of a command in the draft.
  useImperativeHandle(
    ref,
    () => ({
      quote(quoted) {
        const prefix = blockquote(quoted);
        // Committed now, so the caret can be placed in the new text.
        flushSync(() => {
          setDraft((current) => ({
            sessionId: bot.sessionId,
            text: prefix + textOf(current, bot.sessionId, participants, drafts),
            participants,
          }));
          setFailed(false);
          setTools(null);
        });
        field.current?.focus();
        field.current?.setSelectionRange(prefix.length, prefix.length);
      },
    }),
    [bot.sessionId, drafts, participants],
  );

  // The mention completes the one being typed or joins those at the start,
  // keeping the rest of the draft; the caret lands after it and its space.
  const mention = (target: MentionTarget) => {
    if (participants === undefined || sending) {
      return;
    }
    const { text: next, caret } = completeMention(
      text,
      field.current?.selectionStart ?? 0,
      target,
      participants,
    );
    flushSync(() => {
      write(next);
      setFailed(false);
      setTools(null);
      setCursor({ sessionId: bot.sessionId, at: caret, active: 0 });
      setDismissed(false);
    });
    field.current?.focus();
    field.current?.setSelectionRange(caret, caret);
  };
  // Everyone comes last, so a quick pick never reaches the whole group.
  const mentionActions = (list: readonly Participant[]) =>
    [...list, ...(list.length > 1 ? (["all"] as const) : [])].map((target) => ({
      label: participantLabel(target, bot.id),
      icon: target === "all" ? Users : AtSign,
      onSelect: () => {
        mention(target);
      },
    }));

  const send = () => {
    if (!canSend) {
      return;
    }
    const asked = several ? undefined : override;
    if (onSend !== undefined) {
      setTools(null);
      onSend(message, asked);
      return;
    }
    const accepted =
      asked === undefined
        ? engine.send(bot.sessionId, message)
        : engine.send(bot.sessionId, message, asked);
    setFailed(!accepted);
    if (accepted) {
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
  const onSubmit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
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
      composition.current.endedAt = Number.NEGATIVE_INFINITY;
    }
    send();
  };
  // The text and selection change together, so the caret lands in the new
  // text and the field keeps focus. The tools close, as after any edit.
  const applyFormat = (kind: Format) => {
    setTools(null);
    const input = field.current;
    if (input === null || sending) {
      return;
    }
    const next = format(
      { text, start: input.selectionStart, end: input.selectionEnd },
      kind,
    );
    if (next.text !== text) {
      flushSync(() => {
        write(next.text);
        setFailed(false);
      });
    }
    input.focus();
    input.setSelectionRange(next.start, next.end);
  };
  const onKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    const composing = event.nativeEvent.isComposing;
    const ime = composition.current;
    // Safari's Enter that confirmed a composition arrives just after it.
    const confirming = event.timeStamp - ime.endedAt < CONFIRM_WINDOW_MS;
    ime.endedAt = Number.NEGATIVE_INFINITY;
    if (composing) {
      ime.keyed = true;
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
      applyFormat(shortcut);
      return;
    }
    // The open suggestions take Escape, the arrow keys, and Enter, but not
    // from an input method's composition, nor its confirming Enter.
    if (suggestions !== null && !composing) {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        setDismissed(true);
        return;
      }
      const count = suggestions.length;
      const plain =
        !event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey;
      if (
        count > 0 &&
        plain &&
        (event.key === "ArrowDown" || event.key === "ArrowUp")
      ) {
        event.preventDefault();
        const step = event.key === "ArrowDown" ? 1 : count - 1;
        const next = (active + step) % count;
        setCursor((current) =>
          current === null ? null : { ...current, active: next },
        );
        return;
      }
      if (count > 0 && event.key === "Enter" && !event.shiftKey) {
        event.preventDefault();
        if (!confirming && activeOption !== undefined) {
          mention(activeOption);
        }
        return;
      }
    }
    // Enter that confirms the input method's text only confirms it, without
    // a new line; the next Enter sends.
    if (event.key === "Enter" && !event.shiftKey && !composing) {
      event.preventDefault();
      if (!confirming) {
        send();
      }
    }
  };

  const problem = (
    <p
      id={hintId}
      className={cn(
        "text-xs wrap-break-word text-destructive",
        large
          ? "px-1"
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
      className="relative mx-auto flex w-full thread-width flex-col gap-2"
    >
      {large ? problem : null}
      <div
        className="
          flex flex-col gap-1 rounded-2xl bg-input py-2 pr-2 pl-3
          focus-within:outline-2 focus-within:outline-offset-2
          focus-within:outline-field-ring
          has-aria-invalid:inset-ring-2 has-aria-invalid:inset-ring-destructive
          pointer-coarse:py-1 pointer-coarse:pr-1
        "
      >
        {/* On a phone, a group's four buttons would leave the field too
            narrow, so they take a row of their own under it, whether or not
            a turn is open, and the field never jumps. */}
        <div className="flex flex-wrap items-end gap-x-2">
          {/* The highlight of a valid mention lies under the field's own
              text, which stays a native field for typing and input methods. */}
          <div
            className={cn(
              "relative min-w-0 flex-1",
              large
                ? "basis-full"
                : participants !== undefined &&
                    "pointer-coarse:max-sm:basis-full",
            )}
          >
            {participants === undefined ? null : (
              <MentionBackdrop
                text={text}
                participants={participants}
                field={field}
              />
            )}
            <Textarea
              ref={field}
              id={fieldId}
              className={cn(
                `
                  relative w-full bg-transparent px-1
                  focus-visible:outline-none
                  aria-invalid:inset-ring-transparent
                `,
                large ? "composer-field-large" : "composer-field",
              )}
              aria-label="Message"
              aria-describedby={hintId}
              aria-autocomplete={
                participants === undefined ? undefined : "list"
              }
              aria-controls={
                suggestions === null || suggestions.length === 0
                  ? undefined
                  : listId
              }
              aria-activedescendant={
                activeOption === undefined ? undefined : optionId(activeOption)
              }
              autoFocus={autoFocus}
              readOnly={sending}
              aria-invalid={invalid}
              placeholder={`Message ${name}`}
              rows={large ? 3 : 1}
              maxLength={MAX_MESSAGE_BYTES + text.length - message.length}
              enterKeyHint="send"
              value={text}
              onCompositionStart={() => {
                composition.current.active = true;
              }}
              onCompositionEnd={(event) => {
                const ime = composition.current;
                ime.active = false;
                ime.endedAt = ime.keyed
                  ? Number.NEGATIVE_INFINITY
                  : event.timeStamp;
              }}
              onKeyUp={() => {
                composition.current.keyed = false;
                composition.current.endedAt = Number.NEGATIVE_INFINITY;
              }}
              onChange={(event) => {
                write(event.currentTarget.value);
                setFailed(false);
                setTools(null);
                if (participants !== undefined) {
                  setDismissed(false);
                  follow(event.currentTarget);
                }
              }}
              onSelect={(event) => {
                follow(event.currentTarget);
              }}
              onFocus={(event) => {
                follow(event.currentTarget);
              }}
              onKeyDown={onKeyDown}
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
                const next = event.relatedTarget;
                // Focus may move into the suggestions, to scroll them.
                if (
                  participants !== undefined &&
                  (next === null ||
                    document.getElementById(listId)?.contains(next) !== true)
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
                ? "grow"
                : participants !== undefined && "pointer-coarse:max-sm:grow",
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
                  mentions.open(event, () => mentionActions(participants));
                }}
                className="
                  mb-1
                  pointer-coarse:mb-0
                "
              >
                <AtSign aria-hidden="true" className="size-4" />
              </Button>
            )}
            {/* Level with the last line. Send keeps the end; Stop, quieter,
                joins it before while a turn is open. A press on either keeps
                focus, and the on-screen keyboard, where it was. */}
            <div
              className="
                ml-auto flex items-end gap-2
                pointer-coarse:gap-1
              "
            >
              {turn > 0n ? (
                <Button
                  size="icon"
                  variant="secondary"
                  aria-label={
                    replies > 1 ? "Stop all replies" : "Stop the reply"
                  }
                  disabled={stopping === turn || engine.status !== "online"}
                  onMouseDown={(event) => {
                    event.preventDefault();
                  }}
                  onClick={stop}
                  className="
                    mb-1
                    pointer-coarse:mb-0
                  "
                >
                  <Square aria-hidden="true" className="size-4 fill-current" />
                </Button>
              ) : null}
              <Button
                type="submit"
                size="icon"
                aria-label="Send message"
                disabled={!canSend}
                onMouseDown={(event) => {
                  event.preventDefault();
                }}
                className="
                  mb-1
                  pointer-coarse:mb-0
                "
              >
                <ArrowUp aria-hidden="true" className="size-4" />
              </Button>
            </div>
          </div>
        </div>
      </div>
      {several ? null : model !== undefined && model !== null ? (
        <div className="-mt-1 flex min-w-0 px-1">{model}</div>
      ) : modelLoading ? (
        // As tall as the choices, so the field stays put when they show.
        <div
          data-slot="model-loading"
          aria-hidden="true"
          className="
            -mt-1 h-8
            pointer-coarse:h-12
          "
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
        {suggestions === null ? null : (
          <MentionSuggestions
            id={listId}
            controls={fieldId}
            options={suggestions}
            active={active}
            optionId={optionId}
            labelOf={(target) => participantLabel(target, bot.id)}
            onActive={(index) => {
              setCursor((current) =>
                current === null ? null : { ...current, active: index },
              );
            }}
            onPick={mention}
            onDismiss={() => {
              setDismissed(true);
            }}
            onClose={closeSuggestions}
          />
        )}
      </div>
      {participants === undefined ? null : mentions.menu}
    </form>
  );
}
