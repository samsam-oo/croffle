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

describe("croffle.v1.Envelope wire interop", () => {
  it("covers every expected message and only known vector kinds", () => {
    expect(valid.map((vector) => vector.name).sort()).toEqual(
      Object.keys(expected).sort(),
    );
    expect(malformed).toHaveLength(2);
    expect(valid.length + malformed.length).toBe(vectors.length);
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
});
