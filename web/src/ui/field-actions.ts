/** What the menu of a text field does, as the browser's own would. */
import { ClipboardPaste, Copy, Scissors, TextSelect } from "lucide-react";

import { copyText } from "../copyText";
import { t, type PlainKey } from "../i18n";
import type { Field, Section } from "./menu-targets";
import { apple, bindingLabel } from "./shortcuts";

/** The older editing commands, which browsers may drop at any time. */
interface Commands {
  readonly execCommand?: (
    command: "copy" | "cut" | "delete" | "insertText",
    interactive?: boolean,
    value?: string,
  ) => boolean;
}

/**
 * Runs an editing command on the focused field, as if the user had typed:
 * undo, the length limit and React follow. Returns whether the browser did.
 */
function run(
  command: "copy" | "cut" | "delete" | "insertText",
  value?: string,
): boolean {
  const page: Commands = document;
  try {
    return page.execCommand?.(command, false, value) ?? false;
  } catch {
    return false;
  }
}

type Control = HTMLInputElement | HTMLTextAreaElement;

function isControl(field: Field): field is Control {
  return (
    field instanceof HTMLInputElement || field instanceof HTMLTextAreaElement
  );
}

function selectedIn(field: Field): string {
  if (isControl(field)) {
    const { value, selectionStart, selectionEnd } = field;
    // Null for an email or a number.
    if (selectionStart !== null && selectionEnd !== null) {
      return value.slice(selectionStart, selectionEnd);
    }
  }
  return document.getSelection()?.toString() ?? "";
}

/** Puts `text` in place of the selection; returns whether that worked. */
function insert(field: Field, text: string): boolean {
  field.focus({ preventScroll: true });
  if (text === "" ? run("delete") : run("insertText", text)) {
    return true;
  }
  if (!isControl(field)) {
    return false;
  }
  const { value, maxLength, selectionStart, selectionEnd } = field;
  if (selectionStart === null || selectionEnd === null) {
    return false;
  }
  const kept = value.length - (selectionEnd - selectionStart);
  const room = maxLength < 0 ? Infinity : Math.max(0, maxLength - kept);
  const fitting =
    field instanceof HTMLInputElement ? text.replace(/[\r\n]+/gu, " ") : text;
  field.setRangeText(
    fitting.slice(0, room),
    selectionStart,
    selectionEnd,
    "end",
  );
  field.dispatchEvent(new InputEvent("input", { bubbles: true }));
  return true;
}

/** The text and the pictures of the clipboard; throws where refused. */
async function readClipboard(): Promise<DataTransfer> {
  const { clipboard } = navigator;
  const data = new DataTransfer();
  if (!("read" in clipboard)) {
    data.setData("text/plain", await (clipboard as Clipboard).readText());
    return data;
  }
  for (const item of await clipboard.read()) {
    for (const type of item.types) {
      if (type === "text/plain" || type === "text/html") {
        data.setData(type, await (await item.getType(type)).text());
      } else if (type.startsWith("image/")) {
        const kind = type.slice("image/".length);
        data.items.add(
          new File([await item.getType(type)], `image.${kind}`, { type }),
        );
      }
    }
  }
  return data;
}

async function paste(
  field: Field,
  notify: (text: PlainKey) => void,
): Promise<void> {
  field.focus({ preventScroll: true });
  const refused = () => {
    notify(apple() ? "menu.pasteWithCommand" : "menu.pasteWithCtrl");
  };
  let data: DataTransfer;
  try {
    data = await readClipboard();
  } catch {
    // Plain HTTP, a window of the app, or the user said no.
    refused();
    return;
  }
  // First as a paste, which a field may take itself, such as a picture.
  const pasted = new ClipboardEvent("paste", {
    clipboardData: data,
    bubbles: true,
    cancelable: true,
  });
  if (!field.dispatchEvent(pasted)) {
    return;
  }
  const text = data.getData("text/plain");
  if (text === "") {
    notify("menu.nothingToPaste");
  } else if (!insert(field, text)) {
    refused();
  }
}

/** The usual key with Ctrl or Command. */
function usual(letter: string): string {
  return bindingLabel({ key: letter, code: `Key${letter}`, mod: true });
}

/**
 * Cut, Copy and Paste, and but for a message Select all, as far as `field` allows them now. A
 * password, or a field marked `data-secret`, is never copied from, also while
 * it shows. `notify` tells what did not work.
 */
export function fieldActions(
  field: Field,
  notify: (text: PlainKey) => void,
): Section {
  const secret = field.matches('[type="password"], [data-secret]');
  const text = secret ? "" : selectedIn(field);
  const writable = !isControl(field) || !field.readOnly;
  const filled =
    (isControl(field) ? field.value : field.textContent).length > 0;
  return [
    ...(text !== "" && writable
      ? [
          {
            label: t("menu.cut"),
            icon: Scissors,
            shortcut: usual("X"),
            onSelect: () => {
              field.focus({ preventScroll: true });
              if (run("cut")) {
                return;
              }
              void copyText(text).then((copied) => {
                if (copied) {
                  insert(field, "");
                } else {
                  notify("menu.copyFailed");
                }
              });
            },
          },
        ]
      : []),
    ...(text !== ""
      ? [
          {
            label: t("menu.copy"),
            icon: Copy,
            shortcut: usual("C"),
            copy: () => {
              field.focus({ preventScroll: true });
              return run("copy") ? Promise.resolve(true) : copyText(text);
            },
          },
        ]
      : []),
    ...(writable
      ? [
          {
            label: t("menu.paste"),
            icon: ClipboardPaste,
            shortcut: usual("V"),
            onSelect: () => {
              void paste(field, notify);
            },
          },
        ]
      : []),
    // A message is short enough to do without it, or has its keys.
    ...(filled && !field.matches("[data-chat-composer]")
      ? [
          {
            label: t("menu.selectAll"),
            icon: TextSelect,
            shortcut: usual("A"),
            onSelect: () => {
              field.focus({ preventScroll: true });
              if (isControl(field)) {
                field.select();
              } else {
                document.getSelection()?.selectAllChildren(field);
              }
            },
          },
        ]
      : []),
  ];
}
