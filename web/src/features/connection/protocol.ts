/**
 * croffle.v1 client frames: bounded encoding and validated decoding of the
 * binary envelopes on `/ws` (ADR 0016 item 5), and pairing input parsing.
 */
import { create, fromBinary, toBinary } from "@bufbuild/protobuf";

import type { ModelOverride, ProblemKey } from "./types";

import {
  AuthenticateSchema,
  ChatModelSchema,
  DecideSchema,
  type Envelope,
  EnvelopeSchema,
  PingSchema,
  SendChatSchema,
} from "../../generated/croffle/v1/envelope_pb";
import { problemText } from "./problems";

/** WebSocket subprotocol of the event stream. */
export const PROTOCOL = "croffle.v1";
/** Largest envelope either side may send. */
export const MAX_FRAME_BYTES = 64 * 1024;
/** Largest chat text in UTF-8 bytes. */
export const MAX_TEXT_BYTES = 16384;
/** Most images of one gallery the AI shows, and images and files of a message. */
export const MAX_IMAGES = 6;
/** Most messages quoted by one request for them. */
export const MAX_QUOTES = 40;
/** Largest image file. */
export const MAX_IMAGE_BYTES = 4 * 1024 * 1024;
/** Largest size of a message's image files together. */
export const MAX_IMAGES_BYTES = 8 * 1024 * 1024;
/** Largest text of a file; for text and CSV, that is the file itself. */
export const MAX_FILE_TEXT_BYTES = 1024 * 1024;
/** Largest Excel or PDF file. */
export const MAX_FILE_BYTES = 10 * 1024 * 1024;
/** Longest file name, in code points. */
export const MAX_FILE_NAME = 128;
/**
 * Latest Unix millisecond a `Date` holds: the bound of `Event.created_at_ms`
 * and of every engine time.
 */
export const MAX_TIME_MS = 8_640_000_000_000_000n;

/**
 * Model names of `ChatModel.model` and of a bot's AI choice: empty for the
 * provider's default (Auto), or 1 to 96 ASCII characters starting with a
 * letter or digit, then letters, digits, and `._:-`.
 */
export const MODEL = /^(?:[A-Za-z0-9][A-Za-z0-9._:-]{0,95})?$/u;

/**
 * Reasoning effort names of `ChatModel.effort` and a bot step's `effort`:
 * the levels themselves come from the signed-in CLI (`/api/ai/models`), so
 * only their shape is checked here, like the engine does. Auto (the CLI's
 * own default) is no level: an absent step effort, or an empty override
 * effort.
 */
export const EFFORT = /^[a-z][a-z0-9_-]{0,31}$/u;

const KEY = /^[0-9a-f]{1,128}$/;
const TOKEN = /^[0-9a-f]{64}$/i;
const CODE = /^[a-z][a-z0-9_]{0,63}$/;
const UPLOAD_ID = /^[0-9a-f]{32}$/;
const PAIR = "#pair=";
const CONNECT = "#connect=";

const encoder = new TextEncoder();

/** A decoded engine frame; never empty. */
export type Payload = Exclude<Envelope["payload"], { case: undefined }>;

/** Whether `key` has the shape of a device key. */
export function isKey(key: string): boolean {
  return KEY.test(key);
}

/** Whether `text` may be sent as chat: non-empty, bounded, no NUL. */
export function isChatText(text: string): boolean {
  return (
    text.trim() !== "" &&
    !text.includes("\0") &&
    encoder.encode(text).length <= MAX_TEXT_BYTES
  );
}

/** Whether `id` has the shape of an uploaded image's or file's ID. */
export function isUploadId(id: string): boolean {
  return UPLOAD_ID.test(id);
}

/**
 * Whether the IDs may be sent as `SendChat.image_ids` and `file_ids`; none
 * may be.
 */
export function areUploadIds(
  imageIds: readonly string[],
  fileIds: readonly string[],
): boolean {
  return (
    imageIds.length + fileIds.length <= MAX_IMAGES &&
    [imageIds, fileIds].every(
      (ids) => ids.every(isUploadId) && new Set(ids).size === ids.length,
    )
  );
}

/** Whether an event of `kind` may have `count` images. */
export function isImageCount(kind: string, count: number): boolean {
  switch (kind) {
    case "user":
    case "import_user":
    case "import_assistant":
      return count >= 0 && count <= MAX_IMAGES;
    case "assistant_images":
      return count >= 1 && count <= MAX_IMAGES;
    default:
      return count === 0;
  }
}

/** Whether an event of `kind` with `images` images may have `count` files. */
export function isFileCount(
  kind: string,
  images: number,
  count: number,
): boolean {
  return kind === "user"
    ? count >= 0 && images + count <= MAX_IMAGES
    : count === 0;
}

/** Whether an event of `kind` may answer the message at `cursor`, 0 for none. */
export function isReplyTo(kind: string, cursor: bigint): boolean {
  return kind === "user" ? cursor >= 0n : cursor === 0n;
}

/** Whether `value` has the shape of an effort level; never Auto. */
export function isEffort(value: string): boolean {
  return EFFORT.test(value);
}

/**
 * Whether `choice` may be sent as a `SendChat.model_override`: an effort,
 * if any, is Auto (empty) or shaped like a level; Fast is only turned on
 * for a named model (never Auto); an account, if pinned, is a positive
 * safe integer; and keeping the saved model needs an empty model, an
 * effort or Fast choice, and no pinned account. Whether the model offers
 * the level or Fast mode is the engine's to check against its CLI.
 */
export function isModelOverride(choice: {
  readonly provider: string;
  readonly model: string;
  readonly effort?: string | undefined;
  readonly useSavedModel?: boolean | undefined;
  readonly fast?: boolean | undefined;
  readonly accountId?: number | undefined;
}): choice is ModelOverride {
  const { provider, model, effort, fast, accountId } = choice;
  const saved = choice.useSavedModel === true;
  return (
    (provider === "codex" || provider === "claude") &&
    MODEL.test(model) &&
    (effort === undefined || effort === "" || isEffort(effort)) &&
    (fast !== true || saved || model !== "") &&
    (accountId === undefined ||
      (Number.isSafeInteger(accountId) && accountId > 0)) &&
    (!saved ||
      (model === "" &&
        accountId === undefined &&
        (effort !== undefined || fast !== undefined)))
  );
}

function encode(payload: Envelope["payload"]): Uint8Array<ArrayBuffer> {
  const bytes = toBinary(EnvelopeSchema, create(EnvelopeSchema, { payload }));
  return new Uint8Array(bytes);
}

export function authenticateFrame(key: string, cursor: bigint) {
  return encode({
    case: "authenticate",
    value: create(AuthenticateSchema, { key, cursor }),
  });
}

/**
 * A `SendChat` frame; without `modelOverride` the field stays absent, and
 * so do the override's `effort`, `use_saved_model`, `fast`, and
 * `account_id` when not given. `imageIds` and `fileIds` are of uploaded
 * images and files, in order. `replyTo` is the cursor of the message it
 * answers, or 0.
 */
export function sendChatFrame(
  sessionId: bigint,
  text: string,
  modelOverride?: ModelOverride,
  imageIds: readonly string[] = [],
  fileIds: readonly string[] = [],
  replyTo = 0n,
) {
  const value = create(SendChatSchema, {
    sessionId,
    text,
    imageIds: [...imageIds],
    fileIds: [...fileIds],
    replyTo,
  });
  if (modelOverride !== undefined) {
    value.modelOverride = create(ChatModelSchema, {
      provider: modelOverride.provider,
      model: modelOverride.model,
    });
    if (modelOverride.effort !== undefined) {
      value.modelOverride.effort = modelOverride.effort;
    }
    if (modelOverride.useSavedModel === true) {
      value.modelOverride.useSavedModel = true;
    }
    if (modelOverride.fast !== undefined) {
      value.modelOverride.fast = modelOverride.fast;
    }
    if (modelOverride.accountId !== undefined) {
      value.modelOverride.accountId = BigInt(modelOverride.accountId);
    }
  }
  return encode({ case: "sendChat", value });
}

export function decideFrame(approvalId: bigint, approve: boolean) {
  return encode({
    case: "decide",
    value: create(DecideSchema, { approvalId, approve }),
  });
}

export function pingFrame(nonce: bigint) {
  return encode({
    case: "ping",
    value: create(PingSchema, { nonce }),
  });
}

/**
 * Decodes one engine frame, or null when it is oversized, malformed, empty,
 * or breaks the field rules of the schema.
 */
export function decode(bytes: Uint8Array): Payload | null {
  if (bytes.length > MAX_FRAME_BYTES) {
    return null;
  }
  let envelope: Envelope;
  try {
    envelope = fromBinary(EnvelopeSchema, bytes, { readUnknownFields: false });
  } catch {
    return null;
  }
  const payload = envelope.payload;
  return payload.case !== undefined && valid(payload) ? payload : null;
}

function valid(payload: Payload): boolean {
  switch (payload.case) {
    case "event": {
      const event = payload.value;
      return (
        event.cursor > 0n &&
        CODE.test(event.kind) &&
        event.botId >= 0n &&
        event.sessionId >= 0n &&
        event.approvalId >= 0n &&
        event.callId >= 0n &&
        event.actorId > 0n &&
        event.createdAtMs >= 0n &&
        event.createdAtMs <= MAX_TIME_MS &&
        isImageCount(event.kind, event.imageCount) &&
        isFileCount(event.kind, event.imageCount, event.fileCount) &&
        isReplyTo(event.kind, event.replyTo)
      );
    }
    case "ready":
      return payload.value.deviceId > 0n && payload.value.cursor >= 0n;
    case "error":
      return CODE.test(payload.value.code);
    case "ping":
      return true;
    default:
      return false;
  }
}

/** `error` is the text of `problem`, in the language of the moment. */
export type PairingInput =
  { token: string } | { problem: ProblemKey; error: string };

function refused(problem: ProblemKey): PairingInput {
  return { problem, error: problemText(problem) };
}

/**
 * The pairing token in `input`: a bare 64-hex token or a link on `origin`
 * with a `#pair=` fragment. Links to any other origin are refused.
 */
export function pairingToken(input: string, origin: string): PairingInput {
  const value = input.trim();
  if (TOKEN.test(value)) {
    return { token: value.toLowerCase() };
  }
  const url = URL.parse(value);
  if (url === null) {
    return refused("connection.notALink");
  }
  if (url.origin !== origin) {
    return refused("connection.otherEngine");
  }
  const token = url.hash.startsWith(PAIR) ? url.hash.slice(PAIR.length) : "";
  return TOKEN.test(token)
    ? { token: token.toLowerCase() }
    : refused("connection.noToken");
}

/**
 * Removes a fragment starting with `prefix` from the address bar, keeping
 * path and query, and returns the rest of it, or null for any other.
 */
function takeFragment(prefix: string): string | null {
  const { hash, pathname, search } = window.location;
  if (!hash.startsWith(prefix)) {
    return null;
  }
  window.history.replaceState(window.history.state, "", pathname + search);
  return hash.slice(prefix.length);
}

/** Takes the token of a pairing link. Call once before the first render. */
export function takePairingFragment(): string | null {
  return takeFragment(PAIR);
}

/**
 * Takes the ID of an app's connection request, which the engine's
 * authorization endpoint opens the page with. Call once before the first
 * render.
 */
export function takeConnectFragment(): string | null {
  return takeFragment(CONNECT);
}

/** A Web Push click that opened a new window. Never keep it in history. */
export function takeNotificationFragment(): string | null {
  return takeFragment("#notification=");
}
