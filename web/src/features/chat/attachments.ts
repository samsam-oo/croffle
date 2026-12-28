/**
 * The images of unsent messages, per chat, in the memory of this page only:
 * no name, byte, or upload ID of one is stored anywhere else. They are
 * uploaded when their message is sent, not before.
 */
import { picture } from "../browser/session";
import {
  MAX_IMAGE_BYTES,
  MAX_IMAGES,
  MAX_IMAGES_BYTES,
  type SentImage,
} from "../connection";
import { RequestError } from "../connection/http";
import { dataUrl } from "./images";

/** What the file chooser offers; what is in a file decides. */
export const IMAGE_TYPES = "image/jpeg,image/png";

/**
 * How long an uploaded image can go into a later try to send it. The engine
 * keeps it for 10 minutes, and uploading the others may take 5 of them.
 */
const REUSE_MS = 4 * 60_000;

const UNSUPPORTED = "Only JPEG and PNG images can be attached.";
const TOO_LARGE = "An image can be up to 4 MiB.";
const TOO_MANY = "A message can hold up to 6 images, 8 MiB in total.";
const NOT_SENT = "Not sent. Check the connection and try again.";

/**
 * Its bytes are under their real type, without the file's name, and shown by
 * a `data:` URL: the app's policy allows no `blob:` picture.
 */
export interface Attachment extends SentImage {
  readonly id: number;
}

/** The images of one chat's unsent message. */
export interface Attached {
  readonly images: readonly Attachment[];
  /** How many additions are still being read; nothing is sent meanwhile. */
  readonly reading: number;
  /** They are being uploaded, or their message handed to the engine. */
  readonly sending: boolean;
  /** Why some were left out, or the message was not sent. */
  readonly problem: string | null;
  /**
   * Changes when the draft was sent, or moved to another chat, with its
   * images: what a field still shows of its text is gone.
   */
  readonly sent: number;
}

const NONE: Attached = {
  images: [],
  reading: 0,
  sending: false,
  problem: null,
  sent: 0,
};

type Upload = (image: Blob) => Promise<string>;

const uploaded = new WeakMap<
  Blob,
  { readonly id: string; readonly at: number }
>();

/**
 * Uploads `images` one after another up to the first that fails; resolves
 * to their IDs, in order. One uploaded just before for a message that was
 * then not sent is not uploaded again.
 */
export async function uploadImages(
  images: readonly Attachment[],
  upload: Upload,
): Promise<readonly string[]> {
  const ids: string[] = [];
  for (const { image } of images) {
    const known = uploaded.get(image);
    if (known !== undefined && Date.now() - known.at < REUSE_MS) {
      ids.push(known.id);
      continue;
    }
    const id = await upload(image);
    uploaded.set(image, { id, at: Date.now() });
    ids.push(id);
  }
  return ids;
}

/** Why `uploadImages` failed; nothing was sent. */
export function uploadProblem(error: unknown): string {
  if (error instanceof RequestError) {
    switch (error.status) {
      case 400:
      case 413:
      case 415:
        return "Not sent. The engine refused an image. Remove it and try again.";
      case 429:
        return "Not sent. Too many requests at once. Wait a moment and try again.";
    }
  }
  return NOT_SENT;
}

/** The image in `file`, whatever its name says, or why it is none to send. */
async function read(file: File): Promise<Omit<Attachment, "id"> | string> {
  if (file.size > MAX_IMAGE_BYTES) {
    return TOO_LARGE;
  }
  try {
    const image = picture(new Uint8Array(await file.arrayBuffer()));
    return image === null ? UNSUPPORTED : { image, url: await dataUrl(image) };
  } catch {
    // A folder, or a file that is gone.
    return UNSUPPORTED;
  }
}

/** Whether another image of `size` bytes fits beside `images`. */
function fits(images: readonly Attachment[], size: number): boolean {
  return (
    images.length < MAX_IMAGES &&
    images.reduce((total, { image }) => total + image.size, size) <=
      MAX_IMAGES_BYTES
  );
}

class Attachments {
  readonly #texts: Map<bigint, string>;
  readonly #chats = new Map<bigint, Attached>();
  readonly #listeners = new Set<() => void>();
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

  #change(chat: bigint, patch: Partial<Attached>): void {
    this.#chats.set(chat, { ...this.get(chat), ...patch });
    for (const listener of this.#listeners) {
      listener();
    }
  }

  /** Attaches the images among `files` that fit, in order. */
  async add(chat: bigint, files: readonly File[]): Promise<void> {
    const { reading, sending, sent } = this.get(chat);
    if (files.length === 0 || sending) {
      return;
    }
    this.#change(chat, { reading: reading + 1, problem: null });
    let problem: string | null = null;
    for (const file of files) {
      if (!fits(this.get(chat).images, 0)) {
        problem = TOO_MANY;
        break;
      }
      const found = await read(file);
      // The last bot can disappear while the draft is still reading a file.
      if (this.get(chat).sent !== sent) return;
      if (typeof found === "string") {
        problem ??= found;
        continue;
      }
      // Others may have been added while this one was read.
      const { images } = this.get(chat);
      if (fits(images, found.image.size)) {
        this.#lastId += 1;
        this.#change(chat, {
          images: [...images, { id: this.#lastId, ...found }],
        });
      } else {
        problem = TOO_MANY;
      }
    }
    this.#change(chat, {
      reading: this.get(chat).reading - 1,
      ...(problem === null ? {} : { problem }),
    });
  }

  remove(chat: bigint, id: number): void {
    const { images, sending } = this.get(chat);
    if (!sending) {
      this.#change(chat, {
        images: images.filter((image) => image.id !== id),
        problem: null,
      });
    }
  }

  /** Attaches again the images of a message that was not sent, first. */
  restore(chat: bigint, returned: readonly SentImage[]): void {
    let { images } = this.get(chat);
    let problem: string | null = null;
    for (const { image, url } of returned.toReversed()) {
      if (fits(images, image.size)) {
        this.#lastId += 1;
        images = [{ id: this.#lastId, image, url }, ...images];
      } else {
        problem = TOO_MANY;
      }
    }
    this.#change(chat, { images, problem });
  }

  /** The draft was edited, so what was wrong before no longer shows. */
  dismiss(chat: bigint): void {
    if (this.get(chat).problem !== null) {
      this.#change(chat, { problem: null });
    }
  }

  /**
   * Uploads the images of `chat`, then has `deliver` send their IDs with the
   * message. It goes on while the user looks at another chat. Once
   * `deliver` returns true the draft is gone, its text included; otherwise
   * all of it stays, with the problem.
   */
  async send(
    chat: bigint,
    upload: Upload,
    deliver: (ids: readonly string[]) => boolean,
  ): Promise<void> {
    const { images, sending } = this.get(chat);
    if (sending) {
      return;
    }
    this.#change(chat, { sending: true, problem: null });
    let problem = NOT_SENT;
    try {
      if (deliver(await uploadImages(images, upload))) {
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
    this.#change(chat, { ...NONE, sent: this.get(chat).sent + 1 });
  }

  /** Gives the images of `from` to `to` and drops the draft of `from`. */
  move(from: bigint, to: bigint): void {
    this.#change(to, { images: this.get(from).images });
    this.clear(from);
  }
}

const stores = new WeakMap<Map<bigint, string>, Attachments>();

/**
 * The images that go with the unsent `texts`, by the same chats; they last
 * as long as that map.
 */
export function attachmentsOf(texts: Map<bigint, string>): Attachments {
  let store = stores.get(texts);
  if (store === undefined) {
    store = new Attachments(texts);
    stores.set(texts, store);
  }
  return store;
}
