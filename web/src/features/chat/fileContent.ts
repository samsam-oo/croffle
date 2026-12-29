/** What a file is by its content, and a name for it the engine takes. */
import { MAX_FILE_NAME } from "../connection";

/** What a long name keeps of its end, with the extension. */
const NAME_END = 28;

type Bytes = Uint8Array<ArrayBuffer>;

function startsWith(bytes: Bytes, first: readonly number[], at = 0): boolean {
  return first.every((byte, index) => bytes[at + index] === byte);
}

/** A ZIP archive, which an .xlsx is. */
export function isZip(bytes: Bytes): boolean {
  return startsWith(bytes, [0x50, 0x4b, 0x03, 0x04]);
}

/** An .xls or .doc, or a newer Office file with a password. */
export function isCompound(bytes: Bytes): boolean {
  return startsWith(bytes, [0xd0, 0xcf, 0x11, 0xe0]);
}

/** How far into a file its PDF header may be. */
const PDF_HEADER = 1024;

export function isPdf(bytes: Bytes): boolean {
  const head = String.fromCharCode(...bytes.subarray(0, PDF_HEADER));
  // Text may also speak of it.
  return (
    head.startsWith("%PDF-") ||
    (head.includes("%PDF-") && utf8Text(bytes) === null)
  );
}

/** The text in `bytes`, or null when they are not UTF-8 without NUL. */
export function utf8Text(bytes: Bytes): string | null {
  if (bytes.includes(0)) return null;
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    return null;
  }
}

/** The brands of HEIC and AVIF in their first box. */
const BRAND = /^ftyp(?:hei[cfmsx]|hev[cmsx]|mif1|msf1|avif|avis)$/u;

/** Whether `bytes`, which are no text, are a picture a browser may open. */
export function isPicture(bytes: Bytes): boolean {
  const text = (at: number, end: number) =>
    String.fromCharCode(...bytes.subarray(at, end));
  return (
    text(0, 4) === "GIF8" ||
    (text(0, 4) === "RIFF" && text(8, 12) === "WEBP") ||
    text(0, 2) === "BM" ||
    BRAND.test(text(4, 12)) ||
    startsWith(bytes, [0x49, 0x49, 0x2a, 0x00]) ||
    startsWith(bytes, [0x4d, 0x4d, 0x00, 0x2a])
  );
}

/** `name` as the engine takes it: not empty, on one line, not too long. */
export function fileName(name: string): string {
  const points = Array.from(name.replace(/[/\\\p{Cc}]/gu, "_"));
  if (points.length === 0) return "file";
  return points.length <= MAX_FILE_NAME
    ? points.join("")
    : [
        ...points.slice(0, MAX_FILE_NAME - NAME_END),
        ...points.slice(-NAME_END),
      ].join("");
}
