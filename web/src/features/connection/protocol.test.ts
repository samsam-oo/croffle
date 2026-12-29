import { create, fromBinary, toBinary } from "@bufbuild/protobuf";
import { afterEach, describe, expect, it } from "vitest";

import {
  type Envelope,
  EnvelopeSchema,
  EventSchema,
} from "../../generated/croffle/v1/envelope_pb";
import {
  MAX_FRAME_BYTES,
  MAX_TIME_MS,
  areUploadIds,
  authenticateFrame,
  decode,
  decideFrame,
  isChatText,
  isEffort,
  isModelOverride,
  pairingToken,
  sendChatFrame,
  takeConnectFragment,
  takePairingFragment,
} from "./protocol";

const TOKEN = "ab".repeat(32);
const ORIGIN = "http://engine.example.com:8080";

function frame(payload: Envelope["payload"]): Uint8Array {
  return toBinary(EnvelopeSchema, create(EnvelopeSchema, { payload }));
}

function event(fields: {
  cursor?: bigint;
  kind?: string;
  actorId?: bigint;
  createdAtMs?: bigint;
  callId?: bigint;
}) {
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

  it("takes a connection request apart from a pairing token", () => {
    window.history.replaceState(null, "", `/?x=1#connect=${TOKEN}`);
    expect(takePairingFragment()).toBeNull();
    expect(takeConnectFragment()).toBe(TOKEN);
    expect(window.location.href).not.toContain(TOKEN);
    expect(takeConnectFragment()).toBeNull();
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

  it("encodes a model override only when given, keeping Auto explicit", () => {
    const plain = sendChatFrame(7n, "hi");
    const auto = sendChatFrame(7n, "hi", { provider: "codex", model: "" });
    // The plain frame keeps the bytes of a client without overrides.
    expect(Array.from(plain)).toEqual([
      0x2a, 0x06, 0x08, 0x07, 0x12, 0x02, 0x68, 0x69,
    ]);
    expect(auto.length).toBeGreaterThan(plain.length);
    expect(fromBinary(EnvelopeSchema, auto).payload).toMatchObject({
      case: "sendChat",
      value: { modelOverride: { provider: "codex", model: "" } },
    });
  });

  it("encodes effort, saved model, and Fast only when given", () => {
    const sent = (override: Parameters<typeof sendChatFrame>[2]) => {
      const payload = fromBinary(
        EnvelopeSchema,
        sendChatFrame(7n, "hi", override),
      ).payload;
      return payload.case === "sendChat"
        ? payload.value.modelOverride
        : undefined;
    };
    const plain = sent({ provider: "claude", model: "opus" });
    expect(plain?.effort).toBeUndefined();
    expect(plain?.fast).toBeUndefined();
    expect(plain?.useSavedModel).toBe(false);
    expect(plain?.accountId).toBeUndefined();
    // The largest account ID a number holds exactly reaches the wire intact.
    expect(
      sent({ provider: "claude", model: "", accountId: 2 ** 53 - 1 })
        ?.accountId,
    ).toBe(2n ** 53n - 1n);
    // An empty effort is an explicit Auto, not the saved effort.
    expect(sent({ provider: "codex", model: "", effort: "" })?.effort).toBe("");
    expect(
      sent({
        provider: "codex",
        model: "",
        effort: "xhigh",
        useSavedModel: true,
        fast: false,
      }),
    ).toMatchObject({
      provider: "codex",
      model: "",
      effort: "xhigh",
      useSavedModel: true,
      fast: false,
    });
  });

  it("decodes valid engine frames exactly", () => {
    const cursor = 2n ** 53n + 1n;
    expect(decode(event({ cursor }))).toMatchObject({
      case: "event",
      value: { cursor, kind: "user", actorId: 2n },
    });
  });

  it("decodes event times exactly, keeping an absent time unknown", () => {
    expect(decode(event({}))).toMatchObject({
      value: { createdAtMs: 0n },
    });
    for (const createdAtMs of [1_797_759_000_000n, MAX_TIME_MS]) {
      expect(decode(event({ createdAtMs }))).toMatchObject({
        case: "event",
        value: { createdAtMs },
      });
    }
  });

  it("rejects invalid, empty, client-only, and oversized frames", () => {
    expect(decode(event({ actorId: 0n }))).toBeNull();
    expect(decode(event({ cursor: 0n }))).toBeNull();
    expect(decode(event({ kind: "Bad Kind" }))).toBeNull();
    expect(decode(event({ createdAtMs: -1n }))).toBeNull();
    expect(decode(event({ callId: -1n }))).toBeNull();
    expect(decode(event({ createdAtMs: MAX_TIME_MS + 1n }))).toBeNull();
    expect(decode(new Uint8Array())).toBeNull();
    expect(decode(new Uint8Array([0xff, 0xff]))).toBeNull();
    expect(decode(authenticateFrame("ab", 0n))).toBeNull();
    // The retired Delta frame (field 10: session 1, text "a").
    expect(
      decode(new Uint8Array([0x52, 0x05, 0x08, 0x01, 0x12, 0x01, 0x61])),
    ).toBeNull();
    expect(decode(new Uint8Array(MAX_FRAME_BYTES + 1))).toBeNull();
  });
});

describe("areUploadIds", () => {
  it("takes up to six distinct lowercase hex IDs of images and files together", () => {
    const ids = Array.from("1234567", (digit) => digit.repeat(32));
    expect(areUploadIds([], [])).toBe(true);
    expect(areUploadIds(ids.slice(0, 6), [])).toBe(true);
    expect(areUploadIds(ids.slice(0, 2), ids.slice(2, 6))).toBe(true);
    expect(areUploadIds(ids.slice(0, 3), ids.slice(3))).toBe(false);
    for (const bad of ["", "a".repeat(31), "a".repeat(33), "A".repeat(32)]) {
      expect(areUploadIds([bad], [])).toBe(false);
      expect(areUploadIds([], [bad])).toBe(false);
    }
    expect(areUploadIds([], ["a".repeat(32), "a".repeat(32)])).toBe(false);
  });
});

describe("isModelOverride", () => {
  it("accepts codex or claude with Auto or a settings-shaped model", () => {
    expect(isModelOverride({ provider: "claude", model: "" })).toBe(true);
    expect(isModelOverride({ provider: "claude", model: "sonnet" })).toBe(true);
    expect(
      isModelOverride({ provider: "codex", model: "gpt-5.1-codex:x_y" }),
    ).toBe(true);
    expect(isModelOverride({ provider: "codex", model: "m".repeat(96) })).toBe(
      true,
    );
    expect(isModelOverride({ provider: "codex", model: "m".repeat(97) })).toBe(
      false,
    );
    for (const model of ["-x", "a b", "a/b", "auto ", "\u00e9"]) {
      expect(isModelOverride({ provider: "claude", model })).toBe(false);
    }
    for (const provider of ["", "gemini", "Claude"]) {
      expect(isModelOverride({ provider, model: "" })).toBe(false);
    }
  });

  it("accepts Auto or an effort shaped like a level", () => {
    expect(isModelOverride({ provider: "claude", model: "", effort: "" })).toBe(
      true,
    );
    // Which levels a model has is the CLI's to say; the shape is checked here.
    for (const effort of ["none", "ultra", "x_high-2"]) {
      expect(isModelOverride({ provider: "claude", model: "", effort })).toBe(
        true,
      );
    }
    for (const effort of ["High", " high", "2x", "-low", "l".repeat(33)]) {
      expect(isModelOverride({ provider: "claude", model: "", effort })).toBe(
        false,
      );
    }
  });

  it("keeps the saved model only to override effort or Fast", () => {
    const saved = { provider: "codex", model: "", useSavedModel: true };
    expect(isModelOverride({ ...saved, effort: "" })).toBe(true);
    expect(isModelOverride({ ...saved, fast: false })).toBe(true);
    // Whether the saved model has Fast is the engine's to check.
    expect(isModelOverride({ ...saved, fast: true })).toBe(true);
    expect(isModelOverride(saved)).toBe(false);
    expect(
      isModelOverride({ ...saved, model: "gpt-5.5", effort: "high" }),
    ).toBe(false);
  });

  it("pins only a positive safe account, never with the saved model", () => {
    const pinned = { provider: "claude", model: "opus" };
    for (const accountId of [1, 12, Number.MAX_SAFE_INTEGER]) {
      expect(isModelOverride({ ...pinned, accountId })).toBe(true);
    }
    expect(
      isModelOverride({ provider: "codex", model: "", accountId: 3 }),
    ).toBe(true);
    for (const accountId of [0, -1, 1.5, 2 ** 53, Number.NaN, Infinity]) {
      expect(isModelOverride({ ...pinned, accountId })).toBe(false);
    }
    expect(
      isModelOverride({
        provider: "claude",
        model: "",
        effort: "low",
        useSavedModel: true,
        accountId: 3,
      }),
    ).toBe(false);
    // Fast still needs a named model, pinned or not.
    expect(
      isModelOverride({
        provider: "codex",
        model: "",
        fast: true,
        accountId: 3,
      }),
    ).toBe(false);
  });

  it("turns Fast on only for a named model", () => {
    expect(
      isModelOverride({ provider: "codex", model: "model-a", fast: true }),
    ).toBe(true);
    expect(isModelOverride({ provider: "codex", model: "", fast: false })).toBe(
      true,
    );
    expect(isModelOverride({ provider: "codex", model: "", fast: true })).toBe(
      false,
    );
  });
});

describe("isEffort", () => {
  it("checks the shape of a level, never Auto", () => {
    for (const level of ["low", "xhigh", "x", "a_b-2", `a${"b".repeat(31)}`]) {
      expect(isEffort(level)).toBe(true);
    }
    for (const level of [
      "",
      "High",
      "2low",
      "_low",
      "lo w",
      "low\n",
      "é",
      `a${"b".repeat(32)}`,
    ]) {
      expect(isEffort(level)).toBe(false);
    }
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
