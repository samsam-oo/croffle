/**
 * The images and files of unsent messages, per chat, in the memory of this
 * page only: no name, byte, or upload ID of one is stored anywhere else. They
 * are uploaded when their message is sent, not before.
 */
import {
  type Attachments as Uploaded,
  type Engine,
  MAX_IMAGES,
  MAX_IMAGES_BYTES,
  type SentFile,
  type SentImage,
} from "../connection";
import type { PlainKey } from "../../i18n";
import { RequestError } from "../connection/http";
import { ExtractError } from "./extract";
import { type FoundFile, inspect } from "./identify";

/**
 * How long an upload can go into a later try to send it. The engine keeps it
 * for 10 minutes, and uploading the others may take 5 of them.
 */
const REUSE_MS = 4 * 60_000;

/**
 * Its bytes are under their real type, without the file's name, and shown by
 * a `data:` URL: the app's policy allows no `blob:` picture.
 */
export interface Attachment extends SentImage {
  readonly id: number;
}

export interface AttachedFile extends SentFile {
  readonly id: number;
  /** Its text is still being read. */
  readonly reading: boolean;
}

/** The images and files of one chat's unsent message. */
export interface Attached {
  readonly images: readonly Attachment[];
  readonly files: readonly AttachedFile[];
  /** How many additions are still being read; nothing is sent meanwhile. */
  readonly reading: number;
  /** They are being uploaded, or their message handed to the engine. */
  readonly sending: boolean;
  /** Why some were left out, or the message was not sent. */
  readonly problem: PlainKey | null;
  /**
   * Changes when the draft was sent, or moved to another chat, with its
   * images and files: what a field still shows of its text is gone.
   */
  readonly sent: number;
}

const NONE: Attached = {
  images: [],
  files: [],
  reading: 0,
  sending: false,
  problem: null,
  sent: 0,
};

type Uploads = Pick<Engine, "uploadImage" | "uploadFile">;

const uploaded = new WeakMap<
  Blob,
  { readonly id: string; readonly at: number }
>();

/** `blob` is uploaded already, under `id`. */
export function adopt(blob: Blob, id: string): void {
  uploaded.set(blob, { id, at: Date.now() });
}

/** The uploads of these are used now, and good for nothing else. */
export function spend({
  images,
  files,
}: Pick<Uploaded, "images" | "files">): void {
  for (const { image } of images) uploaded.delete(image);
  for (const { data } of files) uploaded.delete(data);
}

/** The ID of the upload of `blob`; one from just before is used again. */
export async function uploadOnce(
  blob: Blob,
  upload: (() => Promise<string>) | undefined,
): Promise<string> {
  const known = uploaded.get(blob);
  if (known !== undefined && Date.now() - known.at < REUSE_MS) {
    return known.id;
  }
  if (upload === undefined) throw new RequestError(0, "unavailable");
  const id = await upload();
  uploaded.set(blob, { id, at: Date.now() });
  return id;
}

/**
 * Uploads the images and files one after another up to the first that fails;
 * resolves to what goes with their message.
 */
export async function uploadAll(
  { images, files }: Pick<Attached, "images" | "files">,
  { uploadImage, uploadFile }: Uploads,
): Promise<Uploaded> {
  const imageIds: string[] = [];
  for (const { image } of images) {
    imageIds.push(
      await uploadOnce(image, uploadImage && (() => uploadImage(image))),
    );
  }
  const fileIds: string[] = [];
  for (const file of files) {
    fileIds.push(
      await uploadOnce(file.data, uploadFile && (() => uploadFile(file))),
    );
  }
  return { imageIds, images, fileIds, files };
}

/** Why `uploadAll` failed; nothing was sent. */
export function uploadProblem(error: unknown): PlainKey {
  if (error instanceof RequestError) {
    switch (error.status) {
      case 400:
      case 413:
      case 415:
        return "composer.attach.refused";
      case 429:
        return "composer.send.limited";
    }
  }
  return "composer.send.failed";
}

/** Whether another image of `size` bytes, or a file, fits beside the others. */
function fits(
  { images, files }: Pick<Attached, "images" | "files">,
  size: number,
): boolean {
  return (
    images.length + files.length < MAX_IMAGES &&
    images.reduce((total, { image }) => total + image.size, size) <=
      MAX_IMAGES_BYTES
  );
}

class Attachments {
  readonly #texts: Map<bigint, string>;
  readonly #chats = new Map<bigint, Attached>();
  readonly #listeners = new Set<() => void>();
  /** What stops the reading of a file, by its ID. */
  readonly #readers = new Map<number, AbortController>();
  #lastId = 0;

  constructor(texts: Map<bigint, string>) {
    this.#texts = texts;
  }

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  get(chat: bigint): Attached {
    return this.#chats.get(chat) ?? NONE;
  }

  /** Whether any chat has something attached, still being read or being sent. */
  holdsAny(): boolean {
    return [...this.#chats.values()].some(
      ({ images, files, reading, sending }) =>
        images.length + files.length + reading > 0 || sending,
    );
  }

  #change(chat: bigint, patch: Partial<Attached>): void {
    this.#chats.set(chat, { ...this.get(chat), ...patch });
    for (const listener of this.#listeners) {
      listener();
    }
  }

  /**
   * Attaches what fits of `files`, in order; only images unless the engine
   * `takesFiles`.
   */
  async add(
    chat: bigint,
    files: readonly File[],
    takesFiles: boolean,
  ): Promise<void> {
    const { reading, sending, sent } = this.get(chat);
    if (files.length === 0 || sending) {
      return;
    }
    this.#change(chat, { reading: reading + 1, problem: null });
    let problem: PlainKey | null = null;
    for (const file of files) {
      if (!fits(this.get(chat), 0)) {
        problem = "composer.attach.tooMany";
        break;
      }
      const found = await inspect(file, takesFiles);
      // The last bot can disappear while the draft is still reading a file.
      if (this.get(chat).sent !== sent) return;
      if (typeof found === "string") {
        problem ??= found;
        continue;
      }
      // Others may have been added while this one was read.
      const attached = this.get(chat);
      if (
        !fits(attached, found.kind === "image" ? found.image.image.size : 0)
      ) {
        problem = "composer.attach.tooMany";
      } else if (found.kind === "image") {
        this.#lastId += 1;
        this.#change(chat, {
          images: [...attached.images, { id: this.#lastId, ...found.image }],
        });
      } else {
        const failed = await this.#addFile(chat, found);
        if (this.get(chat).sent !== sent) return;
        problem ??= failed;
      }
    }
    this.#change(chat, {
      reading: this.get(chat).reading - 1,
      ...(problem === null ? {} : { problem }),
    });
  }

  /** Attaches a file, then reads its text; why it had to go again, if so. */
  async #addFile(
    chat: bigint,
    { file, extract }: FoundFile,
  ): Promise<PlainKey | null> {
    this.#lastId += 1;
    const id = this.#lastId;
    this.#change(chat, {
      files: [
        ...this.get(chat).files,
        { ...file, id, reading: extract !== undefined },
      ],
    });
    if (extract === undefined) return null;
    const reader = new AbortController();
    this.#readers.set(id, reader);
    try {
      const read = await extract(reader.signal);
      this.#change(chat, {
        files: this.get(chat).files.map((entry) =>
          entry.id === id ? { ...entry, ...read, reading: false } : entry,
        ),
      });
      return null;
    } catch (error) {
      if (reader.signal.aborted) return null;
      this.#change(chat, {
        files: this.get(chat).files.filter((entry) => entry.id !== id),
      });
      return error instanceof ExtractError
        ? error.problem
        : "composer.file.notRead";
    } finally {
      this.#readers.delete(id);
    }
  }

  /** Takes away the image or file `id`, also while it is being read. */
  remove(chat: bigint, id: number): void {
    const { images, files, sending } = this.get(chat);
    if (!sending) {
      this.#readers.get(id)?.abort();
      this.#change(chat, {
        images: images.filter((image) => image.id !== id),
        files: files.filter((file) => file.id !== id),
        problem: null,
      });
    }
  }

  /**
   * Attaches again the images and files of a message that was not sent,
   * first.
   */
  restore(
    chat: bigint,
    returned: {
      readonly images: readonly SentImage[];
      readonly files: readonly SentFile[];
    },
  ): void {
    let { images, files } = this.get(chat);
    let problem: PlainKey | null = null;
    for (const file of returned.files.toReversed()) {
      if (fits({ images, files }, 0)) {
        this.#lastId += 1;
        files = [{ ...file, id: this.#lastId, reading: false }, ...files];
      } else {
        problem = "composer.attach.tooMany";
      }
    }
    for (const { image, url } of returned.images.toReversed()) {
      if (fits({ images, files }, image.size)) {
        this.#lastId += 1;
        images = [{ id: this.#lastId, image, url }, ...images];
      } else {
        problem = "composer.attach.tooMany";
      }
    }
    this.#change(chat, { images, files, problem });
  }

  /** Takes away those of `returned` that `restore` attached, if still there. */
  withdraw(
    chat: bigint,
    returned: {
      readonly images: readonly SentImage[];
      readonly files: readonly SentFile[];
    },
  ): void {
    const { images, files } = this.get(chat);
    this.#change(chat, {
      images: images.filter(({ image }) =>
        returned.images.every((other) => other.image !== image),
      ),
      files: files.filter(({ data }) =>
        returned.files.every((other) => other.data !== data),
      ),
      problem: null,
    });
  }

  /** The draft was edited, so what was wrong before no longer shows. */
  dismiss(chat: bigint): void {
    if (this.get(chat).problem !== null) {
      this.#change(chat, { problem: null });
    }
  }

  /**
   * Uploads the images and files of `chat`, then has `deliver` send their IDs
   * with the message. It goes on while the user looks at another chat. Once
   * `deliver` returns true the draft is gone, its text included; otherwise
   * all of it stays, with the problem.
   */
  async send(
    chat: bigint,
    uploads: Uploads,
    deliver: (attached: Uploaded) => boolean,
  ): Promise<void> {
    const attached = this.get(chat);
    if (attached.sending) {
      return;
    }
    this.#change(chat, { sending: true, problem: null });
    let problem: PlainKey = "composer.send.failed";
    try {
      if (deliver(await uploadAll(attached, uploads))) {
        this.clear(chat);
        return;
      }
    } catch (error) {
      problem = uploadProblem(error);
    }
    this.#change(chat, { sending: false, problem });
  }

  /** Drops the draft of `chat`, its text included. */
  clear(chat: bigint): void {
    this.#texts.delete(chat);
    const { files, sent } = this.get(chat);
    for (const { id } of files) this.#readers.get(id)?.abort();
    this.#change(chat, { ...NONE, sent: sent + 1 });
  }

  /** Gives the images and files of `from` to `to` and drops its draft. */
  move(from: bigint, to: bigint): void {
    const { images, files } = this.get(from);
    this.#change(to, { images, files });
    this.clear(from);
  }
}

const stores = new WeakMap<Map<bigint, string>, Attachments>();

/**
 * The images and files that go with the unsent `texts`, by the same chats;
 * they last as long as that map.
 */
export function attachmentsOf(texts: Map<bigint, string>): Attachments {
  let store = stores.get(texts);
  if (store === undefined) {
    store = new Attachments(texts);
    stores.set(texts, store);
  }
  return store;
}
