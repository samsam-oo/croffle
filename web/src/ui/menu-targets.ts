/**
 * What a menu offers for the very thing under the pointer, whatever is around
 * it: selected text, a link, a picture, code, a table. What a message or a
 * row does itself comes from `useQuickActions`.
 */
import { isTauri } from "@tauri-apps/api/core";
import {
  ClipboardCopy,
  Code,
  Copy,
  Download,
  ExternalLink,
  Link2,
  Maximize2,
  Table,
} from "lucide-react";

import { t } from "../i18n";
import type { QuickAction } from "./quick-actions";

export type Section = readonly QuickAction[];

/** The sections as one list, all but the first set apart. */
export function joined(sections: readonly Section[]): Section {
  return sections
    .filter((section) => section.length > 0)
    .flatMap((section, order) =>
      section.map((action, index) =>
        order > 0 && index === 0 ? { ...action, apart: true } : action,
      ),
    );
}

/** Whether the key press asks for a menu. */
export function isMenuKey(event: {
  readonly key: string;
  readonly shiftKey: boolean;
}): boolean {
  return event.key === "ContextMenu" || (event.key === "F10" && event.shiftKey);
}

/**
 * Whether a right click is for the browser's own menu, which has spell check,
 * translation and developer tools. The app's window has nothing to offer.
 */
export function leftToBrowser(event: {
  readonly button: number;
  readonly shiftKey: boolean;
}): boolean {
  return event.shiftKey && event.button === 2 && !isTauri();
}

interface Press {
  readonly touch: boolean;
  /** The text selected before a press that may ask for a menu. */
  readonly before: string | null;
  /** The `contextmenu` it led to. */
  menu: Event | null;
}

let press: Press | null = null;

function selectedText(): string {
  const selection = document.getSelection();
  return selection === null || selection.isCollapsed
    ? ""
    : selection.toString();
}

/**
 * Notes a press ahead of its `contextmenu`, which does not tell the kind of
 * pointer everywhere, nor what was selected before: browsers may select the
 * word under a secondary press, or drop a selection beside it, in between.
 */
export function notePress(event: {
  readonly pointerType: string;
  readonly button: number;
  readonly ctrlKey: boolean;
}): void {
  // Ctrl with a click is a right click on a Mac.
  const secondary = event.button === 2 || (event.button === 0 && event.ctrlKey);
  press = {
    touch: event.pointerType === "touch",
    before: secondary ? selectedText() : null,
    menu: null,
  };
}

/** The press that led to `menu`; null for a key, or one not noted. */
function pressOf(menu: Event): Press | null {
  if (press === null) {
    return null;
  }
  press.menu ??= menu;
  return press.menu === menu ? press : null;
}

/** Whether a finger's long press raised the `contextmenu`. */
export function byTouch(menu: Event): boolean {
  return pressOf(menu)?.touch === true;
}

/** Whether the page's selection holds text inside `element`. */
export function selects(element: Element): boolean {
  const selection = document.getSelection();
  if (selection === null || selection.isCollapsed) {
    return false;
  }
  for (let index = 0; index < selection.rangeCount; index += 1) {
    if (selection.getRangeAt(index).intersectsNode(element)) {
      return true;
    }
  }
  return false;
}

/**
 * The selected text at `target`, or "". One that a right click itself made or
 * changed does not count: the click was beside what was selected.
 */
export function selectedAt(target: Element, event: Event): string {
  if (!selects(target)) {
    return "";
  }
  const text = selectedText();
  const before =
    event.type === "contextmenu" ? (pressOf(event)?.before ?? null) : null;
  return before === null || before === text ? text : "";
}

/** The open dialog around `element`, or the one that covers it. */
export function dialogAt(element: Element): HTMLElement | null {
  const open = '[data-slot="dialog-content"][data-state="open"]';
  return (
    element.closest<HTMLElement>(open) ??
    Array.from(document.querySelectorAll<HTMLElement>(open)).at(-1) ??
    null
  );
}

export type Field = HTMLInputElement | HTMLTextAreaElement | HTMLElement;

/** Kinds of input whose content is edited as text. */
const TEXT_TYPES: readonly string[] = [
  "text",
  "search",
  "url",
  "tel",
  "email",
  "password",
  "number",
];

/** The text field at `target`, which has a menu of its own. */
export function fieldAt(target: Element): Field | null {
  const field = target.closest<HTMLElement>(
    'input, textarea, [contenteditable]:not([contenteditable="false"])',
  );
  return field === null ||
    field.matches(":disabled") ||
    (field instanceof HTMLInputElement && !TEXT_TYPES.includes(field.type))
    ? null
    : field;
}

/** The closest element `name` around `target`, but not beyond `within`. */
function around<Name extends keyof HTMLElementTagNameMap>(
  target: Element,
  name: Name,
  within: Element | null,
): HTMLElementTagNameMap[Name] | null {
  const found = target.closest(name);
  return found !== null && (within === null || within.contains(found))
    ? found
    : null;
}

/** What `mailto:` and `tel:` name, without a subject and the like. */
function named({ pathname }: HTMLAnchorElement): string {
  try {
    return decodeURIComponent(pathname);
  } catch {
    // Not escaped as an address should be: as it was written.
    return pathname;
  }
}

function linkActions(link: HTMLAnchorElement): Section {
  const { protocol, href } = link;
  const written = link.getAttribute("href") ?? "";
  // Not an address, but a button in disguise.
  if (
    written === "" ||
    written.startsWith("#") ||
    /^(?:javascript|blob|data):$/u.test(protocol)
  ) {
    return [];
  }
  return [
    {
      label: t("menu.openLink"),
      icon: ExternalLink,
      // Its own click, so what the page does with it stays.
      onSelect: () => {
        link.click();
      },
    },
    protocol === "mailto:"
      ? { label: t("menu.copyEmailAddress"), icon: Copy, copy: named(link) }
      : protocol === "tel:"
        ? { label: t("menu.copyPhoneNumber"), icon: Copy, copy: named(link) }
        : { label: t("menu.copyLinkAddress"), icon: Link2, copy: href },
  ];
}

/** Whether more than plain text can be copied; not on plain HTTP. */
function copiesItems(): boolean {
  return "ClipboardItem" in window;
}

async function copyItem(
  types: Record<string, Blob | Promise<Blob>>,
): Promise<boolean> {
  try {
    await navigator.clipboard.write([new ClipboardItem(types)]);
    return true;
  } catch {
    return false;
  }
}

/** `image` as a PNG, the one kind of picture every browser copies. */
function pngOf(image: HTMLImageElement): Promise<Blob> {
  return new Promise((resolve, reject) => {
    // A drawing has no pixels of its own; twice its size stays sharp.
    const scale = image.src.startsWith("data:image/svg") ? 2 : 1;
    const canvas = document.createElement("canvas");
    canvas.width = image.naturalWidth * scale;
    canvas.height = image.naturalHeight * scale;
    canvas
      .getContext("2d")
      ?.drawImage(image, 0, 0, canvas.width, canvas.height);
    canvas.toBlob((blob) => {
      if (blob === null) {
        reject(new Error("The picture could not be drawn."));
      } else {
        resolve(blob);
      }
    }, "image/png");
  });
}

/** What a `data:` URL holds. The page's policy lets nothing fetch it. */
function blobOf(url: string): Blob {
  const comma = url.indexOf(",");
  const [type = "", ...parameters] = url
    .slice("data:".length, comma)
    .split(";");
  const data = url.slice(comma + 1);
  return new Blob(
    [
      parameters.includes("base64")
        ? Uint8Array.from(atob(data), (byte) => byte.charCodeAt(0))
        : decodeURIComponent(data),
    ],
    { type },
  );
}

/** Lets the browser save the picture as it is. */
function savePicture({ src }: HTMLImageElement): void {
  const link = document.createElement("a");
  if (src.startsWith("data:")) {
    // Browsers do not save a long `data:` URL.
    const blob = blobOf(src);
    const kind = /^image\/([a-z]+)/u.exec(blob.type)?.[1] ?? "png";
    link.href = URL.createObjectURL(blob);
    link.download = `image.${kind === "jpeg" ? "jpg" : kind}`;
    // The browser has taken it over by then.
    window.setTimeout(() => {
      URL.revokeObjectURL(link.href);
    }, 60_000);
  } else {
    link.href = src;
    link.download = "";
  }
  link.click();
}

/**
 * The picture at `target` if it is content: one with a text alternative, or
 * one marked `data-picture`, whose button names it instead. Any other, such
 * as an avatar or a logo, only decorates what is around it.
 */
function pictureAt(
  target: Element,
  within: Element | null,
): HTMLImageElement | null {
  const image =
    around(target, "img", within) ??
    // The picture may leave the pointer to its button.
    around(target, "button", within)?.querySelector<HTMLImageElement>(
      "img[data-picture]",
    ) ??
    null;
  return image !== null &&
    (image.alt !== "" || image.dataset["picture"] !== undefined)
    ? image
    : null;
}

/** `alone` in its menu, the picture needs no naming. */
function pictureActions(image: HTMLImageElement, alone: boolean): Section {
  const opener = image.closest<HTMLElement>("button, a[href]");
  return [
    ...(opener === null
      ? []
      : [
          {
            label: t(alone ? "menu.view" : "menu.openImage"),
            icon: Maximize2,
            onSelect: () => {
              opener.click();
            },
          },
        ]),
    // The app's window refuses every download (native/src/lib.rs).
    ...(isTauri()
      ? []
      : [
          {
            label: t(alone ? "menu.save" : "menu.saveImage"),
            icon: Download,
            onSelect: () => {
              savePicture(image);
            },
          },
        ]),
    ...(copiesItems()
      ? [
          {
            label: t(alone ? "menu.copy" : "menu.copyImage"),
            icon: Copy,
            // Handed over before it is drawn: Safari takes it only in the
            // click itself.
            copy: () => copyItem({ "image/png": pngOf(image) }),
          },
        ]
      : []),
  ];
}

/** A table that has no copy of its own, as lines of cells with tabs between. */
function tableText(table: HTMLTableElement): string {
  return Array.from(table.rows, (row) =>
    Array.from(row.cells, (cell) =>
      cell.textContent.replace(/\s+/gu, " ").trim(),
    ).join("\t"),
  ).join("\n");
}

/** What copies a table better than its text does; see `tableSource`. */
const tables = new WeakMap<Element, () => Promise<boolean>>();

/** A `ref` for a table with a copy of its own, which "Copy table" runs too. */
export function tableSource(copy: () => Promise<boolean>) {
  return (table: HTMLTableElement | null): void => {
    if (table !== null) tables.set(table, copy);
  };
}

/** The exact text of code that shows it otherwise; see `codeSource`. */
const sources = new WeakMap<Element, string>();

/**
 * A `ref` for the `pre` of a code block, whose hidden characters show spelled
 * out: "Copy code" copies `text` instead. Null while only a part shows.
 */
export function codeSource(text: string | null) {
  return (pre: HTMLPreElement | null): void => {
    if (pre === null) return;
    if (text === null) sources.delete(pre);
    else sources.set(pre, text);
  };
}

/** What a file of a message offers; see `fileSource`. */
const files = new WeakMap<Element, () => Section>();

/**
 * A `ref` for the button of a file `name`, whose press saves it: its menu
 * offers that and to copy the name.
 */
export function fileSource(name: string) {
  return (button: HTMLButtonElement | null): void => {
    if (button === null) return;
    files.set(button, () => [
      // The app's window refuses every download (native/src/lib.rs).
      ...(isTauri()
        ? []
        : [
            {
              label: t("menu.save"),
              icon: Download,
              onSelect: () => {
                button.click();
              },
            },
          ]),
      { label: t("menu.copyName"), icon: Copy, copy: name },
    ]);
  };
}

/** For the link and the picture at `target`, not beyond `within`. */
export function linkSections(
  target: Element,
  within: Element | null,
  alone = false,
): readonly Section[] {
  const link = around(target, "a", within);
  const picture = pictureAt(target, within);
  return [
    link === null ? [] : linkActions(link),
    picture === null ? [] : pictureActions(picture, alone),
  ];
}

/**
 * For the one thing at `target`, not beyond `within`: a link or a picture, a
 * file, code or a table. It has a menu of its own, whatever is around it;
 * empty where there is none.
 */
export function ownSections(
  target: Element,
  within: Element | null,
): readonly Section[] {
  const button = around(target, "button", within);
  const own = [
    ...linkSections(target, within, true),
    (button === null ? undefined : files.get(button))?.() ?? [],
  ];
  return own.some((section) => section.length > 0)
    ? own
    : targetSections(target, within, "")
        .filter((section) => section.length > 0)
        .slice(0, 1);
}

/**
 * For all there is at `target`, not beyond `within`: the innermost first.
 * `selected` is the selected text there.
 */
export function targetSections(
  target: Element,
  within: Element | null,
  selected: string,
): readonly Section[] {
  const code = around(target, "pre", within);
  const table = around(target, "table", within);
  return [
    selected === ""
      ? []
      : [{ label: t("menu.copy"), icon: ClipboardCopy, copy: selected }],
    ...linkSections(target, within),
    code === null
      ? []
      : [
          {
            label: t("menu.copyCode"),
            icon: Code,
            copy: sources.get(code) ?? code.textContent,
          },
        ],
    table === null
      ? []
      : [
          {
            label: t("menu.copyTable"),
            icon: Table,
            copy: tables.get(table) ?? tableText(table),
          },
        ],
  ];
}
