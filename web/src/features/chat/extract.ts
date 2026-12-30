/**
 * The text of Excel and PDF files, read on this device beside the page in a
 * worker, which ends with the reading and takes a hostile file's memory and
 * time with it.
 */
import { t, type PlainKey } from "../../i18n";
import { MAX_FILE_TEXT_BYTES } from "../connection";

/** Longest a file is read. */
const LIMIT_MS = 60_000;

/** Why a file has no text to send; `problem` tells the user. */
export class ExtractError extends Error {
  readonly problem: PlainKey;

  constructor(problem: PlainKey) {
    super(t(problem));
    this.problem = problem;
  }
}

export interface Extracted {
  readonly text: string;
  /** It is only the start of what the file has. */
  readonly truncated: boolean;
}

const encoder = new TextEncoder();
// Whatever is in the text stays, except for what UTF-8 cannot carry.
const decoder = new TextDecoder("utf-8", { ignoreBOM: true });

/** `text` as the engine takes it, without NUL and cut to its limit. */
export function cutText(text: string): Extracted {
  const bytes = encoder.encode(text.replaceAll("\0", ""));
  let end = bytes.length;
  if (end > MAX_FILE_TEXT_BYTES) {
    end = MAX_FILE_TEXT_BYTES;
    // Not in the middle of a character.
    while (((bytes[end] ?? 0) & 0xc0) === 0x80) end -= 1;
  }
  return {
    text: decoder.decode(bytes.subarray(0, end)),
    truncated: end < bytes.length,
  };
}

/**
 * What `read` makes of `worker`, which then ends. It also ends, and this
 * rejects, once `signal` aborts, which nobody is told, or it fails to load;
 * after `LIMIT_MS` this settles as `late` does.
 */
export async function withWorker<T>(
  worker: Worker,
  signal: AbortSignal,
  read: () => Promise<T>,
  late: () => T,
): Promise<T> {
  let timer: number | undefined;
  const stopped = new Promise<void>((resolve, reject) => {
    signal.addEventListener(
      "abort",
      () => {
        reject(new ExtractError("composer.file.notRead"));
      },
      { once: true },
    );
    worker.addEventListener("error", () => {
      reject(new ExtractError("composer.file.notRead"));
    });
    timer = window.setTimeout(resolve, LIMIT_MS);
  });
  try {
    if (signal.aborted) throw new ExtractError("composer.file.notRead");
    return await Promise.race([read(), stopped.then(late)]);
  } finally {
    window.clearTimeout(timer);
    worker.terminate();
  }
}

export interface WorkbookQuestion {
  readonly bytes: Uint8Array<ArrayBuffer>;
  /** How much text is wanted, in UTF-16 units. */
  readonly limit: number;
}

/** Without either, the archive is no workbook. */
export interface WorkbookAnswer {
  readonly text?: string;
  readonly problem?: PlainKey;
}

/**
 * The cells of the workbook `bytes`, which go to the worker, as CSV. `other`
 * is what to say of an archive that is no workbook.
 */
export async function workbookFileText(
  bytes: Uint8Array<ArrayBuffer>,
  signal: AbortSignal,
  other: PlainKey,
): Promise<Extracted> {
  const worker = new Worker(new URL("./workbook.worker.ts", import.meta.url), {
    type: "module",
  });
  const { text, problem } = await withWorker(
    worker,
    signal,
    () =>
      new Promise<WorkbookAnswer>((resolve) => {
        worker.onmessage = ({ data }: MessageEvent<WorkbookAnswer>) => {
          resolve(data);
        };
        const question: WorkbookQuestion = {
          bytes,
          limit: MAX_FILE_TEXT_BYTES,
        };
        worker.postMessage(question, [bytes.buffer]);
      }),
    () => {
      throw new ExtractError("composer.file.excelSlow");
    },
  );
  if (text === undefined) throw new ExtractError(problem ?? other);
  return cutText(text);
}
