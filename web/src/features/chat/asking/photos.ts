/** The photos of a card's answers, on this device until they are sent. */
import type { PlainKey } from "../../../i18n";
import { MAX_IMAGES, MAX_IMAGES_BYTES } from "../../connection";
import { uploadImage } from "../../connection/http";
import { spend, uploadOnce } from "../attachments";
import type { Draft } from "./answers";
import type { Answer, Photo } from "./types";

/** What becomes of one photo while the answers are sent. */
export type PhotoState = "waiting" | "sending" | "done" | "failed";

export const NO_STATES: ReadonlyMap<number, PhotoState> = new Map();

/** What a photo question's input works with; the card keeps it. */
export interface PhotoField {
  /** Files chosen here are still being read. */
  readonly reading: boolean;
  /** Of the last try to send them. */
  readonly states: ReadonlyMap<number, PhotoState>;
  /** What was wrong with the files added last, or with sending them. */
  readonly problem: PlainKey | null;
  /** The card takes another one; its questions share the limit. */
  readonly room: boolean;
  readonly onAdd: (files: readonly File[]) => void;
  readonly onRemove: (id: number) => void;
}

/** The same for the input itself, with what its question says of the answer. */
export interface PhotoLine extends PhotoField {
  /** Element ID of the line with what is wrong. */
  readonly lineId: string;
  /** What keeps the answer from being sent, once the user tried. */
  readonly missing: string | null;
}

export function photosOf(answer: Answer | undefined): readonly Photo[] {
  return answer?.state === "answered" && "photos" in answer
    ? answer.photos
    : [];
}

/** All of the card, also of questions no longer shown. */
export function allPhotos(draft: Draft): readonly Photo[] {
  return [...draft.values()].flatMap(photosOf);
}

/** Whether another photo of `size` bytes fits beside the others. */
export function photoFits(draft: Draft, size: number): boolean {
  const photos = allPhotos(draft);
  return (
    photos.length < MAX_IMAGES &&
    photos.reduce((total, { image }) => total + image.size, size) <=
      MAX_IMAGES_BYTES
  );
}

/**
 * Uploads `photos` one after another up to the first that fails, telling how
 * each fares; resolves to the upload of each, or null. Those uploaded just
 * before are not uploaded again.
 */
export async function uploadPhotos(
  key: string,
  photos: readonly Photo[],
  tell: (states: ReadonlyMap<number, PhotoState>) => void,
): Promise<ReadonlyMap<number, string> | null> {
  const states = new Map<number, PhotoState>(
    photos.map(({ id }) => [id, "waiting"]),
  );
  const ids = new Map<number, string>();
  for (const { id, image } of photos) {
    tell(new Map(states.set(id, "sending")));
    try {
      ids.set(id, await uploadOnce(image, () => uploadImage(key, image)));
    } catch {
      tell(new Map([[id, "failed"]]));
      return null;
    }
    states.set(id, "done");
  }
  tell(states);
  return ids;
}

/** The uploads of `photos` are used up, or no longer good. */
export function forgetUploads(photos: readonly Photo[]): void {
  spend({ images: photos, files: [] });
}
