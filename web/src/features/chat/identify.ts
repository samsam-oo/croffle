/** What a chosen, pasted, or dropped file becomes in a message, if anything. */
import { picture } from "../browser/session";
import {
  MAX_FILE_BYTES,
  MAX_FILE_TEXT_BYTES,
  type SentFile,
  type SentImage,
} from "../connection";
import { dataUrl } from "../connection/dataUrl";
import {
  convertImage,
  fitsUnchanged,
  opensLarge,
  pixelSize,
} from "./convertImage";
import { ExtractError, type Extracted, workbookFileText } from "./extract";
import {
  fileName,
  isCompound,
  isPdf,
  isPicture,
  isZip,
  utf8Text,
} from "./fileContent";

/** Largest file looked at; only a picture that gets smaller may be so large. */
const MAX_LOOKED_AT = 64 * 1024 * 1024;

const UNSUPPORTED =
  "Only images, text, CSV, Excel (.xlsx), and PDF files can be attached. Save others as PDF.";
const ONLY_IMAGES = "Only images can be attached to this engine.";
const OLD_OFFICE =
  "Old or password-protected Office files can't be read. Save it as .xlsx or PDF without a password.";
const NOT_UTF8 = "This text is not in UTF-8. Save it as UTF-8 and try again.";
const EMPTY = "This file is empty.";
const FILE_TOO_LARGE =
  "A text or CSV file can be up to 1 MiB, an Excel or PDF file up to 10 MiB.";
const IMAGE_TOO_LARGE =
  "This image is too large to open here. Attach a smaller one.";
const NOT_OPENED =
  "This image can't be opened here. Save it as JPEG or PNG and attach that.";
const NOT_LOADED =
  "Could not load what reads PDF files. Check the connection and try again.";

/** A file with text of its own, or one whose text is yet to be read. */
export interface FoundFile {
  readonly kind: "file";
  readonly file: SentFile;
  /** Rejects with an `ExtractError`; may be asked once. */
  readonly extract?: (signal: AbortSignal) => Promise<Extracted>;
}

export type Found =
  { readonly kind: "image"; readonly image: SentImage } | FoundFile;

async function shown(image: Blob): Promise<Found> {
  return { kind: "image", image: { image, url: await dataUrl(image) } };
}

async function converted(image: Blob): Promise<Found | string> {
  const jpeg = await convertImage(image);
  return jpeg === null ? NOT_OPENED : shown(jpeg);
}

/** The CSV of a workbook that has any, or why it is none. */
async function workbook(
  bytes: Uint8Array<ArrayBuffer>,
  signal: AbortSignal,
): Promise<Extracted> {
  const read = await workbookFileText(bytes, signal, UNSUPPORTED);
  if (read.text.trim() === "") throw new ExtractError(EMPTY);
  return read;
}

async function pdf(
  bytes: Uint8Array<ArrayBuffer>,
  signal: AbortSignal,
): Promise<Extracted> {
  // PDF.js is as large as the rest of the app, and few messages need it.
  const { pdfText } = await import("./pdf").catch(() => {
    throw new ExtractError(NOT_LOADED);
  });
  return pdfText(bytes, signal);
}

/**
 * What is in `file`, whatever its name says, or why it cannot be attached.
 * Without `takesFiles` only images can.
 */
export async function identify(
  file: File,
  takesFiles: boolean,
): Promise<Found | string> {
  if (file.size > MAX_LOOKED_AT) {
    return file.type.startsWith("image/") ? IMAGE_TOO_LARGE : FILE_TOO_LARGE;
  }
  let bytes: Uint8Array<ArrayBuffer>;
  try {
    bytes = new Uint8Array(await file.arrayBuffer());
  } catch {
    // A folder, or a file that is gone.
    return UNSUPPORTED;
  }
  const image = picture(bytes);
  if (image !== null) {
    const size = pixelSize(bytes);
    if (fitsUnchanged(image.size, size)) return shown(image);
    return size !== null && opensLarge(size)
      ? IMAGE_TOO_LARGE
      : converted(image);
  }
  const text = utf8Text(bytes);
  if (text === null && (isPicture(bytes) || file.type.startsWith("image/"))) {
    return converted(new Blob([bytes], { type: file.type }));
  }
  if (!takesFiles) return ONLY_IMAGES;

  const name = fileName(file.name);
  const data = new Blob([bytes]);
  const packed = isZip(bytes);
  if (packed || isPdf(bytes)) {
    if (bytes.length > MAX_FILE_BYTES) return FILE_TOO_LARGE;
    const read = packed ? workbook : pdf;
    return {
      kind: "file",
      file: { name, type: packed ? "xlsx" : "pdf", data },
      extract: (signal) => read(bytes, signal),
    };
  }
  if (isCompound(bytes)) return OLD_OFFICE;
  const csv = /\.csv$/iu.test(name) || file.type === "text/csv";
  if (text === null) {
    return csv || file.type.startsWith("text/") || /\.txt$/iu.test(name)
      ? NOT_UTF8
      : UNSUPPORTED;
  }
  if (bytes.length > MAX_FILE_TEXT_BYTES) return FILE_TOO_LARGE;
  if (text.trim() === "") return EMPTY;
  return { kind: "file", file: { name, type: csv ? "csv" : "text", data } };
}
