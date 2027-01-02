import { MAX_IMAGES } from "../../connection";

/** How a bot's question ended, from the text of its `ask_resolved` event. */
export interface Resolved {
  readonly requestId: string;
  readonly status: "answered" | "cancelled" | "expired" | "interrupted";
  readonly title: string;
  /** The answers in words, never a file's content; may be empty. */
  readonly summary: string;
  /** How many photos the answers came with, which its event has. */
  readonly photos: number;
}

const STATUSES: Readonly<Record<Resolved["status"], true>> = {
  answered: true,
  cancelled: true,
  expired: true,
  interrupted: true,
};

function isStatus(value: unknown): value is Resolved["status"] {
  return typeof value === "string" && Object.hasOwn(STATUSES, value);
}

/** Reads an `ask_resolved` text; null when it is not one this app knows. */
export function parseResolved(text: string): Resolved | null {
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch {
    return null;
  }
  if (typeof value !== "object" || value === null) {
    return null;
  }
  const {
    request_id: requestId,
    status,
    title,
    summary,
    image_count: photos = 0,
  } = value as Readonly<Record<string, unknown>>;
  return typeof requestId === "string" &&
    isStatus(status) &&
    typeof title === "string" &&
    typeof summary === "string"
    ? {
        requestId,
        status,
        title,
        summary,
        photos:
          Number.isSafeInteger(photos) &&
          Number(photos) > 0 &&
          Number(photos) <= MAX_IMAGES
            ? Number(photos)
            : 0,
      }
    : null;
}
