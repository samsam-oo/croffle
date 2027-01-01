// @vitest-environment node
// Byte-level interop test against the vectors shared with the Rust crate
// (proto/tests/interop.rs).
import { readFileSync } from "node:fs";
import {
  create,
  equals,
  fromBinary,
  type MessageInitShape,
  toBinary,
} from "@bufbuild/protobuf";
import { describe, expect, it } from "vitest";
import {
  type ChatModelSchema,
  type Envelope,
  EnvelopeSchema,
  type PostSchema,
} from "./generated/croffle/v1/envelope_pb";
import { isModelOverride } from "./features/connection/protocol";
import { decodeRpc, encodeRpc } from "./features/connection/rpcWire";

interface Vector {
  kind: string;
  name: string;
  bytes: Uint8Array;
}

function decodeHex(hex: string): Uint8Array {
  if (!/^(?:[0-9a-f]{2})+$/.test(hex)) {
    throw new Error(`invalid hex: ${hex}`);
  }
  return Uint8Array.from(hex.match(/../g) ?? [], (pair) =>
    Number.parseInt(pair, 16),
  );
}

const vectors: Vector[] = readFileSync(
  new URL("../../proto/testdata/envelope-vectors.txt", import.meta.url),
  "utf8",
)
  .split("\n")
  .filter((line) => line !== "" && !line.startsWith("#"))
  .map((line) => {
    const [kind, name, hex, ...rest] = line.split(" ");
    if (
      kind === undefined ||
      name === undefined ||
      hex === undefined ||
      rest.length > 0
    ) {
      throw new Error(`vector line must have three fields: ${line}`);
    }
    return { kind, name, bytes: decodeHex(hex) };
  });

// An event of the streamed AI turn in bot 1, session 2, caused by device 9.
function turnEvent(cursor: bigint, kind: string, text: string): Envelope {
  return create(EnvelopeSchema, {
    payload: {
      case: "event",
      value: {
        cursor,
        kind,
        botId: 1n,
        sessionId: 2n,
        text,
        approvalId: 0n,
        actorId: 9n,
      },
    },
  });
}

// A "user" event "hi" at cursor 308 in bot 1, session 2, by device 9,
// appended at `createdAtMs`.
function timedEvent(createdAtMs: bigint): Envelope {
  return create(EnvelopeSchema, {
    payload: {
      case: "event",
      value: {
        cursor: 308n,
        kind: "user",
        botId: 1n,
        sessionId: 2n,
        text: "hi",
        actorId: 9n,
        createdAtMs,
      },
    },
  });
}

// An event with images in bot 1, session 2, by device 9.
function imagesEvent(
  cursor: bigint,
  kind: string,
  text: string,
  imageCount: number,
): Envelope {
  return create(EnvelopeSchema, {
    payload: {
      case: "event",
      value: {
        cursor,
        kind,
        botId: 1n,
        sessionId: 2n,
        text,
        actorId: 9n,
        imageCount,
      },
    },
  });
}

// An entry of a room shown in session 2.
function postEvent(
  cursor: bigint,
  kind: string,
  text: string,
  post: MessageInitShape<typeof PostSchema>,
): Envelope {
  return create(EnvelopeSchema, {
    payload: {
      case: "event",
      value: { cursor, kind, sessionId: 2n, text, post },
    },
  });
}

const FILE_ID = "0123456789abcdef".repeat(2);

// A SendChat of "hi" in session 7 with `modelOverride` as its model override.
function sendHi(modelOverride: MessageInitShape<typeof ChatModelSchema>) {
  return create(EnvelopeSchema, {
    payload: {
      case: "sendChat",
      value: { sessionId: 7n, text: "hi", modelOverride },
    },
  });
}

const expected: Record<string, Envelope> = {
  hello: create(EnvelopeSchema, {
    payload: { case: "hello", value: { protocolVersion: 1 } },
  }),
  "ping-default": create(EnvelopeSchema, {
    payload: { case: "ping", value: { nonce: 0n } },
  }),
  ping: create(EnvelopeSchema, {
    payload: { case: "ping", value: { nonce: 300n } },
  }),
  "ping-max-nonce": create(EnvelopeSchema, {
    payload: { case: "ping", value: { nonce: 18446744073709551615n } },
  }),
  "chat-message": create(EnvelopeSchema, {
    payload: { case: "chatMessage", value: { text: "hello, croffle" } },
  }),
  "chat-message-utf8": create(EnvelopeSchema, {
    payload: { case: "chatMessage", value: { text: "croffle \u2615" } },
  }),
  authenticate: create(EnvelopeSchema, {
    payload: { case: "authenticate", value: { key: "00ff", cursor: 42n } },
  }),
  "authenticate-from-start": create(EnvelopeSchema, {
    payload: { case: "authenticate", value: { key: "abc123", cursor: 0n } },
  }),
  "send-chat": create(EnvelopeSchema, {
    payload: { case: "sendChat", value: { sessionId: 7n, text: "hi \u2615" } },
  }),
  "send-chat-model": create(EnvelopeSchema, {
    payload: {
      case: "sendChat",
      value: {
        sessionId: 7n,
        text: "hi \u2615",
        modelOverride: { provider: "claude", model: "sonnet" },
      },
    },
  }),
  "send-chat-model-auto": create(EnvelopeSchema, {
    payload: {
      case: "sendChat",
      value: {
        sessionId: 7n,
        text: "hi",
        modelOverride: { provider: "codex", model: "" },
      },
    },
  }),
  "send-chat-model-effort": sendHi({
    provider: "codex",
    model: "gpt-5.5",
    effort: "xhigh",
    fast: true,
  }),
  "send-chat-effort-auto": sendHi({
    provider: "claude",
    model: "opus",
    effort: "",
  }),
  "send-chat-saved-model": sendHi({
    provider: "claude",
    model: "",
    effort: "low",
    useSavedModel: true,
  }),
  "send-chat-saved-model-fast": sendHi({
    provider: "codex",
    model: "",
    useSavedModel: true,
    fast: false,
  }),
  "send-chat-account": sendHi({
    provider: "codex",
    model: "gpt-5.5",
    effort: "high",
    fast: false,
    accountId: 12n,
  }),
  "send-chat-account-max": sendHi({
    provider: "claude",
    model: "",
    accountId: 9007199254740991n,
  }),
  "send-chat-images": create(EnvelopeSchema, {
    payload: {
      case: "sendChat",
      value: {
        sessionId: 7n,
        text: "hi",
        imageIds: ["0123456789abcdef".repeat(2), "f".repeat(32)],
      },
    },
  }),
  "send-chat-image-only": create(EnvelopeSchema, {
    payload: {
      case: "sendChat",
      value: { sessionId: 7n, imageIds: ["0123456789abcdef".repeat(2)] },
    },
  }),
  "send-chat-file-only": create(EnvelopeSchema, {
    payload: {
      case: "sendChat",
      value: { sessionId: 7n, fileIds: [FILE_ID] },
    },
  }),
  "send-chat-reply": create(EnvelopeSchema, {
    payload: {
      case: "sendChat",
      value: { sessionId: 7n, text: "hi", replyTo: 300n },
    },
  }),
  "decide-approve": create(EnvelopeSchema, {
    payload: { case: "decide", value: { approvalId: 3n, approve: true } },
  }),
  "decide-deny": create(EnvelopeSchema, {
    payload: { case: "decide", value: { approvalId: 3n, approve: false } },
  }),
  event: create(EnvelopeSchema, {
    payload: {
      case: "event",
      value: {
        cursor: 300n,
        kind: "assistant",
        botId: 1n,
        sessionId: 2n,
        text: "hello",
        approvalId: 0n,
        actorId: 9n,
      },
    },
  }),
  "event-max-ids": create(EnvelopeSchema, {
    payload: {
      case: "event",
      value: {
        cursor: 9223372036854775807n,
        kind: "approval_requested",
        botId: 9223372036854775807n,
        sessionId: 9223372036854775807n,
        text: "/run ls",
        approvalId: 9223372036854775807n,
        actorId: 9223372036854775807n,
      },
    },
  }),
  "event-ai-started": turnEvent(301n, "ai_started", ""),
  "event-ai-delta": turnEvent(302n, "ai_delta", "hel"),
  "event-assistant-part": turnEvent(303n, "assistant_part", "hel"),
  "event-ai-cancelled": turnEvent(304n, "ai_cancelled", ""),
  "event-ai-failed": turnEvent(305n, "ai_failed", "unavailable"),
  "event-ai-fallback": turnEvent(306n, "ai_fallback", "codex:12"),
  "event-settings-changed": create(EnvelopeSchema, {
    payload: {
      case: "event",
      value: {
        cursor: 307n,
        kind: "settings_changed",
        botId: 1n,
        sessionId: 0n,
        text: "bot.1.ai",
        approvalId: 0n,
        actorId: 9n,
      },
    },
  }),
  "event-chat-reactions": create(EnvelopeSchema, {
    payload: {
      case: "event",
      value: {
        cursor: 320n,
        kind: "user",
        botId: 1n,
        sessionId: 2n,
        actorId: 9n,
        text: "hi",
        chatReactions: {
          changed: 321n,
          reactions: [{ emoji: "👍", by: ["user", "bot"] }],
        },
      },
    },
  }),
  "event-chat-reactions-empty": create(EnvelopeSchema, {
    payload: {
      case: "event",
      value: {
        cursor: 320n,
        kind: "user",
        botId: 1n,
        sessionId: 2n,
        actorId: 9n,
        text: "hi",
        chatReactions: { changed: 322n },
      },
    },
  }),
  "event-chat-react": turnEvent(
    321n,
    "chat_react",
    '{"of":320,"emoji":"👍","on":true,"by":"user"}',
  ),
  // 2026-12-20T09:30:00Z.
  "event-created-at": timedEvent(1797759000000n),
  "event-created-at-max": timedEvent(8640000000000000n),
  "event-user-images": imagesEvent(309n, "user", "", 6),
  "event-assistant-images": imagesEvent(310n, "assistant_images", "hi", 2),
  "event-user-files": create(EnvelopeSchema, {
    payload: {
      case: "event",
      value: {
        cursor: 313n,
        kind: "user",
        botId: 1n,
        sessionId: 2n,
        actorId: 9n,
        fileCount: 2,
      },
    },
  }),
  "event-call": create(EnvelopeSchema, {
    payload: {
      case: "event",
      value: {
        cursor: 312n,
        kind: "result",
        botId: 1n,
        sessionId: 2n,
        text: "ok",
        actorId: 9n,
        callId: 311n,
      },
    },
  }),
  "event-user-reply": create(EnvelopeSchema, {
    payload: {
      case: "event",
      value: {
        cursor: 314n,
        kind: "user",
        botId: 1n,
        sessionId: 2n,
        text: "hi",
        actorId: 9n,
        replyTo: 300n,
      },
    },
  }),
  "event-post": postEvent(315n, "post", "hi", {
    roomSeq: 3n,
    author: "a".repeat(32),
    id: "b".repeat(32),
    step: "message",
    to: "c".repeat(32),
    toBot: 7n,
    quote: "d".repeat(32),
    batch: "e".repeat(32),
  }),
  "event-post-files": create(EnvelopeSchema, {
    payload: {
      case: "event",
      value: {
        cursor: 318n,
        kind: "post",
        sessionId: 2n,
        imageCount: 1,
        fileCount: 1,
        post: {
          roomSeq: 6n,
          author: "a".repeat(32),
          id: "f".repeat(32),
          step: "message",
          files: [
            { id: "1".repeat(32), type: "image/png", size: 70, image: true },
            { id: "2".repeat(32), name: "a.csv", type: "csv", size: 12 },
          ],
        },
      },
    },
  }),
  "event-post-react": postEvent(319n, "post_react", "", {
    roomSeq: 7n,
    author: "a".repeat(32),
    id: "1".repeat(32),
    step: "react",
    of: "b".repeat(32),
    emoji: "👍",
    on: true,
  }),
  "event-post-changed": postEvent(320n, "post", "hey", {
    roomSeq: 3n,
    author: "a".repeat(32),
    id: "b".repeat(32),
    step: "message",
    edited: true,
    changed: 8n,
    reactions: [{ emoji: "👍", by: ["a".repeat(32), "c".repeat(32)] }],
  }),
  "event-post-bot": postEvent(316n, "post", "hi", {
    roomSeq: 4n,
    author: "c".repeat(32),
    authorBot: -1n,
    id: "d".repeat(32),
    step: "reply",
    answers: "b".repeat(32),
  }),
  "event-post-note": postEvent(317n, "post_note", '{"from":"A","to":"B"}', {
    roomSeq: 5n,
    author: "a".repeat(32),
    id: "e".repeat(32),
    step: "note",
  }),
  error: create(EnvelopeSchema, {
    payload: { case: "error", value: { code: "unauthorized" } },
  }),
  ready: create(EnvelopeSchema, {
    payload: { case: "ready", value: { deviceId: 5n, cursor: 300n } },
  }),
  "ready-empty-log": create(EnvelopeSchema, {
    payload: { case: "ready", value: { deviceId: 5n, cursor: 0n } },
  }),
  "ready-chat-account": create(EnvelopeSchema, {
    payload: {
      case: "ready",
      value: { deviceId: 5n, cursor: 300n, chatAccountOverride: true },
    },
  }),
  "ready-chat-images": create(EnvelopeSchema, {
    payload: {
      case: "ready",
      value: {
        deviceId: 5n,
        cursor: 300n,
        chatAccountOverride: true,
        chatImages: true,
      },
    },
  }),
  "ready-chat-files": create(EnvelopeSchema, {
    payload: {
      case: "ready",
      value: {
        deviceId: 5n,
        cursor: 300n,
        chatAccountOverride: true,
        chatImages: true,
        chatFiles: true,
      },
    },
  }),
  "ready-chat-replies": create(EnvelopeSchema, {
    payload: {
      case: "ready",
      value: {
        deviceId: 5n,
        cursor: 300n,
        chatAccountOverride: true,
        chatImages: true,
        chatFiles: true,
        chatReplies: true,
      },
    },
  }),
  "ready-chat-branches": create(EnvelopeSchema, {
    payload: {
      case: "ready",
      value: {
        deviceId: 5n,
        cursor: 300n,
        chatAccountOverride: true,
        chatImages: true,
        chatFiles: true,
        chatReplies: true,
        chatBranches: true,
      },
    },
  }),
  "ready-rooms": create(EnvelopeSchema, {
    payload: {
      case: "ready",
      value: {
        deviceId: 5n,
        cursor: 300n,
        chatAccountOverride: true,
        chatImages: true,
        chatFiles: true,
        chatReplies: true,
        chatBranches: true,
        rooms: true,
      },
    },
  }),
};

function expectedFor(name: string): Envelope {
  const message = expected[name];
  if (message === undefined) {
    throw new Error(`no expected message for vector ${name}`);
  }
  return message;
}

const valid = vectors.filter((vector) => vector.kind === "valid");
const malformed = vectors.filter((vector) => vector.kind === "malformed");
const noncanonical = vectors.filter((vector) => vector.kind === "noncanonical");
const retired = vectors.filter((vector) => vector.kind === "retired");
const invalid = vectors.filter((vector) => vector.kind === "invalid");

describe("croffle.v1.Envelope wire interop", () => {
  it("covers every expected message and only known vector kinds", () => {
    expect(valid.map((vector) => vector.name).sort()).toEqual(
      Object.keys(expected).sort(),
    );
    expect(malformed).toHaveLength(2);
    expect(noncanonical).toHaveLength(2);
    expect(retired).toHaveLength(1);
    expect(invalid).toHaveLength(30);
    expect(
      valid.length +
        malformed.length +
        noncanonical.length +
        retired.length +
        invalid.length,
    ).toBe(vectors.length);
  });

  it.each(valid)("encodes $name to the shared bytes", ({ name, bytes }) => {
    expect(toBinary(EnvelopeSchema, expectedFor(name))).toEqual(bytes);
  });

  it.each(valid.filter(({ name }) => name.startsWith("event")))(
    "accepts $name inside a subscription",
    ({ name }) => {
      const { payload } = expectedFor(name);
      if (payload.case !== "event") throw new Error(`no event: ${name}`);
      expect(decodeRpc(encodeRpc(1, 0, payload))).not.toBeNull();
    },
  );

  it.each(valid)("decodes the shared bytes of $name", ({ name, bytes }) => {
    const decoded = fromBinary(EnvelopeSchema, bytes);
    expect(equals(EnvelopeSchema, decoded, expectedFor(name))).toBe(true);
  });

  it.each(malformed)("rejects malformed $name", ({ bytes }) => {
    expect(() => fromBinary(EnvelopeSchema, bytes)).toThrow();
  });

  // The engine rejects these; a client check must compare the re-encoded
  // bytes, because their lengths match the canonical encoding.
  it.each(noncanonical)(
    "re-encodes non-canonical $name to different bytes of the same length",
    ({ bytes }) => {
      const reencoded = toBinary(
        EnvelopeSchema,
        fromBinary(EnvelopeSchema, bytes),
      );
      expect(reencoded).toHaveLength(bytes.length);
      expect(reencoded).not.toEqual(bytes);
    },
  );

  // The engine rejects these by field; the client refuses to send the
  // client frames and drops the engine frames.
  it.each(invalid)("refuses invalid $name", ({ bytes }) => {
    const decoded = fromBinary(EnvelopeSchema, bytes);
    expect(toBinary(EnvelopeSchema, decoded)).toEqual(bytes);
    if (decoded.payload.case === "event") {
      // Envelope vectors still specify the shared event message; the app
      // validates that message inside its current typed RPC subscription.
      expect(decodeRpc(encodeRpc(1, 0, decoded.payload))).toBeNull();
      return;
    }
    const override =
      decoded.payload.case === "sendChat"
        ? decoded.payload.value.modelOverride
        : undefined;
    expect(override).toBeDefined();
    expect(
      override !== undefined &&
        isModelOverride({
          ...override,
          accountId:
            override.accountId === undefined
              ? undefined
              : Number(override.accountId),
        }),
    ).toBe(false);
  });

  // The engine rejects these as unknown payloads; a client sees no payload.
  it.each(retired)("decodes retired $name without a payload", ({ bytes }) => {
    const decoded = fromBinary(EnvelopeSchema, bytes);
    expect(decoded.payload.case).toBeUndefined();
    expect(
      toBinary(EnvelopeSchema, decoded, { writeUnknownFields: false }),
    ).toHaveLength(0);
  });
});
