import { create, toBinary } from "@bufbuild/protobuf";
import { afterEach, describe, expect, it } from "vitest";

import {
  AuthenticateSchema,
  DecideSchema,
  EventSchema,
} from "../../generated/croffle/v1/envelope_pb";
import {
  MAX_FRAME_BYTES,
  MAX_TIME_MS,
  areUploadIds,
  isChatText,
  isEffort,
  isModelOverride,
  pairingToken,
  chatMessage,
  takeConnectFragment,
  takePairingFragment,
} from "./protocol";

import {
  type RpcFrame,
  RpcFrameSchema,
} from "../../generated/croffle/v1/rpc_pb";
import { decodeRpc, encodeRpc } from "./rpcWire";
const TOKEN = "ab".repeat(32);
const ORIGIN = "http://engine.example.com:8080";

function frame(payload: RpcFrame["payload"]): Uint8Array {
  return toBinary(RpcFrameSchema, create(RpcFrameSchema, { id: 1, payload }));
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

describe("typed RPC messages", () => {
  it("encodes client messages with exact 64-bit values", () => {
    const big = 2n ** 62n + 1n;
    expect(
      decodeRpc(
        encodeRpc(0, 0, {
          case: "authenticate",
          value: create(AuthenticateSchema, { key: "ab12" }),
        }),
      )?.payload,
    ).toMatchObject({
      case: "authenticate",
      value: { key: "ab12", cursor: 0n },
    });
    expect(
      decodeRpc(
        encodeRpc(1, 30000, {
          case: "sendChat",
          value: chatMessage(big, "hi"),
        }),
      )?.payload,
    ).toMatchObject({
      case: "sendChat",
      value: { sessionId: big, text: "hi" },
    });
    expect(
      decodeRpc(
        encodeRpc(2, 30000, {
          case: "decide",
          value: create(DecideSchema, { approvalId: big, approve: false }),
        }),
      )?.payload,
    ).toMatchObject({
      case: "decide",
      value: { approvalId: big, approve: false },
    });
  });

  it("keeps model override presence and Auto explicit", () => {
    expect(chatMessage(7n, "hi").modelOverride).toBeUndefined();
    expect(
      chatMessage(7n, "hi", { provider: "codex", model: "" }).modelOverride,
    ).toMatchObject({ provider: "codex", model: "" });
    const plain = chatMessage(7n, "hi", {
      provider: "claude",
      model: "opus",
    }).modelOverride;
    expect(plain?.effort).toBeUndefined();
    expect(plain?.fast).toBeUndefined();
    expect(plain?.useSavedModel).toBe(false);
    expect(plain?.accountId).toBeUndefined();
    expect(
      chatMessage(7n, "hi", {
        provider: "claude",
        model: "",
        accountId: 2 ** 53 - 1,
      }).modelOverride?.accountId,
    ).toBe(2n ** 53n - 1n);
    expect(
      chatMessage(7n, "hi", {
        provider: "codex",
        model: "",
        effort: "xhigh",
        useSavedModel: true,
        fast: false,
      }).modelOverride,
    ).toMatchObject({
      provider: "codex",
      model: "",
      effort: "xhigh",
      useSavedModel: true,
      fast: false,
    });
    expect(
      chatMessage(7n, "hi", { provider: "codex", model: "", effort: "" })
        .modelOverride?.effort,
    ).toBe("");
  });

  it("decodes long room emoji and distinguishes human and bot actor keys", () => {
    const owner = "ab".repeat(16);
    const room = create(EventSchema, {
      cursor: 1n,
      kind: "post",
      sessionId: 1n,
      text: "hi",
      post: {
        id: "cd".repeat(16),
        author: owner,
        roomSeq: 1n,
        step: "message",
        changed: 2n,
        reactions: [
          {
            emoji: "🧑🏽‍❤️‍💋‍🧑🏻",
            by: [owner, `${owner}:7`, `${owner}:9223372036854775807`],
          },
        ],
      },
    });
    const decode = (value: typeof room) =>
      decodeRpc(frame({ case: "event", value }));
    expect(decode(room)).not.toBeNull();
    const post = room.post;
    if (post === undefined) throw new Error("missing room post");
    for (const by of [
      [owner, owner],
      [`${owner}:0`],
      [`${owner}:01`],
      [`${owner}:-1`],
      [`${owner}:9223372036854775808`],
    ]) {
      expect(
        decode({
          ...room,
          post: {
            ...post,
            reactions: [
              {
                $typeName: "croffle.v1.PostReaction",
                emoji: "👍",
                by,
              },
            ],
          },
        }),
      ).toBeNull();
    }
    expect(
      decode({
        ...room,
        post: {
          ...post,
          reactions: [],
          changed: 0n,
          of: "ef".repeat(16),
          authorBot: 7n,
          emoji: "🧑🏽‍❤️‍💋‍🧑🏻",
          on: true,
        },
        kind: "post_react",
      }),
    ).not.toBeNull();
  });

  it("preserves exact event cursors and times", () => {
    const cursor = 2n ** 53n + 1n;
    expect(decodeRpc(event({ cursor }))?.payload).toMatchObject({
      case: "event",
      value: { cursor, kind: "user", actorId: 2n, createdAtMs: 0n },
    });
    for (const createdAtMs of [1_797_759_000_000n, MAX_TIME_MS]) {
      expect(decodeRpc(event({ createdAtMs }))?.payload).toMatchObject({
        case: "event",
        value: { createdAtMs },
      });
    }
  });

  it("rejects malformed, noncanonical, invalid and oversized RPC frames", () => {
    for (const fields of [
      { actorId: 0n },
      { cursor: 0n },
      { kind: "Bad Kind" },
      { createdAtMs: -1n },
      { callId: -1n },
      { createdAtMs: MAX_TIME_MS + 1n },
    ]) {
      expect(decodeRpc(event(fields))).toBeNull();
    }
    expect(decodeRpc(new Uint8Array())).toBeNull();
    expect(decodeRpc(new Uint8Array([0xff, 0xff]))).toBeNull();
    expect(decodeRpc(new Uint8Array(MAX_FRAME_BYTES + 1))).toBeNull();
    const valid = event({});
    expect(decodeRpc(new Uint8Array([...valid, 8, 1]))).toBeNull();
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
