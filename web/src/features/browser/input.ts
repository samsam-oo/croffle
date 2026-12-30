/**
 * What the user does over the picture of a bot's browser, as the viewer
 * actions of the browser socket in `session.ts` (ADR 0079).
 */

/** One change the user makes in the browser while in control. */
export type BrowserAction =
  | {
      readonly type: "pointer";
      readonly x: number;
      readonly y: number;
      /** Left out for the left one. */
      readonly button?: "right";
    }
  | { readonly type: "scroll"; readonly delta: number }
  | { readonly type: "type"; readonly text: string }
  | { readonly type: "press"; readonly key: string }
  | { readonly type: "open" | "new_tab"; readonly url: string }
  | { readonly type: "tab"; readonly index: number }
  | { readonly type: "zoom"; readonly percent: number }
  /** Closes the active tab, or the one with the id `tab`. */
  | { readonly type: "close_tab"; readonly tab?: string }
  | { readonly type: "back" | "forward" | "reload" };

/**
 * Most UTF-8 bytes of text in one `type` action. Even with every byte
 * escaped in JSON, the message stays within the engine's 16 KiB.
 */
export const MAX_TYPE_BYTES = 4096;
/** Farthest one `scroll` action goes either way, in page pixels. */
export const MAX_SCROLL = 5000;
/** Longest address the user can enter, in bytes; the node's own limit. */
export const MAX_ADDRESS = 4096;

/** Page zooms in percent, the only ones that the engine takes. */
const ZOOMS = [50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200] as const;
/** Page pixels across the picture of a page at 100 %. */
const FULL_WIDTH = 1280;

/** Keys sent by name; every other one types its text or stays local. */
const NAMED: Readonly<Record<string, true>> = {
  Enter: true,
  Tab: true,
  Escape: true,
  Backspace: true,
  Delete: true,
  ArrowUp: true,
  ArrowDown: true,
  ArrowLeft: true,
  ArrowRight: true,
  Home: true,
  End: true,
  PageUp: true,
  PageDown: true,
};

const encoder = new TextEncoder();

export function byteLength(text: string): number {
  return encoder.encode(text).length;
}

/** The held keys of a key event that `pageKey` reads. */
export type KeyPress = Pick<
  KeyboardEvent,
  "key" | "code" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey"
>;

/**
 * The `press` key of a key event, or null for one whose text arrives as
 * input instead. Command stands for Control, which the browser on the node
 * listens to. A paste stays local, so that it types this device's clipboard.
 */
export function pageKey(event: KeyPress): string | null {
  const command = event.ctrlKey || event.metaKey;
  const prefix = (shift: boolean) =>
    `${command ? "Control+" : ""}${event.altKey ? "Alt+" : ""}${shift ? "Shift+" : ""}`;
  if (NAMED[event.key] === true) {
    return prefix(event.shiftKey) + event.key;
  }
  // With both held, AltGr is writing a character.
  if (!command || event.altKey) {
    return null;
  }
  // Another script's layout still means the Latin letter on the key.
  const letter = /^[a-z0-9]$/i.test(event.key)
    ? event.key.toLowerCase()
    : /^Key([A-Z])$/.exec(event.code)?.[1]?.toLowerCase();
  return letter === undefined || letter === "v"
    ? null
    : prefix(event.shiftKey) + letter;
}

/** One zoom further out or in, or back to 100 %. */
export type ZoomStep = -1 | 0 | 1;

/**
 * The zoom step of a key event, or null for any other key: Command or Control
 * with plus (also unshifted, as `=`), minus, or zero, on the number pad too.
 */
export function zoomKey(event: KeyPress): ZoomStep | null {
  // With both held, AltGr is writing a character.
  if (!(event.ctrlKey || event.metaKey) || event.altKey) {
    return null;
  }
  switch (event.key) {
    case "+":
    case "=":
      return 1;
    case "-":
    case "_":
      return -1;
    case "0":
      return 0;
  }
  // Some layouts write a zero only with Shift.
  if (event.code === "Digit0" && !event.shiftKey) {
    return 0;
  }
  // Another script's layout, or an input method that keeps the key to itself,
  // still means the sign on the key. An accented letter there does not.
  if (
    event.key === "Process" ||
    /^(?!\p{Script=Latin})[\p{L}\p{M}]$/u.test(event.key)
  ) {
    switch (event.code) {
      case "Equal":
      case "NumpadAdd":
        return 1;
      case "Minus":
      case "NumpadSubtract":
        return -1;
      case "Numpad0":
        return 0;
    }
  }
  return null;
}

/** The zoom of a page whose picture is `width` pixels wide, or the nearest. */
export function pictureZoom(width: number): number {
  const off = (percent: number) =>
    Math.abs((FULL_WIDTH * 100) / percent - width);
  return ZOOMS.reduce<number>(
    (best, percent) => (off(percent) < off(best) ? percent : best),
    100,
  );
}

/** The zoom one `step` from `percent`, or `percent` itself at either end. */
export function nextZoom(percent: number, step: ZoomStep): number {
  if (step === 0) {
    return 100;
  }
  const next =
    step > 0
      ? ZOOMS.find((zoom) => zoom > percent)
      : ZOOMS.findLast((zoom) => zoom < percent);
  return next ?? percent;
}

/**
 * Cuts `text` into `type` texts, never within a character. Control
 * characters other than tabs and line breaks are left out.
 */
export function typedParts(text: string): string[] {
  const clean = text
    .replace(/\r\n?/g, "\n")
    .replace(/\p{Cc}/gu, (char) =>
      char === "\n" || char === "\t" ? char : "",
    );
  if (byteLength(clean) <= MAX_TYPE_BYTES) {
    return clean === "" ? [] : [clean];
  }
  const parts: string[] = [];
  let part = "";
  let size = 0;
  for (const char of clean) {
    const bytes = byteLength(char);
    if (size + bytes > MAX_TYPE_BYTES) {
      parts.push(part);
      part = "";
      size = 0;
    }
    part += char;
    size += bytes;
  }
  parts.push(part);
  return parts;
}

interface Size {
  readonly width: number;
  readonly height: number;
}

/** CSS pixels per page pixel of a picture shown whole inside `box`. */
export function pictureScale(box: Size, picture: Size): number {
  return Math.min(box.width / picture.width, box.height / picture.height);
}

/**
 * The page pixel under a point of the window, for a `picture` shown whole in
 * the middle of `box` (`object-contain`); null in the letterboxing around it.
 * An enlarged picture has an enlarged `box`, so nothing else changes.
 */
export function pagePoint(
  box: Size & { readonly left: number; readonly top: number },
  picture: Size,
  clientX: number,
  clientY: number,
): { x: number; y: number } | null {
  const scale = pictureScale(box, picture);
  if (!(scale > 0)) {
    return null;
  }
  const x = Math.floor(
    (clientX - box.left - (box.width - picture.width * scale) / 2) / scale,
  );
  const y = Math.floor(
    (clientY - box.top - (box.height - picture.height * scale) / 2) / scale,
  );
  return x >= 0 && y >= 0 && x < picture.width && y < picture.height
    ? { x, y }
    : null;
}

/**
 * The web address the user entered, `https` unless it names a scheme; null
 * for anything but `http` and `https` or with a login inside.
 */
export function webAddress(input: string): string | null {
  const text = input.trim();
  if (text === "") {
    return null;
  }
  let url: URL;
  try {
    url = new URL(
      /^[a-z][a-z0-9+.-]*:\/\//i.test(text) ? text : `https://${text}`,
    );
  } catch {
    return null;
  }
  return (url.protocol === "https:" || url.protocol === "http:") &&
    url.username === "" &&
    url.password === "" &&
    // Always ASCII, so its length is its bytes.
    url.href.length <= MAX_ADDRESS
    ? url.href
    : null;
}
