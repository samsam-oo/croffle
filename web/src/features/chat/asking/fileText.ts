/** Files a user answers with: their text alone, read in this page. */
import { byteLength } from "../text";
import type { FileValue } from "./types";
import { MAX_XLSX_BYTES, WorkbookError, workbookText } from "./xlsx";

/** Largest text of a file answer, in bytes of UTF-8. */
export const MAX_FILE_BYTES = 16 * 1024;
/** Longest file name, in code points. */
const MAX_NAME = 128;
/** What a long name keeps of its end, with the extension. */
const NAME_END = 28;

const TOO_LONG =
  "This file holds more than 16 KB of text. Choose a smaller one.";
const NO_TEXT = "Only text, CSV, and Excel (.xlsx) files can be sent.";
const OLD_WORKBOOK =
  "Old or password-protected Office files cannot be read. Save it as .xlsx without a password, or as CSV.";

/** First bytes of a ZIP archive, which an .xlsx is. */
const ZIP = [0x50, 0x4b, 0x03, 0x04];
/** First bytes of an .xls, and of an .xlsx with a password. */
const COMPOUND = [0xd0, 0xcf, 0x11, 0xe0];

/** A name the engine takes, with the extension of a workbook's new form. */
function nameOf(file: File, workbook: boolean): string {
  const base = file.name.replace(/[/\\\p{Cc}]/gu, "_");
  const name = Array.from(
    workbook ? `${base.replace(/\.xls[xm]$/iu, "")}.csv` : base,
  );
  if (name.length === 0) return "file";
  return name.length <= MAX_NAME
    ? name.join("")
    : [...name.slice(0, MAX_NAME - NAME_END), ...name.slice(-NAME_END)].join(
        "",
      );
}

/** The name and text of `file`, or why it is none to send. */
export async function readFile(file: File): Promise<FileValue | string> {
  if (file.size > MAX_XLSX_BYTES) return TOO_LONG;
  let content: string;
  let workbook: boolean;
  try {
    const bytes = new Uint8Array(await file.arrayBuffer());
    if (COMPOUND.every((byte, index) => bytes[index] === byte)) {
      return OLD_WORKBOOK;
    }
    // What is in a file decides, never its name or the type it claims.
    workbook = ZIP.every((byte, index) => bytes[index] === byte);
    content = workbook
      ? await workbookText(bytes, MAX_FILE_BYTES)
      : new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch (error) {
    // Else it is not UTF-8, a folder, or gone.
    return error instanceof WorkbookError ? error.message : NO_TEXT;
  }
  if (content.includes("\0")) return NO_TEXT;
  if (content.trim() === "") return "This file is empty.";
  return byteLength(content) > MAX_FILE_BYTES
    ? TOO_LONG
    : { name: nameOf(file, workbook), content };
}
