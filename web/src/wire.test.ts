// @vitest-environment node
// Byte-level interop test against the vectors shared with the Rust crate
// (proto/tests/interop.rs).
import { readFileSync } from "node:fs";
import { create, equals, fromBinary, toBinary } from "@bufbuild/protobuf";
import { describe, expect, it } from "vitest";
import {
  type Envelope,
  EnvelopeSchema,
} from "./generated/croffle/v1/envelope_pb";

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
  error: create(EnvelopeSchema, {
    payload: { case: "error", value: { code: "unauthorized" } },
  }),
  ready: create(EnvelopeSchema, {
    payload: { case: "ready", value: { deviceId: 5n, cursor: 300n } },
  }),
  "ready-empty-log": create(EnvelopeSchema, {
    payload: { case: "ready", value: { deviceId: 5n, cursor: 0n } },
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

describe("croffle.v1.Envelope wire interop", () => {
  it("covers every expected message and only known vector kinds", () => {
    expect(valid.map((vector) => vector.name).sort()).toEqual(
      Object.keys(expected).sort(),
    );
    expect(malformed).toHaveLength(2);
    expect(noncanonical).toHaveLength(2);
    expect(retired).toHaveLength(1);
    expect(
      valid.length + malformed.length + noncanonical.length + retired.length,
    ).toBe(vectors.length);
  });

  it.each(valid)("encodes $name to the shared bytes", ({ name, bytes }) => {
    expect(toBinary(EnvelopeSchema, expectedFor(name))).toEqual(bytes);
  });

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

  // The engine rejects these as unknown payloads; a client sees no payload.
  it.each(retired)("decodes retired $name without a payload", ({ bytes }) => {
    const decoded = fromBinary(EnvelopeSchema, bytes);
    expect(decoded.payload.case).toBeUndefined();
    expect(
      toBinary(EnvelopeSchema, decoded, { writeUnknownFields: false }),
    ).toHaveLength(0);
  });
});
