/** Files a user answers with: their text alone, read in this page. */
import { fileName, isCompound, isZip } from "../fileContent";
import { byteLength } from "../text";
import type { FileValue } from "./types";
import { MAX_XLSX_BYTES, WorkbookError, workbookText } from "./xlsx";

/** Largest text of a file answer, in bytes of UTF-8. */
export const MAX_FILE_BYTES = 16 * 1024;

const TOO_LONG = "More than 16 KB of text. Choose a smaller file.";
const NO_TEXT = "Only text, CSV, and Excel (.xlsx) files can be sent.";
const OLD_WORKBOOK =
  "Cannot read old or password-protected Office files. Save it as CSV.";

/** The name and text of `file`, or why it is none to send. */
export async function readFile(file: File): Promise<FileValue | string> {
  if (file.size > MAX_XLSX_BYTES) return TOO_LONG;
  let content: string;
  let workbook: boolean;
  try {
    const bytes = new Uint8Array(await file.arrayBuffer());
    if (isCompound(bytes)) {
      return OLD_WORKBOOK;
    }
    // What is in a file decides, never its name or the type it claims.
    workbook = isZip(bytes);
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
    : {
        // A workbook's has the extension of its new form.
        name: fileName(
          workbook ? `${file.name.replace(/\.xls[xm]$/iu, "")}.csv` : file.name,
        ),
        content,
      };
}
