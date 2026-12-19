import { create, fromBinary, toBinary } from "@bufbuild/protobuf";
import { afterEach, describe, expect, it } from "vitest";

import {
  DeltaSchema,
  type Envelope,
  EnvelopeSchema,
  EventSchema,
} from "../../generated/croffle/v1/envelope_pb";
import {
  MAX_FRAME_BYTES,
  authenticateFrame,
  decode,
  decideFrame,
  isChatText,
  pairingToken,
  sendChatFrame,
  takePairingFragment,
} from "./protocol";

const TOKEN = "ab".repeat(32);
const ORIGIN = "http://engine.example.com:8080";

function frame(payload: Envelope["payload"]): Uint8Array {
  return toBinary(EnvelopeSchema, create(EnvelopeSchema, { payload }));
}

function event(fields: { cursor?: bigint; kind?: string; actorId?: bigint }) {
  return frame({
    case: "event",
    value: create(EventSchema, {
      cursor: 1n,
      kind: "user",
      botId: 1n,
      sessionId: 1n,
      text: "hi",
      actorId: 2n,
      ...fields,
    }),
  });
}

describe("pairingToken", () => {
  it("accepts a bare token in any case and normalizes it", () => {
    expect(pairingToken(` ${TOKEN.toUpperCase()}\n`, ORIGIN)).toEqual({
      token: TOKEN,
    });
  });

  it("accepts a link on the same origin only", () => {
    expect(pairingToken(`${ORIGIN}/#pair=${TOKEN}`, ORIGIN)).toEqual({
      token: TOKEN,
    });
    for (const other of [
      `http://engine.example.com:8081/#pair=${TOKEN}`,
      `https://engine.example.com:8080/#pair=${TOKEN}`,
      `http://evil.example.com:8080/#pair=${TOKEN}`,
    ]) {
      expect(pairingToken(other, ORIGIN)).toHaveProperty("error");
    }
  });

  it("refuses links without a valid token and other text", () => {
    for (const input of [
      `${ORIGIN}/`,
      `${ORIGIN}/#pair=${TOKEN.slice(1)}`,
      `${ORIGIN}/?pair=${TOKEN}`,
      "not a link",
      "",
      `${TOKEN}0`,
    ]) {
      expect(pairingToken(input, ORIGIN)).toHaveProperty("error");
    }
  });
});

describe("takePairingFragment", () => {
  afterEach(() => {
    window.history.replaceState(null, "", "/");
  });

  it("strips the fragment and keeps path and query", () => {
    window.history.replaceState(null, "", `/app?x=1#pair=${TOKEN}`);
    expect(takePairingFragment()).toBe(TOKEN);
    expect(window.location.pathname).toBe("/app");
    expect(window.location.search).toBe("?x=1");
    expect(window.location.hash).toBe("");
    expect(window.location.href).not.toContain(TOKEN);
    expect(takePairingFragment()).toBeNull();
  });

  it("leaves other fragments alone", () => {
    window.history.replaceState(null, "", "/#about");
    expect(takePairingFragment()).toBeNull();
    expect(window.location.hash).toBe("#about");
  });
});

describe("frames", () => {
  it("encodes client frames with exact 64-bit values", () => {
    const big = 2n ** 62n + 1n;
    expect(
      fromBinary(EnvelopeSchema, authenticateFrame("ab12", big)).payload,
    ).toMatchObject({
      case: "authenticate",
      value: { key: "ab12", cursor: big },
    });
    expect(
      fromBinary(EnvelopeSchema, sendChatFrame(big, "hi")).payload,
    ).toMatchObject({
      case: "sendChat",
      value: { sessionId: big, text: "hi" },
    });
    expect(
      fromBinary(EnvelopeSchema, decideFrame(big, false)).payload,
    ).toMatchObject({
      case: "decide",
      value: { approvalId: big, approve: false },
    });
  });

  it("decodes valid engine frames exactly", () => {
    const cursor = 2n ** 53n + 1n;
    expect(decode(event({ cursor }))).toMatchObject({
      case: "event",
      value: { cursor, kind: "user", actorId: 2n },
    });
  });

  it("rejects invalid, empty, client-only, and oversized frames", () => {
    expect(decode(event({ actorId: 0n }))).toBeNull();
    expect(decode(event({ cursor: 0n }))).toBeNull();
    expect(decode(event({ kind: "Bad Kind" }))).toBeNull();
    expect(decode(new Uint8Array())).toBeNull();
    expect(decode(new Uint8Array([0xff, 0xff]))).toBeNull();
    expect(decode(authenticateFrame("ab", 0n))).toBeNull();
    expect(
      decode(
        frame({
          case: "delta",
          value: create(DeltaSchema, { sessionId: 1n, text: "" }),
        }),
      ),
    ).toBeNull();
    expect(decode(new Uint8Array(MAX_FRAME_BYTES + 1))).toBeNull();
  });
});

describe("isChatText", () => {
  it("bounds chat text by UTF-8 bytes and refuses blank or NUL text", () => {
    expect(isChatText("line one\nline two")).toBe(true);
    expect(isChatText("é".repeat(8192))).toBe(true);
    expect(isChatText("é".repeat(8193))).toBe(false);
    expect(isChatText("  \n ")).toBe(false);
    expect(isChatText("a\0b")).toBe(false);
  });
});
