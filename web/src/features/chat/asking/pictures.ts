import type { Option, Question } from "./types";

/** A picture of a message of the bot, as a question or an option names it. */
export interface PictureRef {
  /** Its index among the pictures of that message. */
  readonly image?: number;
  /** The event of the message; the engine fills it in. */
  readonly image_cursor?: string;
}

/** Where the app loads `ref`, or null when it names no picture. */
function placeOf(
  { image, image_cursor: cursor }: PictureRef,
  fallback?: string,
): string | null {
  const from = cursor ?? fallback;
  return image === undefined || from === undefined
    ? null
    : `${from}:${String(image)}`;
}

/** The pictures below the question's title. */
export function questionPlaces({ images = [] }: Question): readonly string[] {
  return images.flatMap((ref) => placeOf(ref) ?? []);
}

/** The picture of an option, which an older card names a message for. */
export function optionPlace(question: Question, option: Option): string | null {
  return placeOf(option, question.image_cursor);
}
