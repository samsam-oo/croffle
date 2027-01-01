import { Type } from "lucide-react";
import {
  useId,
  useRef,
  useState,
  type KeyboardEvent,
  type RefObject,
  type SyntheticEvent,
  type TextareaHTMLAttributes,
} from "react";
import { flushSync } from "react-dom";

import { onAppleTouch, onMac } from "../../computer";
import { t } from "../../i18n";
import { addMenuActions, composes, modalOpen, type Anchor } from "../../ui";
import { applyDraft, draftOf } from "./fieldEdit";
import { format, type Format } from "./format";
import { shortcutFormat } from "./FormatTools";
import { shiftItems } from "./list";

/** How long Safari's confirming Enter can follow compositionend. */
const CONFIRM_WINDOW_MS = 100;

type FieldProps = TextareaHTMLAttributes<HTMLTextAreaElement>;

/** What the list of suggestions needs besides how to show an option. */
export interface SuggestionList<T> {
  readonly id: string;
  readonly controls: string;
  readonly active: number;
  readonly optionId: (target: T) => string;
  readonly onActive: (index: number) => void;
  readonly onPick: (target: T) => void;
  readonly onDismiss: () => void;
  readonly onClose: () => void;
}

/** The open formatting tools, as FormatTools takes them. */
export interface OpenTools {
  readonly id: string;
  readonly controls: string;
  readonly anchor: Anchor;
  readonly keyboard: boolean;
  readonly onFormat: (kind: Format) => void;
  readonly onClose: () => void;
}

/** What MessageField.tsx draws a field with, and what a chat does with it. */
export interface MessageFieldView<T> {
  readonly input: RefObject<HTMLTextAreaElement | null>;
  /** What the text field gets, besides its looks. */
  readonly inputProps: FieldProps;
  /** An input method is composing text in it. */
  readonly composing: boolean;
  /** Enter adds a line here instead of sending. */
  readonly breaksLines: boolean;
  /** Null while the tools are closed. */
  readonly tools: OpenTools | null;
  readonly toggleTools: (keyboard: boolean) => void;
  readonly closeTools: () => void;
  /** Null for no list; empty where nothing matches. */
  readonly options: readonly T[] | null;
  readonly listProps: SuggestionList<T>;
  readonly pick: (target: T) => void;
  /**
   * Changes the text by other means than typing, and focuses the field with
   * the caret at `caret`. Suggestions wait for the next edit if `quiet`.
   */
  readonly edit: (text: string, caret: number, quiet?: boolean) => void;
  /** Focuses the field again; suggestions wait for the next edit. */
  readonly focus: () => void;
  /**
   * Has an input method finish the last syllable in the field, before the
   * text is sent, so it cannot come back into the cleared field.
   */
  readonly settle: () => void;
  /** Whether an Escape is for an input method or the tools, not the chat. */
  readonly keeps: (event: globalThis.KeyboardEvent) => boolean;
}

/**
 * The behavior of a message field, in every kind of chat; MessageField.tsx
 * has its looks. The text belongs to the chat, which decides what it may be
 * and where it goes. Enter sends and Shift+Enter adds a line. On an iPhone or
 * iPad Enter adds a line too, as the key of the on-screen keyboard says, and
 * the button sends. Nothing tells such a key from that of a keyboard attached
 * to an iPad, which sends with Command or Ctrl. An Enter that confirms an
 * input method's composition only confirms it, Safari's included.
 * In a list, a new line starts the next item (fieldEdit.ts), and Tab and
 * Shift+Tab move an item under the one before it and back out; where neither
 * can, and after Escape, Tab keeps what it does elsewhere.
 * Ctrl or Command with B or I, and the formatting tools, put Markdown into
 * the text. The tools open just above the field: from Format in the page's
 * menu (ContextMenu), at the pointer of the right-click that opened it, which
 * keeps the field's selection, or at the field's start after Shift+F10 or the
 * ContextMenu key; or from a Formatting button shown on touch screens only.
 * Any edit closes them. What `suggest` offers for the caret's place
 * is listed above the field, focus staying in the field: the arrow keys
 * choose, Enter, a press, or where `tabPicks` Tab puts it in, and Escape, a
 * press outside, or the formatting tools close the list until the next edit.
 */
export function useMessageField<T>({
  chat,
  text,
  onText,
  busy,
  suggest,
  follows,
  initial,
  tabPicks,
  complete,
  nameOf,
  onEnter,
  sends = true,
  onStep,
}: {
  /** Whose draft it is; what is open for another one's is let go. */
  readonly chat: bigint | string;
  readonly text: string;
  /** Told each edit, whatever makes it. */
  readonly onText: (text: string) => void;
  /** The text can be neither edited nor sent. */
  readonly busy: boolean;
  /** What to suggest with the caret at `caret`; null for no list. */
  readonly suggest: (caret: number, composing: boolean) => readonly T[] | null;
  /** Whether the caret matters there; without it, always. */
  readonly follows?: (text: string, caret: number) => boolean;
  /** Which suggestion is active before one is chosen: the first. */
  readonly initial?: (options: readonly T[]) => number;
  /** Whether Tab puts that suggestion in, as Enter does. */
  readonly tabPicks?: (target: T) => boolean;
  /** The text with a suggestion put in, and where the caret goes. */
  readonly complete: (
    target: T,
    caret: number,
  ) => { readonly text: string; readonly caret: number };
  /** Tells an option from the others. */
  readonly nameOf: (target: T) => string;
  readonly onEnter: () => void;
  /** Without it `onEnter` goes on to a next step, on every device alike. */
  readonly sends?: boolean;
  /**
   * What Tab does (1), and Shift+Tab (-1), instead of moving focus, except in
   * a list.
   */
  readonly onStep?: ((by: 1 | -1) => void) | undefined;
}): MessageFieldView<T> {
  const breaksLines = sends && onAppleTouch();
  const fieldId = useId();
  const toolsId = useId();
  const listId = useId();
  const input = useRef<HTMLTextAreaElement>(null);
  /** Escape gave Tab back to moving focus. */
  const leaving = useRef(false);
  /**
   * Safari may report compositionend before the Enter keydown that confirmed
   * it. Chromium can report the confirming Enter as composing, followed by a
   * normal Enter keydown or only its keyup. A normal keydown may follow an
   * Escape the input method took, at `escapedAt`, just as closely. A Tab that
   * finishes a syllable steps by `pendingStep` once, by either way as well.
   */
  const composition = useRef({
    active: false,
    keyed: false,
    endedAt: Number.NEGATIVE_INFINITY,
    pendingChat: null as bigint | string | null,
    pendingStep: null as 1 | -1 | null,
    escapedAt: Number.NEGATIVE_INFINITY,
  });
  // The open formatting tools; they belong to one chat's draft.
  const [tools, setTools] = useState<{
    readonly chat: bigint | string;
    readonly anchor: Anchor;
    readonly keyboard: boolean;
  } | null>(null);
  const closeTools = () => {
    setTools(null);
  };
  const openTools = (anchor: Anchor, keyboard: boolean) => {
    setTools({ chat, anchor, keyboard });
  };
  const formatAction = (anchor: Anchor, keyboard: boolean) => ({
    label: t("menu.format"),
    icon: Type,
    more: true,
    onSelect: () => {
      openTools(anchor, keyboard);
    },
  });
  const toolsOpen = tools?.chat === chat;
  // Where the caret is in the focused field and which suggestion is active.
  const [composing, setComposing] = useState(false);
  const [cursor, setCursor] = useState<{
    readonly chat: bigint | string;
    readonly at: number;
    /** Null until one is chosen. */
    readonly active: number | null;
  } | null>(null);
  // Escape closed the suggestions; the next edit opens them again.
  const [dismissed, setDismissed] = useState(false);
  const follow = (field: HTMLTextAreaElement) => {
    const at = field.selectionStart;
    if (follows?.(field.value, at) === false) {
      setCursor(null);
      return;
    }
    setCursor((current) =>
      current?.chat === chat && current.at === at
        ? current
        : { chat, at, active: null },
    );
  };

  const options =
    cursor?.chat === chat && !dismissed && !toolsOpen && !busy
      ? suggest(cursor.at, composing)
      : null;
  const active =
    options === null || cursor === null
      ? -1
      : Math.min(
          cursor.active ?? Math.max(0, initial?.(options) ?? 0),
          options.length - 1,
        );
  const activeOption = options?.[active];
  const optionId = (target: T) => `${listId}-${nameOf(target)}`;
  // Focus left the field and the suggestions.
  const closeSuggestions = () => {
    setCursor(null);
    setDismissed(false);
  };
  const onActive = (index: number) => {
    setCursor((current) =>
      current === null ? null : { ...current, active: index },
    );
  };

  const edit = (next: string, caret: number, quiet = false) => {
    // Committed now, so the caret can be placed in the new text.
    flushSync(() => {
      onText(next);
      setTools(null);
      setCursor({ chat, at: caret, active: null });
      setDismissed(quiet);
    });
    input.current?.focus();
    input.current?.setSelectionRange(caret, caret);
  };
  const settle = () => {
    const ime = composition.current;
    ime.pendingChat = null;
    const field = input.current;
    if (ime.active && field !== null && document.activeElement === field) {
      field.blur();
      field.focus({ preventScroll: true });
      ime.keyed = false;
      ime.endedAt = Number.NEGATIVE_INFINITY;
      ime.pendingChat = null;
    }
  };
  // A completion explicitly chosen while composing first commits that
  // composition, so its later Enter cannot submit or overwrite the pick.
  const pick = (target: T) => {
    if (busy) {
      return;
    }
    settle();
    const next = complete(target, input.current?.selectionStart ?? 0);
    edit(next.text, next.caret);
  };

  // The field keeps focus. The tools close, as after any edit.
  const applyFormat = (kind: Format) => {
    setTools(null);
    const field = input.current;
    if (field === null || busy) {
      return;
    }
    field.focus();
    applyDraft(field, format(draftOf(field), kind));
  };
  // Tab moves the item of a list the caret is in, and else is the chat's.
  const step = (by: 1 | -1) => {
    const field = input.current;
    const next = field === null ? null : shiftItems(draftOf(field), by);
    if (field !== null && next !== null) {
      applyDraft(field, next);
    } else {
      onStep?.(by);
    }
  };
  const activateEnter = () => {
    if (activeOption !== undefined) {
      pick(activeOption);
    } else {
      onEnter();
    }
  };
  const onKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    const ime = composition.current;
    const composingKey = event.nativeEvent.isComposing;
    ime.pendingChat =
      ime.active &&
      composingKey &&
      event.key === "Enter" &&
      !event.shiftKey &&
      !event.repeat
        ? chat
        : null;
    if (!event.repeat) {
      ime.pendingStep = null;
    }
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
      const anchor = event.currentTarget.getBoundingClientRect();
      addMenuActions(event, () => [formatAction(anchor, true)]);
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
    const steps =
      // An input method can hide the key's name.
      (event.key === "Tab" || event.code === "Tab") &&
      options === null &&
      !leaving.current &&
      !event.altKey &&
      !event.ctrlKey &&
      !event.metaKey &&
      !toolsOpen &&
      !busy &&
      !modalOpen() &&
      (onStep !== undefined ||
        shiftItems(draftOf(event.currentTarget), event.shiftKey ? -1 : 1) !==
          null);
    // Never take a key from an input method's composition. Only keep Tab from
    // moving focus: once it has finished the text, it steps.
    if (imeKey || ime.active) {
      if (steps) {
        event.preventDefault();
        if (!event.repeat) {
          ime.pendingStep = event.shiftKey ? -1 : 1;
        }
      }
      return;
    }
    if (options !== null) {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        setDismissed(true);
        return;
      }
      const count = options.length;
      const plain =
        !event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey;
      if (
        plain &&
        event.key === "Tab" &&
        activeOption !== undefined &&
        tabPicks?.(activeOption) === true
      ) {
        event.preventDefault();
        if (!event.repeat) {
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
        onActive((active + step) % count);
        return;
      }
    } else if (event.key === "Escape") {
      leaving.current ||= !confirming;
    } else if (steps) {
      event.preventDefault();
      if (!confirming && !event.repeat) {
        step(event.shiftKey ? -1 : 1);
      }
      return;
    }
    // Enter that confirms the input method's text only confirms it, without
    // a new line; the next Enter sends.
    if (event.key === "Enter" && !event.shiftKey) {
      // Only keys that no on-screen keyboard has choose a suggestion.
      const chosen = options !== null && cursor?.active !== null;
      if (breaksLines && !event.metaKey && !event.ctrlKey && !chosen) {
        return;
      }
      event.preventDefault();
      if (!confirming && !event.repeat) {
        activateEnter();
      }
    }
  };
  const onCaret = (event: SyntheticEvent<HTMLTextAreaElement>) => {
    follow(event.currentTarget);
  };

  const inputProps: FieldProps = {
    id: fieldId,
    "aria-autocomplete": "list",
    "aria-controls":
      options === null || options.length === 0 ? undefined : listId,
    "aria-activedescendant":
      activeOption === undefined ? undefined : optionId(activeOption),
    readOnly: busy,
    enterKeyHint: !sends ? "next" : breaksLines ? "enter" : "send",
    onCompositionStart: () => {
      setComposing(true);
      const ime = composition.current;
      ime.active = true;
      ime.keyed = false;
      ime.endedAt = Number.NEGATIVE_INFINITY;
      ime.pendingChat = null;
    },
    onCompositionEnd: (event) => {
      // Firefox tells of the text it commits only after this event. Rendering
      // before the owner has it would put the old text back.
      const { value } = event.currentTarget;
      if (value !== text) {
        onText(value);
      }
      setComposing(false);
      follow(event.currentTarget);
      const ime = composition.current;
      ime.active = false;
      const macHangul = onMac() && /\p{Script=Hangul}/u.test(event.data);
      if (!macHangul) {
        ime.pendingChat = null;
      }
      ime.endedAt =
        ime.keyed || macHangul ? Number.NEGATIVE_INFINITY : event.timeStamp;
    },
    onKeyUp: (event) => {
      const ime = composition.current;
      const { pendingChat, pendingStep } = ime;
      ime.keyed = false;
      ime.endedAt = Number.NEGATIVE_INFINITY;
      ime.pendingChat = null;
      ime.escapedAt = Number.NEGATIVE_INFINITY;
      if (
        !ime.active &&
        event.key === "Enter" &&
        !event.shiftKey &&
        pendingChat === chat
      ) {
        activateEnter();
      }
      if (event.key === "Tab") {
        ime.pendingStep = null;
        // Still composing, the input method used it for itself.
        if (!ime.active && pendingStep !== null) {
          step(pendingStep);
        }
      }
    },
    onChange: (event) => {
      leaving.current = false;
      onText(event.currentTarget.value);
      setTools(null);
      setDismissed(false);
      follow(event.currentTarget);
    },
    onSelect: onCaret,
    onFocus: (event) => {
      leaving.current = false;
      onCaret(event);
    },
    onKeyDown,
    onMouseDown: (event) => {
      // A right press keeps the selection for the menu and the tools;
      // without one, the caret goes where the press lands.
      const field = event.currentTarget;
      if (
        event.button === 2 &&
        !event.shiftKey &&
        field.selectionStart !== field.selectionEnd
      ) {
        event.preventDefault();
      }
    },
    onContextMenu: (event) => {
      // Above the whole field, so the selection stays in view.
      const { top, bottom } = event.currentTarget.getBoundingClientRect();
      const x = event.clientX;
      const anchor = { left: x, right: x, top, bottom };
      addMenuActions(event, () => [formatAction(anchor, false)]);
    },
    onBlur: (event) => {
      setComposing(false);
      composition.current.active = false;
      composition.current.keyed = false;
      composition.current.endedAt = Number.NEGATIVE_INFINITY;
      composition.current.pendingChat = null;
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
    },
  };

  return {
    input,
    inputProps,
    composing,
    breaksLines,
    tools: toolsOpen
      ? {
          id: toolsId,
          controls: fieldId,
          anchor: tools.anchor,
          keyboard: tools.keyboard,
          onFormat: applyFormat,
          onClose: closeTools,
        }
      : null,
    toggleTools: (keyboard) => {
      if (toolsOpen) {
        closeTools();
      } else if (input.current !== null) {
        openTools(input.current.getBoundingClientRect(), keyboard);
      }
    },
    closeTools,
    options,
    listProps: {
      id: listId,
      controls: fieldId,
      active,
      optionId,
      onActive,
      onPick: pick,
      onDismiss: () => {
        setDismissed(true);
      },
      onClose: closeSuggestions,
    },
    pick,
    edit,
    focus: () => {
      input.current?.focus({ preventScroll: true });
      setDismissed(true);
    },
    settle,
    keeps: (event) =>
      composes(event) ||
      composition.current.active ||
      event.timeStamp - composition.current.escapedAt < CONFIRM_WINDOW_MS ||
      toolsOpen,
  };
}
