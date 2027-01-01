/** Domain input validation, typed chat messages, and pairing input parsing. */
import { create } from "@bufbuild/protobuf";

import type { ModelOverride, ProblemKey } from "./types";

import {
  ChatModelSchema,
  type Event,
  type Post,
  SendChatSchema,
} from "../../generated/croffle/v1/envelope_pb";
import { problemText } from "./problems";
import { isReactionEmoji } from "./chatReactions";

/** Largest RPC frame either side may send. */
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
const UPLOAD_ID = /^[0-9a-f]{32}$/;
const STEP = /^[a-z][a-z0-9_]{0,63}$/;
const PAIR = "#pair=";
const CONNECT = "#connect=";

const encoder = new TextEncoder();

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

/** Whether `id` has the shape of an upload, account or post ID. */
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
    case "post":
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
  return kind === "user" || kind === "post"
    ? count >= 0 && images + count <= MAX_IMAGES
    : count === 0;
}

/** Whether an event of `kind` may answer the message at `cursor`, 0 for none. */
export function isReplyTo(kind: string, cursor: bigint): boolean {
  return kind === "user" ? cursor >= 0n : cursor === 0n;
}

/**
 * Whether an event has a valid `post` exactly when its kind starts with
 * "post", and is then nobody's device's and no own bot's. It names as many
 * images and files as the event counts.
 */
export function isPost(
  event: Pick<
    Event,
    | "actorId"
    | "botId"
    | "fileCount"
    | "imageCount"
    | "kind"
    | "post"
    | "sessionId"
    | "text"
  >,
): boolean {
  const { post } = event;
  if (event.kind.startsWith("post") !== (post !== undefined)) return false;
  if (post === undefined) return event.actorId > 0n;
  const absentOrId = (id: string) => id === "" || isUploadId(id);
  const images = post.files.filter(({ image }) => image).length;
  return (
    images === event.imageCount &&
    post.files.length - images === event.fileCount &&
    post.files.every(
      ({ id, name, image, size }) =>
        isUploadId(id) &&
        (name === "") === image &&
        Array.from(name).length <= MAX_FILE_NAME &&
        size > 0,
    ) &&
    event.actorId === 0n &&
    event.botId === 0n &&
    event.sessionId > 0n &&
    post.roomSeq > 0n &&
    isUploadId(post.author) &&
    // -1 is an only bot whose number the engine never learned.
    post.authorBot >= -1n &&
    isUploadId(post.id) &&
    STEP.test(post.step) &&
    absentOrId(post.to) &&
    post.toBot >= -1n &&
    (post.toBot === 0n) === (post.to === "") &&
    absentOrId(post.answers) &&
    absentOrId(post.quote) &&
    absentOrId(post.batch) &&
    hasChanges(event.kind, post) &&
    (!post.deleted || event.text === "")
  );
}

const CHANGE = /^post_(?:edit|delete|react)$/u;
const REACTION_ACTOR = /^[0-9a-f]{32}(?::([1-9][0-9]*))?$/u;

function isReactionActor(actor: string): boolean {
  const match = REACTION_ACTOR.exec(actor);
  return (
    match !== null &&
    (match[1] === undefined ||
      (match[1].length <= 19 && BigInt(match[1]) <= (1n << 63n) - 1n))
  );
}

/** Whether `post` has what an entry of `kind` can have besides. */
function hasChanges(kind: string, post: Post): boolean {
  const { of, emoji, on, deleted, edited, changed, reactions } = post;
  const isEmoji = isReactionEmoji;
  const counts = new Map<string, number>();
  return (
    (CHANGE.test(kind) ? isUploadId(of) : of === "") &&
    (kind === "post_react" ? isEmoji(emoji) : emoji === "" && !on) &&
    (changed === 0n
      ? !edited && reactions.length === 0
      : kind === "post" && !deleted && changed > post.roomSeq) &&
    (!deleted ||
      (kind === "post" && post.files.length === 0 && post.quote === "")) &&
    new Set(reactions.map((reaction) => reaction.emoji)).size ===
      reactions.length &&
    reactions.length <= 128 &&
    reactions.reduce((count, { by }) => count + by.length, 0) <= 512 &&
    reactions.every(
      ({ emoji: name, by }) =>
        isEmoji(name) &&
        by.length > 0 &&
        new Set(by).size === by.length &&
        by.every((actor) => {
          const count = (counts.get(actor) ?? 0) + 1;
          counts.set(actor, count);
          return count <= 8 && isReactionActor(actor);
        }),
    ) &&
    (kind !== "post_react" || post.authorBot >= 0n)
  );
}

/**
 * What a bot that chose to say nothing replies with, as between engines, where
 * it ends the question (`posts::NO_REPLY` in the engine). It never shows.
 */
export const NO_REPLY = "(no reply)";

/**
 * Whether `event` is a post that shows in a friend or group chat. What the
 * asker answered to an offer and a bot's choice to say nothing are there for
 * the engines alone, and an edit, a new name of the chat or the place of a
 * deleted post is no message.
 */
export function isShownPost({
  kind,
  text,
  post,
}: Pick<Event, "kind" | "text" | "post">): boolean {
  return (
    kind === "post" &&
    post?.step !== "confirm" &&
    post?.step !== "cancel" &&
    !(post?.step === "reply" && text === NO_REPLY) &&
    post?.deleted !== true
  );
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

/**
 * A typed `SendChat`; without `modelOverride` the field stays absent, and
 * so do the override's `effort`, `use_saved_model`, `fast`, and
 * `account_id` when not given. `imageIds` and `fileIds` are of uploaded
 * images and files, in order. `replyTo` is the cursor of the message it
 * answers, or 0.
 */
export function chatMessage(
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
  return value;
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
