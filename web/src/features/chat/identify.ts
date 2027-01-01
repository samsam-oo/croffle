/** What a chosen, pasted, or dropped file becomes in a message, if anything. */
import { t, type PlainKey } from "../../i18n";
import { picture } from "../browser/session";
import {
  MAX_FILE_BYTES,
  MAX_FILE_TEXT_BYTES,
  type SentFile,
  type SentImage,
} from "../connection";
import { dataUrl } from "../connection/dataUrl";
import { convertImage, fitsUnchanged, opensLarge } from "./convertImage";
import { ExtractError, type Extracted, workbookFileText } from "./extract";
import {
  fileName,
  isCompound,
  isPdf,
  isPicture,
  isZip,
  utf8Text,
} from "./fileContent";
import { pixelSize } from "./pixelSize";

/** Largest file looked at; only a picture that gets smaller may be so large. */
const MAX_LOOKED_AT = 64 * 1024 * 1024;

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

async function converted(image: Blob): Promise<Found | PlainKey> {
  const jpeg = await convertImage(image);
  return jpeg === null ? "composer.file.imageNotOpened" : shown(jpeg);
}

/** The CSV of a workbook that has any, or why it is none. */
async function workbook(
  bytes: Uint8Array<ArrayBuffer>,
  signal: AbortSignal,
): Promise<Extracted> {
  const read = await workbookFileText(
    bytes,
    signal,
    "composer.file.unsupported",
  );
  if (read.text.trim() === "") throw new ExtractError("composer.file.empty");
  return read;
}

async function pdf(
  bytes: Uint8Array<ArrayBuffer>,
  signal: AbortSignal,
): Promise<Extracted> {
  // PDF.js is as large as the rest of the app, and few messages need it.
  const { pdfText } = await import("./pdf").catch(() => {
    throw new ExtractError("composer.file.pdfNotLoaded");
  });
  return pdfText(bytes, signal);
}

/** `inspect`, with why in the language of the app. */
export async function identify(
  file: File,
  takesFiles: boolean,
): Promise<Found | string> {
  const found = await inspect(file, takesFiles);
  return typeof found === "string" ? t(found) : found;
}

/**
 * What is in `file`, whatever its name says, or why it cannot be attached.
 * Without `takesFiles` only images can.
 */
export async function inspect(
  file: File,
  takesFiles: boolean,
): Promise<Found | PlainKey> {
  if (file.size > MAX_LOOKED_AT) {
    return file.type.startsWith("image/")
      ? "composer.file.imageTooLarge"
      : "composer.file.tooLarge";
  }
  let bytes: Uint8Array<ArrayBuffer>;
  try {
    bytes = new Uint8Array(await file.arrayBuffer());
  } catch {
    // A folder, or a file that is gone.
    return "composer.file.unsupported";
  }
  const image = picture(bytes);
  if (image !== null) {
    const size = pixelSize(bytes);
    if (fitsUnchanged(image.size, size)) return shown(image);
    return size !== null && opensLarge(size)
      ? "composer.file.imageTooLarge"
      : converted(image);
  }
  const text = utf8Text(bytes);
  if (text === null && (isPicture(bytes) || file.type.startsWith("image/"))) {
    return converted(new Blob([bytes], { type: file.type }));
  }
  if (!takesFiles) return "composer.file.onlyImages";

  const name = fileName(file.name);
  const data = new Blob([bytes]);
  const packed = isZip(bytes);
  if (packed || isPdf(bytes)) {
    if (bytes.length > MAX_FILE_BYTES) return "composer.file.tooLarge";
    const read = packed ? workbook : pdf;
    return {
      kind: "file",
      file: { name, type: packed ? "xlsx" : "pdf", data },
      extract: (signal) => read(bytes, signal),
    };
  }
  if (isCompound(bytes)) return "composer.file.oldOffice";
  const csv = /\.csv$/iu.test(name) || file.type === "text/csv";
  if (text === null) {
    return csv || file.type.startsWith("text/") || /\.txt$/iu.test(name)
      ? "composer.file.notUtf8"
      : "composer.file.unsupported";
  }
  if (bytes.length > MAX_FILE_TEXT_BYTES) return "composer.file.tooLarge";
  if (text.trim() === "") return "composer.file.empty";
  return { kind: "file", file: { name, type: csv ? "csv" : "text", data } };
}
