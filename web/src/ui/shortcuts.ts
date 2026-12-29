import { useEffect, useEffectEvent } from "react";

export type Shortcut =
  | "settings"
  | "searchChats"
  | "newChat"
  | "searchSettings"
  | "bold"
  | "italic"
  | "strikethrough"
  | "code"
  | "quote";

/** A key pressed with Ctrl, or Command on Apple systems. */
interface Binding {
  /** The character, as shown. */
  readonly key: string;
  /** Its place on a US keyboard, for layouts that do not type it. */
  readonly code: string;
  readonly shift?: true;
  /** Takes Ctrl and Command alike on every system. */
  readonly either?: true;
}

/** Each shortcut's bindings, the primary one first. */
const BINDINGS: Readonly<Record<Shortcut, readonly Binding[]>> = {
  settings: [{ key: ",", code: "Comma" }],
  searchChats: [{ key: "K", code: "KeyK" }],
  newChat: [
    { key: "N", code: "KeyN" },
    // Browsers may keep the first for their own new window.
    { key: "O", code: "KeyO", shift: true },
  ],
  searchSettings: [{ key: "F", code: "KeyF", either: true }],
  bold: [{ key: "B", code: "KeyB" }],
  italic: [{ key: "I", code: "KeyI" }],
  strikethrough: [{ key: "X", code: "KeyX", shift: true }],
  code: [{ key: "E", code: "KeyE", shift: true }],
  quote: [{ key: "9", code: "Digit9", shift: true }],
};

/** Whether shortcuts use Command instead of Ctrl, as on Apple systems. */
function apple(): boolean {
  return /Mac|iPhone|iPad|iPod/u.test(navigator.userAgent);
}

/**
 * The shortcut as shown beside its action: `⌘N / ⇧⌘O`, or
 * `Ctrl+N / Ctrl+Shift+O`.
 */
export function shortcutLabel(name: Shortcut): string {
  const mac = apple();
  return BINDINGS[name]
    .map(({ key, shift }) =>
      mac
        ? `${shift ? "⇧" : ""}⌘${key}`
        : `Ctrl+${shift ? "Shift+" : ""}${key}`,
    )
    .join(" / ");
}

/** The shortcut for `aria-keyshortcuts`. */
export function shortcutAria(name: Shortcut): string {
  const modifier = apple() ? "Meta" : "Control";
  return BINDINGS[name]
    .map(({ key, shift, either }) => {
      const rest = `${shift ? "Shift+" : ""}${key}`;
      return either ? `Control+${rest} Meta+${rest}` : `${modifier}+${rest}`;
    })
    .join(" ");
}

/** Whether an input method takes the key press. */
export function composes(event: globalThis.KeyboardEvent): boolean {
  // Some browsers mark such a press only by the legacy key code 229.
  const legacy: { readonly keyCode: number } = event;
  return event.isComposing || event.key === "Process" || legacy.keyCode === 229;
}

/** Whether the key pressed, apart from its modifiers, is the binding's. */
function pressesKey(
  event: globalThis.KeyboardEvent,
  { key, code }: Binding,
): boolean {
  // Shift turns a digit into another character, which differs by layout.
  // Any other key goes by what the layout types, or by its place where that
  // is no Latin character.
  if (code.startsWith("Digit")) {
    return event.code === code || event.key === key;
  }
  return /^[!-~]$/u.test(event.key)
    ? event.key.toUpperCase() === key
    : event.code === code;
}

/**
 * Whether a key press is the shortcut, with exactly its modifiers. Presses
 * already handled or taken by an input method never are. A held key keeps
 * matching, so that the caller can keep the browser's own action from it;
 * act only while `event.repeat` is false.
 */
export function matchesShortcut(
  event: globalThis.KeyboardEvent,
  name: Shortcut,
): boolean {
  // First, as plain typing ends here.
  if (
    event.ctrlKey === event.metaKey ||
    event.altKey ||
    event.defaultPrevented ||
    composes(event)
  ) {
    return false;
  }
  return BINDINGS[name].some(
    (binding) =>
      event.shiftKey === (binding.shift ?? false) &&
      pressesKey(event, binding) &&
      (binding.either === true || event.metaKey === apple()),
  );
}

/** What takes every key while it is open: a modal dialog, or a menu. */
const MODAL =
  '[role="dialog"][data-state="open"], [aria-modal="true"], [role="menu"]';

/** Whether a modal dialog or a menu is open. */
export function modalOpen(): boolean {
  return document.querySelector(MODAL) !== null;
}

/** Fields that keep their keys, unless marked with `OPT_IN`. */
const EDITABLE = "input, textarea, select, [contenteditable]";

/** On a field whose user may also want the workspace's shortcuts. */
const OPT_IN = "[data-workspace-shortcuts]";

/** Whether the workspace may act on a key press at `target`. */
function reachesWorkspace(target: EventTarget | null): boolean {
  const field = target instanceof Element ? target.closest(EDITABLE) : null;
  return (field === null || field.matches(OPT_IN)) && !modalOpen();
}

/**
 * Runs `write` on Backspace outside a field, where it can only be meant for
 * one: some browsers, and the Linux app, would go back a page instead. They
 * never do, also while a modal dialog or menu keeps `write` from running.
 */
export function useBackspaceToWrite(write: () => void): void {
  const press = useEffectEvent((event: KeyboardEvent) => {
    const { target } = event;
    if (
      event.key !== "Backspace" ||
      event.altKey ||
      event.ctrlKey ||
      event.metaKey ||
      event.defaultPrevented ||
      (target instanceof Element && target.matches(":read-write"))
    ) {
      return;
    }
    event.preventDefault();
    if (!event.repeat && reachesWorkspace(target)) {
      write();
    }
  });
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      press(event);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
    };
  }, []);
}

/**
 * Runs `action` on the shortcut, anywhere in the workspace. While `action`
 * is null, a modal dialog or menu is open, or the focus is in a field
 * without `data-workspace-shortcuts`, the key press is left alone. It
 * listens last, on the window, so whatever handles or stops the press before
 * (a remote screen or browser under control) keeps it. A held key acts once.
 */
export function useWorkspaceShortcut(
  name: "settings" | "searchChats" | "newChat",
  action: (() => void) | null,
): void {
  /** Whether the press was taken. */
  const press = useEffectEvent((event: KeyboardEvent): boolean => {
    if (action === null || !reachesWorkspace(event.target)) {
      return false;
    }
    event.preventDefault();
    action();
    return true;
  });
  useEffect(() => {
    let taken = false;
    const onKeyDown = (event: KeyboardEvent) => {
      if (!matchesShortcut(event, name)) {
        return;
      }
      if (!event.repeat) {
        taken = press(event);
      } else if (taken) {
        // Also under the dialog it opened, where the browser would act.
        event.preventDefault();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [name]);
}
