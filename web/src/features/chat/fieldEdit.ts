import type { Draft } from "./format";
import { continueLine } from "./list";

/** The older editing command, which browsers may drop at any time. */
interface EditCommand {
  readonly execCommand?: (
    command: "insertText" | "delete",
    ui?: boolean,
    text?: string,
  ) => boolean;
}

/** The text and selection of `field`. */
export function draftOf(field: HTMLTextAreaElement): Draft {
  return {
    text: field.value,
    start: field.selectionStart,
    end: field.selectionEnd,
  };
}

/**
 * Makes `next` the text and selection of the focused `field`, as if its
 * difference were typed: one step of the browser's own undo, which setting the
 * value would clear, and an `input` event, so its owner hears of it.
 */
export function applyDraft(field: HTMLTextAreaElement, next: Draft): void {
  const old = field.value;
  if (next.text !== old) {
    const most = Math.min(old.length, next.text.length);
    let head = 0;
    while (head < most && old[head] === next.text[head]) {
      head += 1;
    }
    let tail = 0;
    while (
      tail < most - head &&
      old[old.length - 1 - tail] === next.text[next.text.length - 1 - tail]
    ) {
      tail += 1;
    }
    const text = next.text.slice(head, next.text.length - tail);
    const end = old.length - tail;
    const page: EditCommand = document;
    field.setSelectionRange(head, end);
    const done =
      text === ""
        ? page.execCommand?.("delete")
        : page.execCommand?.("insertText", false, text);
    if (done !== true) {
      field.setRangeText(text, head, end, "end");
      field.dispatchEvent(
        new InputEvent("input", { bubbles: true, inputType: "insertText" }),
      );
    }
  }
  field.setSelectionRange(next.start, next.end);
}

/**
 * For a message field's `beforeinput`: a line break in a list or quote goes on
 * with it or ends it (see continueLine). The browser says what a key does, so
 * this holds for every key and input method that breaks a line, and never for
 * one that sends.
 */
export function onLineBreak(event: InputEvent): void {
  const field = event.currentTarget;
  if (
    event.inputType !== "insertLineBreak" ||
    event.isComposing ||
    !event.cancelable ||
    !(field instanceof HTMLTextAreaElement)
  ) {
    return;
  }
  const next = continueLine(draftOf(field));
  if (next !== null) {
    event.preventDefault();
    applyDraft(field, next);
  }
}
