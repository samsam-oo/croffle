/** Files a user answers with: their text alone, read in this page. */
import { t } from "../../../i18n";
import { fileName, isCompound, isZip } from "../fileContent";
import { byteLength } from "../text";
import type { FileValue } from "./types";
import { MAX_XLSX_BYTES, WorkbookError, workbookText } from "./xlsx";

/** Largest text of a file answer, in bytes of UTF-8. */
export const MAX_FILE_BYTES = 16 * 1024;

/** The name and text of `file`, or why it is none to send. */
export async function readFile(file: File): Promise<FileValue | string> {
  if (file.size > MAX_XLSX_BYTES) return t("chatAsking.file.tooLong");
  let content: string;
  let workbook: boolean;
  try {
    const bytes = new Uint8Array(await file.arrayBuffer());
    if (isCompound(bytes)) {
      return t("chatAsking.file.old");
    }
    // What is in a file decides, never its name or the type it claims.
    workbook = isZip(bytes);
    content = workbook
      ? await workbookText(bytes, MAX_FILE_BYTES)
      : new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch (error) {
    // Else it is not UTF-8, a folder, or gone.
    return t(
      error instanceof WorkbookError
        ? error.problem
        : "chatAsking.file.notText",
    );
  }
  if (content.includes("\0")) return t("chatAsking.file.notText");
  if (content.trim() === "") return t("chatAsking.file.empty");
  return byteLength(content) > MAX_FILE_BYTES
    ? t("chatAsking.file.tooLong")
    : {
        // A workbook's has the extension of its new form.
        name: fileName(
          workbook ? `${file.name.replace(/\.xls[xm]$/iu, "")}.csv` : file.name,
        ),
        content,
      };
}
