/** The older copy command, which browsers may drop at any time. */
interface CopyCommand {
  readonly execCommand?: (command: "copy") => boolean;
}

/**
 * Copies `text` with the older copy command, the only one a page on plain
 * HTTP has, and returns whether the browser did: it may refuse by an answer
 * or by throwing. The command copies the page's selection, so a hidden element
 * holds the text for that moment; the selection and the focus from before are
 * put back.
 */
function copyBySelection(text: string): boolean {
  const page: CopyCommand = document;
  const selection = document.getSelection();
  if (page.execCommand === undefined || selection === null) {
    return false;
  }
  const { anchorNode, anchorOffset, focusNode, focusOffset } = selection;
  const focused = document.activeElement;
  const holder = document.createElement("span");
  holder.className = "sr-only";
  holder.textContent = text;
  holder.addEventListener("copy", (event) => {
    // Only the text itself, without the element's formatting.
    if (event.clipboardData !== null) {
      event.clipboardData.setData("text/plain", text);
      event.preventDefault();
    }
  });
  document.body.append(holder);
  try {
    selection.selectAllChildren(holder);
    return page.execCommand("copy");
  } catch {
    return false;
  } finally {
    if (anchorNode === null || focusNode === null) {
      selection.removeAllRanges();
    } else {
      selection.setBaseAndExtent(
        anchorNode,
        anchorOffset,
        focusNode,
        focusOffset,
      );
    }
    holder.remove();
    // Some browsers move the focus along with the selection.
    if (focused instanceof HTMLElement && focused !== document.activeElement) {
      focused.focus({ preventScroll: true });
    }
  }
}

/**
 * Copies `text` exactly and tells whether the browser did. Call it right from
 * a click or key press, which browsers ask for.
 */
export async function copyText(text: string): Promise<boolean> {
  // The Clipboard API exists only in secure contexts.
  const clipboard = navigator.clipboard as Clipboard | undefined;
  if (clipboard === undefined) {
    return copyBySelection(text);
  }
  try {
    await clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}
