import {
  MAX_IMAGE_BYTES,
  MAX_IMAGES,
  MAX_IMAGES_BYTES,
  MAX_TIME_MS,
} from "../connection/protocol";
import { MAX_TITLE_CHARS } from "../connection/tree";
import type { ImportedChat, ImportedImage, ImportedMessage } from "./botImport";

type Row = Record<string, unknown>;
type Warn = (reason: string) => void;
type Role = ImportedMessage["role"];

const MAX_FILE = 10 * 1024 * 1024;
const MAX_TEXT = 1024 * 1024;
const MAX_RECORDS = 100_000;
const SKIPPED = "Skipped hidden, system, tool or unsupported records.";
const MEDIA =
  "Skipped unsupported or invalid media. Only inline PNG and JPEG images are supported.";
const encoder = new TextEncoder();

function row(value: unknown): value is Row {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function tooLarge(text: string, limit: number) {
  return (
    text.length > limit ||
    (text.length * 3 > limit && encoder.encode(text).length > limit)
  );
}

const PRIVATE_KINDS = [
  "hidden",
  "reasoning",
  "analysis",
  "thinking",
  "tool_call",
  "tool_result",
];

function hidden(item: Row) {
  const kind = item["display_kind"];
  const metadata = item["display_metadata"];
  const provenance = item["provenance"];
  const summary = item["_compressed_summary"] ?? item["compressed_summary"];
  // Hermes exports include both compacted history and undone/edited rows.
  return (
    item["display"] === false ||
    item["hidden"] === true ||
    item["hidden"] === 1 ||
    item["visible"] === false ||
    item["visibility"] === "hidden" ||
    item["source"] === "tool" ||
    item["source"] === "subagent" ||
    item["created_source"] === "subagent" ||
    (row(provenance) && provenance["kind"] === "internal_system") ||
    (typeof kind === "string" && PRIVATE_KINDS.includes(kind)) ||
    (row(metadata) &&
      (metadata["model_only"] === true || metadata["model_only"] === 1)) ||
    item["phase"] === "analysis" ||
    summary === true ||
    summary === 1 ||
    ((item["active"] === 0 || item["active"] === false) &&
      item["compacted"] !== 1 &&
      item["compacted"] !== true)
  );
}

/** Older Hermes logs mix scratchpads and tool payloads into assistant text. */
function visibleReply(text: string, warn: Warn) {
  if (!text.includes("<")) return text;
  const markers =
    /<(\/?)(think|thinking|reasoning|reasoning_scratchpad|analysis|tool_call|tool_response|tool_result|tool_use|function_call)(?:\s[^<>]*)?>/giu;
  let start = 0;
  let visible = "";
  const tags: string[] = [];
  for (const match of text.matchAll(markers)) {
    warn(SKIPPED);
    const tag = match[2]?.toLowerCase();
    if (!tag) continue;
    if (match[1] === "/") {
      if (tags.length && tags.pop() !== tag) return visible;
      start = match.index + match[0].length;
    } else {
      if (!tags.length) visible += text.slice(start, match.index);
      tags.push(tag);
    }
  }
  return tags.length ? visible : visible + text.slice(start);
}

/** Validate inline bytes, never load a URL or follow a path in a transcript. */
function inlineImage(block: Row): ImportedImage | null {
  let data = block["data"];
  let mime = block["mimeType"] ?? block["mime"] ?? block["media_type"];
  const source = block["source"];
  if (block["type"] === "image_url" || block["type"] === "input_image") {
    const image = block["image_url"];
    const url = row(image) ? image["url"] : image;
    if (typeof url !== "string") return null;
    const prefix = /^data:(image\/(?:png|jpeg));base64,/u.exec(url);
    if (!prefix) return null;
    mime = prefix[1];
    data = url.slice(prefix[0].length);
  } else if (row(source)) {
    if (source["type"] !== "base64") return null;
    mime = source["media_type"];
    data = source["data"];
  }
  if (
    typeof data !== "string" ||
    data.length % 4 !== 0 ||
    !/^[A-Za-z0-9+/]+={0,2}$/u.test(data) ||
    (data.endsWith("==")
      ? !/[AQgw]==$/u.test(data)
      : data.endsWith("=") && !/[AEIMQUYcgkosw048]=$/u.test(data))
  )
    return null;
  // The PNG signature fills ten base64 digits and the top four bits of the next.
  const actual = /^iVBORw0KGg[o-r]/u.test(data)
    ? "image/png"
    : data.startsWith("/9j/")
      ? "image/jpeg"
      : null;
  if (!actual || (mime !== undefined && mime !== actual)) return null;
  return { mime: actual, data };
}

/** Shared with the SQLite reader. Only visible blocks are eligible, not tool inputs, API context or reasoning sidecars. */
export function readChatContent(
  content: unknown,
  role: Role,
  warn: Warn,
  base64Image?: unknown,
): Pick<ImportedMessage, "text" | "images"> | null {
  const images: ImportedImage[] = [];
  let bytes = 0;
  function addImage(block: Row) {
    const image = inlineImage(block);
    if (!image) {
      warn(MEDIA);
      return;
    }
    const { data } = image;
    const size =
      (data.length * 3) / 4 -
      (data.endsWith("==") ? 2 : data.endsWith("=") ? 1 : 0);
    if (
      size > MAX_IMAGE_BYTES ||
      bytes + size > MAX_IMAGES_BYTES ||
      images.length >= MAX_IMAGES
    ) {
      warn(
        "Skipped images over the limit of 6 per message, 4 MiB each and 8 MiB combined.",
      );
      return;
    }
    images.push(image);
    bytes += size;
  }

  let text = "";
  if (typeof content === "string") {
    text = content;
  } else if (Array.isArray(content)) {
    const parts: string[] = [];
    for (const block of content) {
      if (typeof block === "string") {
        parts.push(block);
        continue;
      }
      if (!row(block) || hidden(block)) {
        warn(SKIPPED);
        continue;
      }
      const type = block["type"];
      const value = block["text"];
      if (
        (type === "text" || type === "input_text" || type === "output_text") &&
        typeof value === "string"
      ) {
        parts.push(value);
      } else if (
        type === "image" ||
        type === "image_url" ||
        type === "input_image"
      ) {
        addImage(block);
      } else {
        warn("Skipped unsupported non-text blocks, tools or reasoning.");
      }
    }
    text = parts.join("\n");
  } else if (content !== undefined && content !== null) {
    warn("Skipped invalid message content.");
  }
  if (base64Image !== undefined && base64Image !== null)
    addImage({ data: base64Image });
  if (role === "assistant") text = visibleReply(text, warn);
  if (
    text.includes("\0") ||
    /\p{Cs}/u.test(text) ||
    (!images.length && !text.trim())
  ) {
    warn("Skipped empty or invalid messages.");
    return null;
  }
  if (tooLarge(text, MAX_TEXT)) {
    warn("Skipped messages with more than 1 MiB of text.");
    return null;
  }
  return images.length ? { text, images } : { text };
}

export function readChatTitle(
  title: unknown,
  messages: readonly ImportedMessage[],
): string {
  function short(value: unknown) {
    if (typeof value !== "string") return "";
    // Keep the prefix bounded even for a very long first message. Count Unicode scalars, not UTF-16 units.
    let prefix = "";
    let count = 0;
    for (const character of value.trimStart()) {
      if (count++ === MAX_TITLE_CHARS) break;
      prefix += character;
    }
    return prefix
      .replaceAll(/[\p{Cc}\p{Cs}\p{Bidi_Control}\p{Zl}\p{Zp}]/gu, " ")
      .trim();
  }
  return (
    short(title) ||
    short(
      messages.find((message) => message.role === "user" && message.text)?.text,
    ) ||
    "Imported chat"
  );
}

function timestamp(value: unknown, milliseconds: boolean): number | null {
  let time: number;
  if (
    typeof value === "number" ||
    (typeof value === "string" && /^\d{1,16}(?:\.\d{1,9})?$/u.test(value))
  ) {
    const epoch = Number(value);
    if (epoch < 0) return null;
    time = Math.round(
      !milliseconds && epoch < 100_000_000_000 ? epoch * 1000 : epoch,
    );
  } else if (
    typeof value === "string" &&
    /^\d{4}-\d\d-\d\d(?:[T ]\d\d:\d\d(?::\d\d(?:\.\d+)?)?(?:Z|[+-]\d\d:?\d\d)?)?$/u.test(
      value,
    )
  ) {
    time = Date.parse(value);
    // Some engines normalize a nonexistent date (February 30) to the next month.
    if (
      new Date(value.slice(0, 10)).getUTCDate() !== Number(value.slice(8, 10))
    )
      return null;
  } else {
    return null;
  }
  return time >= 0 && time <= Number(MAX_TIME_MS) ? time : null;
}

function readTime(message: Row, entry: Row, warn: Warn) {
  const ms =
    message["created_at_ms"] ??
    message["timestamp_ms"] ??
    message["createdAtMs"];
  const value =
    ms ??
    message["timestamp"] ??
    message["created_at"] ??
    message["createdAt"] ??
    entry["timestamp"];
  if (value === undefined || value === null) return 0;
  const time = timestamp(value, ms !== undefined && ms !== null);
  if (time !== null) return time;
  warn("Skipped invalid dates.");
  return message === entry ? 0 : (timestamp(entry["timestamp"], false) ?? 0);
}

function readMessage(entry: Row, warn: Warn): ImportedMessage | null {
  const nested = entry["message"];
  const message = entry["type"] === "message" && row(nested) ? nested : entry;
  const role = message["role"];
  if (
    (role !== "user" && role !== "assistant") ||
    hidden(message) ||
    (message !== entry && (hidden(entry) || entry["role"] !== undefined)) ||
    (message["type"] !== undefined && message["type"] !== "message")
  ) {
    warn(SKIPPED);
    return null;
  }
  if (
    message["tool_calls"] ||
    message["reasoning"] ||
    message["reasoning_content"]
  )
    warn(SKIPPED);
  if (message["attachments"] || message["images"]) warn(MEDIA);
  if (message["content_truncated"] === true)
    warn("Some messages were already shortened in this export.");
  const content = readChatContent(
    message["content"] ?? message["text"],
    role,
    warn,
    message["base64_image"],
  );
  if (!content) return null;
  if (
    message !== entry &&
    role === "assistant" &&
    !content.images &&
    /^(?:NO_REPLY|HEARTBEAT_OK)$/u.test(content.text.trim())
  ) {
    warn(SKIPPED);
    return null;
  }
  return { role, ...content, created_at_ms: readTime(message, entry, warn) };
}

interface Session {
  title: unknown;
  messages: ImportedMessage[];
  entries?: Map<string, number>;
  superseded?: Set<number>;
}

/** Hermes exports one session per line; OpenClaw and older gateways append one event at a time. */
export function readChatImport(
  text: string,
  source: string,
): { chats: ImportedChat[]; warnings: string[] } {
  if (tooLarge(text, MAX_FILE)) {
    return { chats: [], warnings: [`${source}: skipped history over 10 MiB.`] };
  }
  const warnings = new Set<string>();
  function warn(reason: string) {
    warnings.add(reason);
  }
  const sessions: Session[] = [];
  const byId = new Map<string | number, Session>();
  // A hidden session header suppresses its following events until the next header.
  let current: Session | null | undefined;
  let records = 0;
  function start(title: unknown): Session {
    const session: Session = { title, messages: [] };
    sessions.push(session);
    return session;
  }
  function append(session: Session, entry: unknown) {
    if (!row(entry)) {
      warn("Skipped invalid message records.");
      return;
    }
    if (entry["type"] === "session_info" && !hidden(entry)) {
      session.title = entry["name"] ?? entry["title"];
      return;
    }
    // An OpenClaw edit appends a new event instead of updating the old one.
    const previous = entry["supersedesEntryId"];
    if (entry["type"] === "message" && typeof previous === "string") {
      const position = session.entries?.get(previous);
      if (position !== undefined) {
        (session.superseded ??= new Set<number>()).add(position);
        warn("Skipped replaced message versions.");
      }
    }
    const message = readMessage(entry, warn);
    if (!message) return;
    const id = entry["id"];
    if (entry["type"] === "message" && typeof id === "string") {
      (session.entries ??= new Map<string, number>()).set(
        id,
        session.messages.length,
      );
    }
    session.messages.push(message);
  }
  function record(entry: unknown) {
    if (++records > MAX_RECORDS) return;
    const info = row(entry) ? entry : undefined;
    const memory = info?.["memory"];
    const messages = Array.isArray(entry)
      ? entry
      : (info?.["messages"] ??
        info?.["history"] ??
        (row(memory) ? memory["messages"] : undefined));
    if (
      info &&
      (info["type"] === "session" || Array.isArray(messages)) &&
      hidden(info)
    ) {
      if (info["type"] === "session") current = null;
      warn(SKIPPED);
      return;
    }
    if (
      Array.isArray(messages) &&
      info?.["role"] === undefined &&
      (info?.["type"] === undefined || info["type"] === "session")
    ) {
      const session = start(info?.["title"] ?? info?.["name"]);
      for (const message of messages) {
        if (++records > MAX_RECORDS) return;
        append(session, message);
      }
      current = undefined;
    } else if (!info) {
      warn("Skipped invalid history records.");
    } else if (info["type"] === "session") {
      current = start(info["title"] ?? info["name"]);
      const id = info["id"] ?? info["session_id"] ?? info["sessionId"];
      if (typeof id === "string" || typeof id === "number")
        byId.set(id, current);
    } else if (current !== null) {
      const id = info["session_id"] ?? info["sessionId"];
      if (id === null || id === undefined) {
        current ??= start(undefined);
        append(current, info);
      } else if (
        (typeof id === "string" && id.length) ||
        (typeof id === "number" && Number.isSafeInteger(id))
      ) {
        const session = byId.get(id) ?? start(info["session_title"]);
        byId.set(id, session);
        append(session, info);
      } else {
        warn("Skipped records with invalid session IDs.");
      }
    }
  }
  function document(input: string) {
    let value: unknown;
    try {
      value = JSON.parse(input);
    } catch {
      records++;
      warn("Skipped malformed JSON records.");
      return;
    }
    const entries =
      row(value) &&
      value["role"] === undefined &&
      value["type"] === undefined &&
      !hidden(value)
        ? (value["sessions"] ?? value["conversations"])
        : value;
    if (Array.isArray(entries)) {
      for (const entry of entries) {
        record(entry);
        if (records > MAX_RECORDS) break;
      }
    } else record(value);
  }
  if (/\.jsonl$/iu.test(source)) {
    for (const [line] of text.matchAll(/[^\r\n]+/gu)) {
      const input = line.trim();
      if (input) document(input);
      if (records > MAX_RECORDS) break;
    }
  } else document(text.trim());
  if (records > MAX_RECORDS) {
    return {
      chats: [],
      warnings: [
        `${source}: skipped history over 100,000 records. Choose a smaller export.`,
      ],
    };
  }
  const chats: ImportedChat[] = [];
  for (const { title, messages: all, superseded } of sessions) {
    const messages = superseded
      ? all.filter((_, index) => !superseded.has(index))
      : all;
    if (!messages.length) warn("Skipped sessions with no readable messages.");
    else chats.push({ title: readChatTitle(title, messages), messages });
  }
  if (!chats.length) warn("No supported chat messages found.");
  return {
    chats,
    warnings: Array.from(warnings, (reason) => `${source}: ${reason}`),
  };
}
