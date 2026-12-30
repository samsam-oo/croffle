/**
 * A message's own images and files, read back from the engine before the
 * message is taken back, to go into the message field or with the new text.
 */
import type { ChatFile, SentFile, SentImage } from "../connection";
import { dataUrl } from "../connection/dataUrl";
import { chatFile, chatFiles } from "../connection/chatRpc";
import { identify } from "./identify";
import { chatImage } from "./images";

export interface Copies {
  readonly images: readonly SentImage[];
  readonly files: readonly SentFile[];
}

async function imageOf(
  key: string,
  cursor: bigint,
  index: number,
): Promise<SentImage> {
  const image = await chatImage(key, cursor, index);
  return { image, url: await dataUrl(image) };
}

/**
 * With the text of an Excel or PDF file, which another upload of it needs.
 * Where that cannot be read, the engine's own upload still goes.
 */
async function fileOf(
  key: string,
  cursor: bigint,
  index: number,
  { name, type, truncated }: ChatFile,
): Promise<SentFile> {
  const data = await chatFile(key, cursor, index);
  const file = { name, type, data, truncated };
  if (type !== "xlsx" && type !== "pdf") return file;
  try {
    const found = await identify(new File([data], name), true);
    return typeof found === "string" || found.kind !== "file"
      ? file
      : {
          ...file,
          ...(await found.extract?.(new AbortController().signal)),
        };
  } catch {
    return file;
  }
}

/** Those of the message at `cursor`; rejects when any cannot be loaded. */
export async function copiesOf(
  key: string,
  cursor: bigint,
  images: number,
  files: number,
): Promise<Copies> {
  const listed = files === 0 ? [] : await chatFiles(key, cursor);
  if (listed.length !== files) throw new Error("no file");
  const [shown, read] = await Promise.all([
    Promise.all(
      Array.from({ length: images }, (_, index) => imageOf(key, cursor, index)),
    ),
    Promise.all(listed.map((file, index) => fileOf(key, cursor, index, file))),
  ]);
  return { images: shown, files: read };
}
