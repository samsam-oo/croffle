import { useEffect, useEffectEvent, type RefObject } from "react";

import { modalOpen } from "../../ui";

/** Fields that take a paste themselves. */
export const EDITABLE = "input, select, textarea, [contenteditable]";

/** The files of a paste, none when it is of text. */
export function pastedFiles(data: DataTransfer | null): readonly File[] {
  // Text copied from a document brings a picture of itself.
  return data === null ||
    (data.types.includes("text/plain") && data.types.includes("text/html"))
    ? []
    : Array.from(data.files);
}

/**
 * Outside of any field, a paste of files is for the chat in sight, whose
 * message field is in `form`; `onFiles` is told while `enabled`.
 */
export function usePastedFiles(
  enabled: boolean,
  form: RefObject<HTMLFormElement | null>,
  onFiles: (files: readonly File[]) => void,
): void {
  const onPaste = useEffectEvent((event: ClipboardEvent) => {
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
    if (pasted.length > 0) {
      event.preventDefault();
      onFiles(pasted);
    }
  });
  useEffect(() => {
    if (!enabled) {
      return;
    }
    const listener = (event: ClipboardEvent) => {
      onPaste(event);
    };
    window.addEventListener("paste", listener);
    return () => {
      window.removeEventListener("paste", listener);
    };
  }, [enabled]);
}
