/**
 * The text of a PDF. PDF.js reads it in its worker, and nothing is drawn:
 * no page, font, picture, form, or script of the file. This module, the
 * worker, and the tables for Asian fonts load only once a PDF is attached.
 */
import {
  getDocument,
  PasswordException,
  PDFWorker,
  VerbosityLevel,
} from "pdfjs-dist/legacy/build/pdf.mjs";
import workerUrl from "pdfjs-dist/legacy/build/pdf.worker.min.mjs?url";

import { MAX_FILE_TEXT_BYTES } from "../connection";
import { cutText, ExtractError, type Extracted, withWorker } from "./extract";

/**
 * Which character each code of a predefined Asian encoding is, for files
 * that don't say so themselves. Each is a file of its own with a hashed name.
 */
const CMAPS = import.meta.glob<string>(
  "../../../node_modules/pdfjs-dist/cmaps/*.bcmap",
  { query: "?url&no-inline", import: "default", eager: true },
);

/** Hands the worker those tables and nothing else. */
class CMapFiles {
  async fetch({
    filename,
  }: {
    readonly filename: string;
  }): Promise<Uint8Array> {
    const url = CMAPS[`../../../node_modules/pdfjs-dist/cmaps/${filename}`];
    if (url === undefined) throw new Error("not available");
    const response = await fetch(url, { credentials: "same-origin" });
    if (!response.ok) throw new Error("not available");
    return new Uint8Array(await response.arrayBuffer());
  }
}

const NO_TEXT =
  "This PDF has no text, as a scan. Attach a screenshot of the page instead.";
const LOCKED =
  "This PDF has a password. Attach a copy without one, or a screenshot.";
const DAMAGED = "This PDF could not be read. Attach a screenshot instead.";
const SLOW =
  "This PDF takes too long to read. Attach a smaller one, or a screenshot.";

/**
 * The text of the PDF `bytes`, which go to the worker, page by page as far as
 * the limit. Of one that takes too long, what was read until then.
 */
export async function pdfText(
  bytes: Uint8Array<ArrayBuffer>,
  signal: AbortSignal,
): Promise<Extracted> {
  let text = "";
  const port = new Worker(workerUrl, { type: "module" });
  return withWorker(
    port,
    signal,
    async () => {
      try {
        const pdf = await getDocument({
          data: bytes,
          worker: PDFWorker.create({ port }),
          BinaryDataFactory: CMapFiles,
          useWorkerFetch: false,
          useWasm: false,
          disableFontFace: true,
          useSystemFonts: false,
          enableXfa: false,
          verbosity: VerbosityLevel.ERRORS,
        }).promise;
        for (let number = 1; number <= pdf.numPages; number += 1) {
          const page = await pdf.getPage(number);
          const { items } = await page.getTextContent();
          const words = items
            .map((item) =>
              "str" in item ? item.str + (item.hasEOL ? "\n" : "") : "",
            )
            .join("")
            .trim();
          page.cleanup();
          if (words === "") continue;
          text +=
            pdf.numPages === 1
              ? words
              : `${text === "" ? "" : "\n\n"}Page ${String(number)}:\n${words}`;
          if (text.length > MAX_FILE_TEXT_BYTES) break;
        }
      } catch (error) {
        throw new ExtractError(
          error instanceof PasswordException ? LOCKED : DAMAGED,
        );
      }
      if (text === "") throw new ExtractError(NO_TEXT);
      return cutText(text);
    },
    () => {
      if (text === "") throw new ExtractError(SLOW);
      return { text: cutText(text).text, truncated: true };
    },
  );
}
