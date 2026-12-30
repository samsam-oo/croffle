import { isTauri } from "@tauri-apps/api/core";
import { useEffect, useEffectEvent, useSyncExternalStore } from "react";

import type { PlainKey } from "../i18n";
import { loadShortcuts, saveShortcuts } from "../preferences";

/** The groups of the list in Settings, in its order. */
export const SHORTCUT_GROUPS = [
  { id: "app", title: "shortcuts.group.app" },
  { id: "chats", title: "shortcuts.group.chats" },
  { id: "chat", title: "shortcuts.group.chat" },
  { id: "writing", title: "shortcuts.group.writing" },
] as const satisfies readonly { id: string; title: PlainKey }[];

/**
 * A key pressed with its modifiers, exactly. `mod` is Command on Apple
 * systems and Ctrl elsewhere; `ctrl` is the Control key of an Apple keyboard.
 */
export interface Binding {
  /** The character, as shown; a key without one has the name of `code`. */
  readonly key: string;
  /** Its place on a US keyboard, for layouts that do not type it. */
  readonly code: string;
  readonly mod?: boolean;
  readonly ctrl?: boolean;
  readonly alt?: boolean;
  readonly shift?: boolean;
  /** Takes Ctrl and Command alike on every system. */
  readonly either?: boolean;
}

interface Command {
  readonly group: (typeof SHORTCUT_GROUPS)[number]["id"];
  readonly title: PlainKey;
  /** The usual bindings, the primary one first. */
  readonly keys: readonly Binding[];
  /** Those on Apple systems, where they differ. */
  readonly apple?: readonly Binding[];
  /** `Digit1` stands for the digits 1 to 9, one for each place. */
  readonly digits?: true;
}

/** Everything with a shortcut, in the order of the list in Settings. */
const COMMANDS = {
  newChat: {
    group: "app",
    title: "shortcuts.newChat",
    keys: [
      { key: "N", code: "KeyN", mod: true },
      // Browsers may keep the first for their own new window.
      { key: "O", code: "KeyO", mod: true, shift: true },
    ],
  },
  quickChat: {
    group: "app",
    title: "shortcuts.quickChat",
    keys: [{ key: "Space", code: "Space", mod: true, alt: true }],
    apple: [{ key: "Space", code: "Space", alt: true, shift: true }],
  },
  searchChats: {
    group: "app",
    title: "shortcuts.searchChats",
    keys: [{ key: "K", code: "KeyK", mod: true }],
  },
  inbox: {
    group: "app",
    title: "shortcuts.inbox",
    keys: [{ key: "A", code: "KeyA", mod: true, shift: true }],
  },
  settings: {
    group: "app",
    title: "shortcuts.settings",
    keys: [{ key: ",", code: "Comma", mod: true }],
  },
  searchSettings: {
    group: "app",
    title: "shortcuts.searchSettings",
    keys: [{ key: "F", code: "KeyF", either: true }],
  },
  shortcuts: {
    group: "app",
    title: "shortcuts.shortcuts",
    keys: [{ key: "/", code: "Slash", mod: true }],
  },
  previousChat: {
    group: "chats",
    title: "shortcuts.previousChat",
    keys: [{ key: "ArrowUp", code: "ArrowUp", alt: true }],
  },
  nextChat: {
    group: "chats",
    title: "shortcuts.nextChat",
    keys: [{ key: "ArrowDown", code: "ArrowDown", alt: true }],
  },
  nextUnread: {
    group: "chats",
    title: "shortcuts.nextUnread",
    keys: [{ key: "ArrowDown", code: "ArrowDown", alt: true, shift: true }],
  },
  numberedChat: {
    group: "chats",
    title: "shortcuts.numberedChat",
    // Neither switches the tabs of a browser.
    keys: [{ key: "1", code: "Digit1", alt: true }],
    apple: [{ key: "1", code: "Digit1", ctrl: true }],
    digits: true,
  },
  pinChat: {
    group: "chats",
    title: "shortcuts.pinChat",
    keys: [{ key: "L", code: "KeyL", mod: true, shift: true }],
  },
  archiveChat: {
    group: "chats",
    title: "shortcuts.archiveChat",
    keys: [{ key: "H", code: "KeyH", mod: true, shift: true }],
  },
  compactChats: {
    group: "chats",
    title: "shortcuts.compactChats",
    keys: [{ key: "S", code: "KeyS", mod: true, shift: true }],
  },
  stop: {
    group: "chat",
    title: "shortcuts.stop",
    keys: [{ key: ".", code: "Period", mod: true }],
  },
  chooseModel: {
    group: "chat",
    title: "shortcuts.chooseModel",
    keys: [{ key: "M", code: "KeyM", mod: true, shift: true }],
  },
  screen: {
    group: "chat",
    title: "shortcuts.screen",
    keys: [{ key: "D", code: "KeyD", mod: true, shift: true }],
  },
  copyReply: {
    group: "chat",
    title: "shortcuts.copyReply",
    keys: [{ key: "C", code: "KeyC", mod: true, shift: true }],
  },
  bold: {
    group: "writing",
    title: "shortcuts.bold",
    keys: [{ key: "B", code: "KeyB", mod: true }],
  },
  italic: {
    group: "writing",
    title: "shortcuts.italic",
    keys: [{ key: "I", code: "KeyI", mod: true }],
  },
  strikethrough: {
    group: "writing",
    title: "shortcuts.strikethrough",
    keys: [{ key: "X", code: "KeyX", mod: true, shift: true }],
  },
  code: {
    group: "writing",
    title: "shortcuts.code",
    keys: [{ key: "E", code: "KeyE", mod: true, shift: true }],
  },
  quote: {
    group: "writing",
    title: "shortcuts.quote",
    keys: [{ key: "9", code: "Digit9", mod: true, shift: true }],
  },
} as const satisfies Readonly<Record<string, Command>>;

export type Shortcut = keyof typeof COMMANDS;

/** Those that act anywhere in the workspace; see `useWorkspaceShortcut`. */
export type WorkspaceShortcut = Exclude<
  Shortcut,
  | "quickChat"
  | "searchSettings"
  | "bold"
  | "italic"
  | "strikethrough"
  | "code"
  | "quote"
>;

export const SHORTCUTS = Object.keys(COMMANDS) as readonly Shortcut[];

export function shortcutCommand(name: Shortcut): Command {
  return COMMANDS[name];
}

/** Whether shortcuts use Command; the native platform marker takes priority. */
export function apple(): boolean {
  const platform = document.documentElement.dataset["croffleQuickChat"];
  if (platform === "macos" || platform === "windows") {
    return platform === "macos";
  }
  return /Mac|iPhone|iPad|iPod/u.test(navigator.userAgent);
}

/** Only the capable desktop main window registers a global shortcut. */
export function quickChatPlatform(): "macos" | "windows" | null {
  const { croffleQuickChat, croffleQuickWindow } =
    document.documentElement.dataset;
  return isTauri() &&
    croffleQuickWindow !== "true" &&
    (croffleQuickChat === "macos" || croffleQuickChat === "windows")
    ? croffleQuickChat
    : null;
}

/** Unsupported apps and browsers keep the choice without offering it. */
export function shortcutAvailable(name: Shortcut): boolean {
  return name !== "quickChat" || quickChatPlatform() !== null;
}

const PUNCTUATION: Readonly<Record<string, string>> = {
  Backquote: "`",
  Minus: "-",
  Equal: "=",
  BracketLeft: "[",
  BracketRight: "]",
  Backslash: "\\",
  Semicolon: ";",
  Quote: "'",
  Comma: ",",
  Period: ".",
  Slash: "/",
};

const DIGITS = Array.from("123456789");

/** How keys without a character are shown; others go by their name. */
const SHOWN: Readonly<Record<string, string>> = {
  Space: "Space",
  ArrowUp: "↑",
  ArrowDown: "↓",
  ArrowLeft: "←",
  ArrowRight: "→",
  PageUp: "Page Up",
  PageDown: "Page Down",
};

/**
 * What the key at `code` types on a US keyboard, or its name if it types
 * nothing; null for a key that no shortcut can use.
 */
export function usKey(code: string): string | null {
  const typed = /^(?:Key([A-Z])|Digit(\d))$/u.exec(code);
  if (typed !== null) return typed[1] ?? typed[2] ?? null;
  if (
    code in SHOWN ||
    code === "Home" ||
    code === "End" ||
    /^F(?:[1-9]|1[0-2])$/u.test(code)
  ) {
    return code;
  }
  return PUNCTUATION[code] ?? null;
}

/** Such as `Mod+Shift+KeyK`, then the character if a US keyboard has another. */
function write(binding: Binding): string {
  const { key, code, mod, ctrl, alt, shift, either } = binding;
  const place = [
    either === true && "Either",
    mod === true && "Mod",
    ctrl === true && "Ctrl",
    alt === true && "Alt",
    shift === true && "Shift",
    code,
  ]
    .filter((part) => part !== false)
    .join("+");
  return key === usKey(code) ? place : `${place} ${key}`;
}

function read(text: string): Binding | null {
  const [place = "", key] = text.split(" ");
  const parts = place.split("+");
  const code = parts.pop() ?? "";
  const usual = usKey(code);
  if (usual === null || (key !== undefined && !/^[!-~]$/u.test(key))) {
    return null;
  }
  return {
    key: key ?? usual,
    code,
    ...(parts.includes("Either") && { either: true }),
    ...(parts.includes("Mod") && { mod: true }),
    ...(parts.includes("Ctrl") && { ctrl: true }),
    ...(parts.includes("Alt") && { alt: true }),
    ...(parts.includes("Shift") && { shift: true }),
  };
}

/** The bindings changed on this device, as they are kept. */
let chosen: Readonly<Record<string, readonly string[]>> | null = null;
/** The same as bindings, and what the hooks return: new with each change. */
let bindings = new Map<Shortcut, readonly Binding[]>();
let shown: ShortcutTexts | null = null;
const listeners = new Set<() => void>();

function kept(): Readonly<Record<string, readonly string[]>> {
  chosen ??= loadShortcuts();
  return chosen;
}

function refresh(): void {
  bindings = new Map();
  shown = null;
  for (const notify of listeners) notify();
}

/** Takes in a change in another tab. */
function onStorage(): void {
  const next = loadShortcuts();
  if (JSON.stringify(next) === JSON.stringify(chosen)) return;
  chosen = next;
  refresh();
}

function subscribe(onChange: () => void): () => void {
  if (listeners.size === 0) window.addEventListener("storage", onStorage);
  listeners.add(onChange);
  return () => {
    listeners.delete(onChange);
    if (listeners.size === 0) window.removeEventListener("storage", onStorage);
  };
}

export function defaultBindings(name: Shortcut): readonly Binding[] {
  const { keys, apple: own }: Command = COMMANDS[name];
  return apple() ? (own ?? keys) : keys;
}

/** The bindings of `name` now, the primary one first; empty without any. */
export function shortcutBindings(name: Shortcut): readonly Binding[] {
  let found = bindings.get(name);
  if (found === undefined) {
    const own = kept()[name];
    found =
      own === undefined
        ? defaultBindings(name)
        : own.map(read).filter((binding) => binding !== null);
    bindings.set(name, found);
  }
  return found;
}

/** Whether `name` was changed on this device. */
export function isShortcutChanged(name: Shortcut): boolean {
  return kept()[name] !== undefined;
}

/**
 * Gives each shortcut in `changes` its bindings at once, everywhere, and
 * keeps them on this device: none with an empty list, the usual ones with
 * null.
 */
export function changeShortcuts(
  changes: Readonly<Partial<Record<Shortcut, readonly Binding[] | null>>>,
): void {
  const all = new Map(Object.entries(kept()));
  for (const [name, own] of Object.entries(changes)) {
    if (own === null) all.delete(name);
    else all.set(name, own.map(write));
  }
  const next = Object.fromEntries(all);
  chosen = next;
  saveShortcuts(next);
  refresh();
}

/** Gives every shortcut its usual bindings again. */
export function resetShortcuts(): void {
  chosen = {};
  saveShortcuts(chosen);
  refresh();
}

/** A binding as shown: `⇧⌘O`, or `Ctrl+Shift+O`. */
export function bindingLabel(binding: Binding, digits = false): string {
  const { code, mod, ctrl, alt, shift, either } = binding;
  const key = digits ? "1–9" : (SHOWN[code] ?? binding.key);
  const command = mod === true || either === true;
  return apple()
    ? `${ctrl ? "⌃" : ""}${alt ? "⌥" : ""}${shift ? "⇧" : ""}${command ? "⌘" : ""}${key}`
    : `${command || ctrl ? "Ctrl+" : ""}${alt ? "Alt+" : ""}${shift ? "Shift+" : ""}${key}`;
}

/** The shortcut as shown beside its action: `⌘N / ⇧⌘O`; undefined for none. */
export function shortcutLabel(name: Shortcut): string | undefined {
  const digits = shortcutCommand(name).digits;
  const label = shortcutBindings(name)
    .map((binding) => bindingLabel(binding, digits))
    .join(" / ");
  return label === "" ? undefined : label;
}

/** The shortcut for `aria-keyshortcuts`; undefined for none. */
export function shortcutAria(name: Shortcut): string | undefined {
  const digits = shortcutCommand(name).digits === true;
  const aria = shortcutBindings(name)
    .flatMap(({ key, mod, ctrl, alt, shift, either }) => {
      const rest = `${alt ? "Alt+" : ""}${shift ? "Shift+" : ""}`;
      const keys = digits ? DIGITS : [key];
      const held =
        either === true
          ? ["Control+", "Meta+"]
          : [
              `${ctrl === true || (mod === true && !apple()) ? "Control+" : ""}${mod === true && apple() ? "Meta+" : ""}`,
            ];
      return keys.flatMap((typed) =>
        held.map((modifier) => `${modifier}${rest}${typed}`),
      );
    })
    .join(" ");
  return aria === "" ? undefined : aria;
}

interface ShortcutTexts {
  readonly label: typeof shortcutLabel;
  readonly aria: typeof shortcutAria;
}

function texts(): ShortcutTexts {
  shown ??= { label: shortcutLabel, aria: shortcutAria };
  return shown;
}

/**
 * `shortcutLabel` and `shortcutAria` for a component, which renders again
 * when a shortcut changes. Another object then, for dependencies.
 */
export function useShortcuts(): ShortcutTexts {
  return useSyncExternalStore(subscribe, texts);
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
  if (key === code) {
    return event.code === code || event.key === code;
  }
  // Shift turns a digit or a sign into another character, which differs by
  // layout, and so does Option on a Mac. Any other key goes by what the
  // layout types, or by its place where that is no Latin character.
  if (code.startsWith("Digit")) {
    return event.code === code || event.key === key;
  }
  const letter = /^[A-Z]$/u.test(key);
  return /^[!-~]$/u.test(event.key) &&
    (letter || !event.shiftKey) &&
    !(event.altKey && apple())
    ? event.key.toUpperCase() === key
    : event.code === code;
}

function holds(
  event: globalThis.KeyboardEvent,
  { mod = false, ctrl = false, alt = false, shift = false, either }: Binding,
): boolean {
  const mac = apple();
  return (
    event.shiftKey === shift &&
    event.altKey === alt &&
    (either === true
      ? event.ctrlKey !== event.metaKey
      : event.metaKey === (mac && mod) &&
        event.ctrlKey === (mac ? ctrl : mod || ctrl))
  );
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
    (!event.ctrlKey &&
      !event.metaKey &&
      !event.altKey &&
      !/^F\d/u.test(event.key)) ||
    event.defaultPrevented ||
    // Writes a character, though Windows reports it as Ctrl with Alt. On a
    // Mac, Firefox calls Option so.
    (!apple() && event.getModifierState("AltGraph")) ||
    composes(event)
  ) {
    return false;
  }
  const digits = shortcutCommand(name).digits === true;
  return shortcutBindings(name).some(
    (binding) =>
      holds(event, binding) &&
      (digits ? digitOf(event) > 0 : pressesKey(event, binding)),
  );
}

/** The digit 1 to 9 of a key press in the row above the letters, else 0. */
function digitOf({ code }: globalThis.KeyboardEvent): number {
  return Number(/^Digit([1-9])$/u.exec(code)?.[1] ?? 0);
}

/** What takes every key while it is open: a modal dialog, or a menu. */
const MODAL =
  '[role="dialog"][data-state="open"], [aria-modal="true"], [role="menu"]';

/** Whether a modal dialog or a menu is open. */
export function modalOpen(): boolean {
  return document.querySelector(MODAL) !== null;
}

/** Wide Settings covers the workspace; its phone tab keeps navigation keys. */
function workspaceCovered(): boolean {
  const settings = document.querySelector('[data-slot="settings-body"]');
  return (
    modalOpen() || settings?.closest("[data-workspace-settings-tab]") === null
  );
}

/** Fields that keep their keys, unless marked with `OPT_IN`. */
const EDITABLE = "input, textarea, select, [contenteditable]";

/** On a field whose user may also want the workspace's shortcuts. */
const OPT_IN = "[data-workspace-shortcuts]";

/** Around a remote screen or browser under control, with its buttons. */
const REMOTE = "[data-remote-keys]";

/** Whether the workspace may act on a key press at `target`. */
function reachesWorkspace(target: EventTarget | null): boolean {
  const element = target instanceof Element ? target : null;
  const field = element?.closest(EDITABLE) ?? null;
  return (
    (field === null || field.matches(OPT_IN)) &&
    (element?.closest(REMOTE) ?? null) === null &&
    !workspaceCovered()
  );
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

/** What each shortcut does now, the latest last; see `workspaceAction`. */
const actions = new Map<WorkspaceShortcut, Set<() => void>>();

/**
 * What the shortcut `name` would do now, for a menu that offers it too; null
 * where it does nothing.
 */
export function workspaceAction(name: WorkspaceShortcut): (() => void) | null {
  return workspaceCovered()
    ? null
    : ([...(actions.get(name) ?? [])].at(-1) ?? null);
}

/**
 * Runs `action` on the shortcut, anywhere in the workspace, with the digit
 * pressed for one of several places (`numberedChat`), else 0. While `action`
 * is null, wide Settings, a modal dialog or menu is open, or the focus is in a field
 * without `data-workspace-shortcuts`, the key press is left alone. It
 * listens last, on the window, so whatever handles or stops the press before
 * (a remote screen or browser under control) keeps it. A held key acts once.
 * Menus offer it as well while there is an `action` (`workspaceAction`).
 */
export function useWorkspaceShortcut(
  name: WorkspaceShortcut,
  action: ((digit: number) => void) | null,
): void {
  /** Whether the press was taken. */
  const press = useEffectEvent((event: KeyboardEvent): boolean => {
    if (action === null || !reachesWorkspace(event.target)) {
      return false;
    }
    event.preventDefault();
    action(digitOf(event));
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
  const run = useEffectEvent(() => {
    action?.(0);
  });
  const offered = action !== null;
  useEffect(() => {
    if (!offered) return;
    const own = () => {
      run();
    };
    const all = actions.get(name) ?? new Set();
    actions.set(name, all.add(own));
    return () => {
      all.delete(own);
    };
  }, [name, offered]);
}
