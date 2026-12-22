/**
 * What the user does over the picture of a bot's browser, as the viewer
 * actions of `GET /api/nodes/{id}/browser/{bot}` (ADR 0079).
 */

/** One change the user makes in the browser while in control. */
export type BrowserAction =
  | { readonly type: "pointer"; readonly x: number; readonly y: number }
  | { readonly type: "scroll"; readonly delta: number }
  | { readonly type: "type"; readonly text: string }
  | { readonly type: "press"; readonly key: string }
  | { readonly type: "open" | "new_tab"; readonly url: string }
  | { readonly type: "tab"; readonly index: number }
  | { readonly type: "close_tab" | "back" | "forward" | "reload" };

/**
 * Most UTF-8 bytes of text in one `type` action. Even with every byte
 * escaped in JSON, the message stays within the engine's 16 KiB.
 */
export const MAX_TYPE_BYTES = 4096;
/** Farthest one `scroll` action goes either way, in page pixels. */
export const MAX_SCROLL = 5000;
/** Longest address the user can enter, in bytes; the node's own limit. */
export const MAX_ADDRESS = 4096;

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
 * The page pixel under a point of the window, for a `picture` centered whole
 * inside `box` (`object-contain`); null beside the picture.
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
