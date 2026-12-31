/**
 * Which keys a command may get in Settings → Shortcuts. The usual ones do not
 * have to follow this: an app window gets some keys that a browser keeps.
 */
import {
  SHORTCUTS,
  shortcutAvailable,
  usKey,
  type Binding,
  type Shortcut,
} from "../../ui";

/** Where the keys are pressed. */
export interface Platform {
  readonly apple: boolean;
  /** One of the apps, whose window has no keys of a browser. */
  readonly app: boolean;
  /** An app that zooms the page by keys that never change; see zoom.ts. */
  readonly zooms?: boolean;
  /** Global shortcuts require a modifier even with a function key. */
  readonly global?: boolean;
}

/** Why a command cannot have the keys. */
export type Refusal =
  /** No shortcut can use the key. */
  | "unknown"
  /** Without Ctrl, Command or Alt they would act while typing. */
  | "modifier"
  /** The command takes a digit. */
  | "digit"
  /** They write a character. */
  | "types"
  /** Croffle has a fixed use for them. */
  | "fixed"
  | "editing"
  | "system"
  /** The browser never gives them to a page. */
  | "browser";

/** Keys that do nothing alone, by `event.key`. */
const LONE =
  /^(?:Alt|AltGraph|CapsLock|Control|Fn|HangulMode|Meta|NumLock|Shift)$/u;

// The keys below are as `combination` writes them.
const FIXED = /^(?:F2|(?:Shift\+)?F10)$/u;

/** Another layout has a plus of its own. */
const ZOOM = /^Mod\+(?:0|(?:Shift\+)?[=+-])$/u;

const EDITING =
  /^(?:Mod\+(?:[ACVXZ]|Shift\+[VZ]|(?:Shift\+)?Arrow(?:Up|Down))|(?:Mod|Alt)\+(?:Shift\+)?(?:ArrowLeft|ArrowRight|Home|End))$/u;

const APPLE_SYSTEM =
  /^(?:Mod\+(?:[QHM`]|Alt\+H|Shift\+[Q3-6]|Ctrl\+[FQ])|Ctrl\+Arrow\w+)$/u;
const OTHER_SYSTEM = /^(?:Alt\+F4|Mod\+Alt\+(?:[TL]|Arrow\w+))$/u;

/** Shift and P opens the private window of Firefox. */
const BROWSER_KEEPS = /^(?:Mod\+(?:(?:Shift\+)?[NTW]|Shift\+P)|F11)$/u;

const BROWSER_USES =
  /^(?:Mod\+(?:[RLDPSFGJUOE=\-\d]|Shift\+[RIJCB])|Alt\+[DFE]|F(?:[13567]|12))$/u;

/** Such as `Mod+Shift+K`; Ctrl is `Mod` too, except on Apple systems. */
function combination(
  { key, mod, ctrl, alt, shift, either }: Binding,
  apple: boolean,
): string {
  return [
    (mod === true || either === true || (ctrl === true && !apple)) && "Mod",
    ctrl === true && apple && "Ctrl",
    alt === true && "Alt",
    shift === true && "Shift",
    key,
  ]
    .filter((part) => part !== false)
    .join("+");
}

/**
 * What the key is called: by the Latin letter or, for another layout than the
 * US one, the sign that it types; else by its place, as for Hangul. Shift and
 * Option change signs and digits in ways that differ by layout.
 */
function keyOf(
  { key, code, altKey, shiftKey }: KeyboardEvent,
  usual: string,
  apple: boolean,
): string {
  if (usual === code) return usual;
  if (/^[a-z]$/iu.test(key)) return key.toUpperCase();
  const sign =
    /^[!-~]$/u.test(key) &&
    !code.startsWith("Digit") &&
    !(altKey && apple) &&
    (!shiftKey || code.startsWith("Key"));
  return sign ? key : usual;
}

/**
 * The binding that a key press stands for, for a command with `digits` that
 * of all nine; null while only modifiers are held.
 */
export function pressedBinding(
  event: KeyboardEvent,
  digits: boolean,
  apple: boolean,
): Binding | Refusal | null {
  if (LONE.test(event.key)) return null;
  // The key with the logo of Windows.
  if (event.metaKey && !apple) return "system";
  // As `matchesShortcut`, which never takes these.
  if (!apple && event.getModifierState("AltGraph")) return "types";
  const { code } = event;
  const held = {
    ...((apple ? event.metaKey : event.ctrlKey) && { mod: true }),
    ...(apple && event.ctrlKey && { ctrl: true }),
    ...(event.altKey && { alt: true }),
    ...(event.shiftKey && { shift: true }),
  };
  if (digits) {
    return /^Digit[1-9]$/u.test(code)
      ? { key: "1", code: "Digit1", ...held }
      : "digit";
  }
  const usual = usKey(code);
  return usual === null
    ? "unknown"
    : { key: keyOf(event, usual, apple), code, ...held };
}

/** Why no command can have `binding`, with `digits` any of the nine. */
export function refusalOf(
  binding: Binding,
  { apple, app, zooms = false, global = false }: Platform,
  digits = false,
): Refusal | null {
  if (digits) {
    for (const key of "123456789") {
      const refusal = refusalOf(
        { ...binding, key },
        { apple, app, zooms, global },
      );
      if (refusal !== null) return refusal;
    }
    return null;
  }
  const { key, code, mod, ctrl, alt, either } = binding;
  const keys = combination(binding, apple);
  if (FIXED.test(keys) || (zooms && ZOOM.test(keys))) return "fixed";
  const command = mod === true || ctrl === true || either === true;
  if (!command && alt !== true && (global || !/^F\d+$/u.test(key))) {
    return "modifier";
  }
  if (apple && !command && alt === true && key !== code) return "types";
  if (EDITING.test(keys) || (keys === "Mod+Y" && !apple)) return "editing";
  if ((apple ? APPLE_SYSTEM : OTHER_SYSTEM).test(keys)) return "system";
  if (app) {
    // The menu that the Mac app has from Tauri closes the window with it.
    return apple && keys === "Mod+W" ? "system" : null;
  }
  return BROWSER_KEEPS.test(keys) ||
    (apple ? /^Ctrl\+Page/u : /^Mod\+Page/u).test(keys)
    ? "browser"
    : null;
}

/** Whether the browser has a use for `binding` too, which croffle then takes. */
export function browserUses(
  binding: Binding,
  { apple, app }: Platform,
): boolean {
  return !app && BROWSER_USES.test(combination(binding, apple));
}

/** What is held for `binding`: two ways with `either`. */
function held(
  { mod, ctrl, alt, shift, either }: Binding,
  apple: boolean,
): readonly string[] {
  const rest = `${alt === true ? "Alt" : ""}${shift === true ? "Shift" : ""}`;
  if (either === true) return [`Ctrl${rest}`, `Meta${rest}`];
  const control = ctrl === true || (mod === true && !apple);
  const meta = mod === true && apple;
  return [`${control ? "Ctrl" : ""}${meta ? "Meta" : ""}${rest}`];
}

/** Bindings of a command, whose `digits` stand for all nine. */
export interface Keys {
  readonly bindings: readonly Binding[];
  readonly digits: boolean;
}

/** Whether one key press is both `one` and `other`. */
function overlaps(
  one: Binding,
  other: Binding,
  digits: { readonly one: boolean; readonly other: boolean },
  apple: boolean,
): boolean {
  const both = held(other, apple);
  if (!held(one, apple).some((way) => both.includes(way))) return false;
  if (digits.one && digits.other) return true;
  if (digits.one) return /^[1-9]$/u.test(other.key);
  if (digits.other) return /^[1-9]$/u.test(one.key);
  return one.key === other.key;
}

/** The bindings of `from` that none of `wanted` takes. */
export function bindingsLeft(
  from: Keys,
  wanted: Keys,
  apple: boolean,
): readonly Binding[] {
  const digits = { one: from.digits, other: wanted.digits };
  return from.bindings.filter(
    (binding) =>
      !wanted.bindings.some((taken) => overlaps(binding, taken, digits, apple)),
  );
}

/**
 * The other commands that have any of the keys `wanted` for `name`. Settings
 * search may share workspace keys, but not the global Quick chat shortcut.
 */
export function commandsWith(
  name: Shortcut,
  wanted: Keys,
  keysOf: (other: Shortcut) => Keys,
  apple: boolean,
): readonly Shortcut[] {
  return SHORTCUTS.filter((other) => {
    if (other === name || !shortcutAvailable(other)) return false;
    if (
      (name === "searchSettings" && other !== "quickChat") ||
      (other === "searchSettings" && name !== "quickChat")
    ) {
      return false;
    }
    const own = keysOf(other);
    return bindingsLeft(own, wanted, apple).length < own.bindings.length;
  });
}
