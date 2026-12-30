// @vitest-environment node
import { create, fromBinary, toBinary } from "@bufbuild/protobuf";
import { beforeEach, describe, expect, it, vi } from "vitest";

import {
  RpcMethod,
  RpcOkSchema,
  RpcReplySchema,
  RpcValueSchema,
} from "../../generated/croffle/v1/rpc_pb";
import type { RpcClient } from "./rpc";
import { RpcError, rpcFor } from "./rpc";
import { decodeValue, encodeValue, invoke } from "./domainRpc";

vi.unmock("./domainRpc");

const { rpcCall } = vi.hoisted(() => ({
  rpcCall: vi.fn<RpcClient["call"]>(),
}));

vi.mock(import("./rpc"), async (importOriginal) => {
  const original = await importOriginal();
  return {
    ...original,
    rpcFor: vi.fn((key: string) =>
      Object.assign(new original.RpcClient(key), { call: rpcCall }),
    ),
  };
});

beforeEach(() => {
  vi.clearAllMocks();
  rpcCall.mockReset();
});

describe("structured domain value codec", () => {
  it("keeps exact signed/unsigned limits and numeric-looking field order", () => {
    const raw =
      '{"10":18446744073709551615,"2":9223372036854775807,"a":-9223372036854775808,"0":9007199254740993,"__proto__":null,"":false}';
    const bytes = encodeValue(raw);
    expect(decodeValue(bytes)).toBe(raw);
    const value = fromBinary(RpcValueSchema, bytes);
    if (value.kind.case !== "object") throw new Error("expected object");
    expect(value.kind.value.fields.map((field) => field.name)).toEqual([
      "10",
      "2",
      "a",
      "0",
      "__proto__",
      "",
    ]);
    expect(value.kind.value.fields[0]?.value?.kind).toEqual({
      case: "unsigned",
      value: 18446744073709551615n,
    });
    expect(value.kind.value.fields[2]?.value?.kind).toEqual({
      case: "integer",
      value: -9223372036854775808n,
    });
    expect(encodeValue("null")).toEqual(Uint8Array.of(8, 1));
    expect(encodeValue("false")).toEqual(Uint8Array.of(16, 0));
    expect(encodeValue("-1")).toEqual(Uint8Array.of(24, 1));
    expect(encodeValue("0")).toEqual(Uint8Array.of(32, 0));
  });

  it("keeps IEEE-754 bits including negative zero and real-valued integers", () => {
    for (const real of [
      -0,
      0,
      1,
      -1,
      Number.MIN_VALUE,
      Number.MAX_VALUE,
      Math.PI,
      9007199254740992,
    ]) {
      const bytes = toBinary(
        RpcValueSchema,
        create(RpcValueSchema, { kind: { case: "real", value: real } }),
      );
      const raw = decodeValue(bytes);
      expect(encodeValue(raw)).toEqual(bytes);
      expect(Object.is(Number(raw), real)).toBe(true);
    }
    expect(decodeValue(encodeValue("-0"))).toBe("-0.0");
    expect(decodeValue(encodeValue("1e0"))).toBe("1.0");
  });

  it("round-trips Unicode, escapes, ordered nested records and empty containers", () => {
    const raw =
      '{"순서":[null,true,false,"é😀\\n\\u0000\\"\\\\",{},[]],"a":{"2":1,"1":2}}';
    expect(decodeValue(encodeValue(raw))).toBe(raw);
    expect(decodeValue(encodeValue(' { "\\u0061" : "\\ud83d\\ude00" } '))).toBe(
      '{"a":"😀"}',
    );
  });

  it.each([
    "",
    " ",
    "undefined",
    "[1,]",
    '{"a":1,}',
    "01",
    "+1",
    "1.",
    "1e",
    "true false",
    '{"a":1,"\\u0061":2}',
    '{"x":{"a":null,"a":true}}',
    '"\\ud800"',
    '"\\udc00"',
    '"\ud800"',
    '"\udc00"',
    '"\\x20"',
    '"line\nbreak"',
    "NaN",
    "Infinity",
    "1e400",
    "-9223372036854775809",
    "18446744073709551616",
  ])("refuses malformed or lossy JSON %j", (raw) => {
    expect(() => encodeValue(raw)).toThrow(RpcError);
  });

  it("uses the shared depth bound with the root at depth zero", () => {
    const boundary = "[".repeat(32) + "null" + "]".repeat(32);
    expect(decodeValue(encodeValue(boundary))).toBe(boundary);
    expect(() => encodeValue(`[${boundary}]`)).toThrow(RpcError);
    // Construct a wire value independently of the encoder's depth guard.
    let value = create(RpcValueSchema, {
      kind: { case: "nullValue", value: true },
    });
    for (let i = 0; i < 33; i++) {
      value = create(RpcValueSchema, {
        kind: { case: "array", value: { items: [value] } },
      });
    }
    expect(() => decodeValue(toBinary(RpcValueSchema, value))).toThrow(
      RpcError,
    );
  });

  it("enforces exact encoded-byte limits including UTF-8 and message overhead", () => {
    const raw = '{"😀":["é",-9223372036854775808,18446744073709551615]}';
    const bytes = encodeValue(raw);
    expect(encodeValue(raw, bytes.length)).toEqual(bytes);
    expect(() => encodeValue(raw, bytes.length - 1)).toThrow(RpcError);
    expect(decodeValue(bytes, bytes.length)).toBe(raw);
    expect(() => decodeValue(bytes, bytes.length - 1)).toThrow(RpcError);
    for (const limit of [-1, 0.5, NaN, Infinity, 128 * 1024 * 1024 + 1]) {
      expect(() => encodeValue("null", limit)).toThrow(RpcError);
      expect(() => decodeValue(Uint8Array.of(8, 1), limit)).toThrow(RpcError);
    }
  });

  it.each([
    [],
    [8, 0],
    [8, 1, 8, 1],
    [8, 1, 16, 1],
    [8, 129, 0],
    [8, 1, 72, 1],
    [24, 0],
    [24, 2],
    [50, 1, 0xff],
    [50, 3, 0xed, 0xa0, 0x80],
    [58, 2, 10, 0],
    [66, 2, 10, 0],
  ])(
    "rejects missing, noncanonical, unknown or invalid wire values %j",
    (...bytes) => {
      expect(() => decodeValue(Uint8Array.from(bytes))).toThrow(RpcError);
    },
  );

  it("accounts for varint length boundaries in nested values", () => {
    for (const length of [0, 1, 127, 128, 16383, 16384]) {
      const raw = `{"value":["${"a".repeat(length)}"]}`;
      const bytes = encodeValue(raw);
      expect(encodeValue(raw, bytes.length)).toEqual(bytes);
      expect(() => encodeValue(raw, bytes.length - 1)).toThrow(RpcError);
      expect(decodeValue(bytes)).toBe(raw);
    }
  });

  it("rejects duplicate object names and absent field values on the wire", () => {
    const nil = create(RpcValueSchema, {
      kind: { case: "nullValue", value: true },
    });
    for (const fields of [
      [
        { name: "x", value: nil },
        { name: "x", value: nil },
      ],
      [{ name: "missing" }],
    ]) {
      const value = create(RpcValueSchema, {
        kind: { case: "object", value: { fields } },
      });
      expect(() => decodeValue(toBinary(RpcValueSchema, value))).toThrow(
        RpcError,
      );
    }
    for (const real of [NaN, Infinity, -Infinity]) {
      const value = create(RpcValueSchema, {
        kind: { case: "real", value: real },
      });
      expect(() => decodeValue(toBinary(RpcValueSchema, value))).toThrow(
        RpcError,
      );
    }
  });
});

function reply(raw = "null", status = 200) {
  const data = encodeValue(raw);
  return {
    case: "reply" as const,
    value: create(RpcReplySchema, { status, size: data.length, data }),
  };
}

describe("domain invoke", () => {
  it("uses a concrete method, exact metadata and inline protobuf, never JSON bytes", async () => {
    rpcCall.mockResolvedValue(reply('{"result":18446744073709551615}'));
    const signal = new AbortController().signal;
    const result = await invoke("paired-key", RpcMethod.NODE_SET_NAME, {
      target: 9007199254740993n,
      index: 2,
      scopes: 31,
      etag: '"previous"',
      body: '{"name":"노드"}',
      timeoutMs: 15000,
      maxBytes: 1000,
      signal,
    });
    const request = rpcCall.mock.calls[0]?.[0];
    if (request?.case !== "invoke") throw new Error("missing invoke");
    expect(request.value).toMatchObject({
      method: RpcMethod.NODE_SET_NAME,
      target: 9007199254740993n,
      index: 2,
      scopes: 31,
      etag: '"previous"',
      mime: "",
      cookie: "",
      port: 0,
    });
    expect(request.value.data).toEqual(encodeValue('{"name":"노드"}'));
    expect(request.value.size).toBe(request.value.data.length);
    expect(request.bytes).toBeUndefined();
    expect(rpcFor).toHaveBeenCalledWith("paired-key");
    expect(rpcCall.mock.calls[0]?.[1]).toEqual({
      timeoutMs: 15000,
      signal,
      maxBytes: 4032,
    });
    expect(result.raw).toBe('{"result":18446744073709551615}');
  });

  it("uses Blob credit sources only above the chunk boundary", async () => {
    rpcCall.mockResolvedValue(reply());
    for (const size of [49152, 49153]) {
      const body = new Blob([new Uint8Array(size).fill(71)], {
        type: "image/png",
      });
      await invoke("key", RpcMethod.IMAGE_UPLOAD, { body });
      const request = rpcCall.mock.lastCall?.[0];
      if (request?.case !== "invoke") throw new Error("missing invoke");
      expect(request.value).toMatchObject({ size, mime: "image/png" });
      if (size === 49152) {
        expect(request.value.data).toEqual(new Uint8Array(size).fill(71));
        expect(request.bytes).toBeUndefined();
      } else {
        expect(request.value.data).toEqual(new Uint8Array());
        expect(request.bytes).toBe(body);
      }
    }
    const body = JSON.stringify("é".repeat(49152));
    await invoke("key", RpcMethod.BOT_IMPORT, { body });
    const request = rpcCall.mock.lastCall?.[0];
    if (request?.case !== "invoke" || !request.bytes)
      throw new Error("missing source");
    expect(request.value.data).toEqual(new Uint8Array());
    expect(new Uint8Array(await request.bytes.arrayBuffer())).toEqual(
      encodeValue(body),
    );
    expect(request.value.size).toBe(request.bytes.size);
  });

  it("preserves structured refusal status/detail and empty conditional responses", async () => {
    rpcCall.mockResolvedValue(
      reply(
        '{"code":"forbidden","detail":{"remaining":9007199254740993}}',
        403,
      ),
    );
    await expect(invoke("key", RpcMethod.VAULT_CHANGE)).resolves.toMatchObject({
      status: 403,
      raw: '{"code":"forbidden","detail":{"remaining":9007199254740993}}',
    });
    rpcCall.mockResolvedValue({
      case: "reply",
      value: create(RpcReplySchema, { status: 304, etag: '"same"' }),
    });
    await expect(
      invoke("key", RpcMethod.NODES_LIST, { maxBytes: 0 }),
    ).resolves.toMatchObject({
      status: 304,
      raw: "",
      etag: '"same"',
      bytes: new Uint8Array(),
    });
  });

  it("returns raw binary for images and node archives without text decoding", async () => {
    const data = Uint8Array.of(0xff, 0, 0x80, 123);
    for (const method of [
      RpcMethod.IMAGE_DOWNLOAD,
      RpcMethod.NODE_BOT_IMPORT,
    ]) {
      rpcCall.mockResolvedValue({
        case: "reply",
        value: create(RpcReplySchema, {
          status: 200,
          mime: "application/octet-stream",
          data,
          size: data.length,
        }),
      });
      const result = await invoke("key", method, { maxBytes: data.length });
      expect(result).toMatchObject({
        raw: "",
        mime: "application/octet-stream",
      });
      expect(result.bytes).toEqual(data);
      await expect(
        invoke("key", method, { maxBytes: data.length - 1 }),
      ).rejects.toThrow(RpcError);
    }
  });

  it("allows protobuf overhead but still bounds decoded UTF-8 JSON", async () => {
    rpcCall.mockResolvedValue(reply("0.0"));
    await expect(
      invoke("key", RpcMethod.USAGE_GET, { maxBytes: 3 }),
    ).resolves.toMatchObject({ raw: "0.0" });
    await expect(
      invoke("key", RpcMethod.USAGE_GET, { maxBytes: 2 }),
    ).rejects.toThrow(RpcError);
    rpcCall.mockResolvedValue(reply('"é"'));
    await expect(
      invoke("key", RpcMethod.USAGE_GET, { maxBytes: 4 }),
    ).resolves.toMatchObject({ raw: '"é"' });
    await expect(
      invoke("key", RpcMethod.USAGE_GET, { maxBytes: 3 }),
    ).rejects.toThrow(RpcError);
  });

  it("fails closed on malformed reply metadata, wrong payloads and native cookies", async () => {
    const data = encodeValue("null");
    for (const meta of [
      { size: data.length + 1 },
      { offset: 1 },
      { status: 0 },
      { status: 600 },
      { status: 304 },
      { cookie: "binding=secret" },
      { data: Uint8Array.of(8, 0), size: 2 },
    ]) {
      rpcCall.mockResolvedValue({
        case: "reply",
        value: create(RpcReplySchema, {
          status: 200,
          data,
          size: data.length,
          ...meta,
        }),
      });
      await expect(invoke("key", RpcMethod.BOTS_LIST)).rejects.toThrow(
        RpcError,
      );
    }
    rpcCall.mockResolvedValue({ case: "ok", value: create(RpcOkSchema) });
    await expect(invoke("key", RpcMethod.BOTS_LIST)).rejects.toThrow(RpcError);
  });

  it("propagates transport faults without retries and does not send invalid inputs", async () => {
    const fault = new RpcError("disconnected");
    rpcCall.mockRejectedValue(fault);
    await expect(invoke("key", RpcMethod.BOT_CREATE)).rejects.toBe(fault);
    expect(rpcCall).toHaveBeenCalledTimes(1);
    rpcCall.mockClear();
    const controller = new AbortController();
    controller.abort();
    await expect(
      invoke("key", RpcMethod.BOTS_LIST, { signal: controller.signal }),
    ).rejects.toMatchObject({ code: "cancelled" });
    for (const options of [
      { target: -1n },
      { target: 1n << 63n },
      { index: -1 },
      { scopes: 0x100000000 },
      { body: '{"a":1,"a":2}' },
      { body: new Blob(["x"]) },
      { mime: "image/png" },
      { maxBytes: -1 },
    ]) {
      await expect(invoke("key", RpcMethod.BOTS_LIST, options)).rejects.toThrow(
        RpcError,
      );
    }
    await expect(invoke("key", RpcMethod.IMAGE_UPLOAD)).rejects.toThrow(
      RpcError,
    );
    await expect(invoke("key", RpcMethod.UNSPECIFIED)).rejects.toThrow(
      RpcError,
    );
    await expect(invoke("key", 999999 as RpcMethod)).rejects.toThrow(RpcError);
    expect(rpcCall).not.toHaveBeenCalled();
  });
});
