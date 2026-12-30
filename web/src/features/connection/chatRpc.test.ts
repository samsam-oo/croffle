import { create } from "@bufbuild/protobuf";
import { beforeEach, describe, expect, it, onTestFinished, vi } from "vitest";

import {
  RpcDataSchema,
  RpcFilesSchema,
  RpcOkSchema,
  RpcUploadedSchema,
} from "../../generated/croffle/v1/rpc_pb";
import type { RpcClient } from "./rpc";
import { RpcError, rpcFor } from "./rpc";
import { chatFile, chatFiles, markRead, uploadFile } from "./chatRpc";
import { RequestError } from "./http";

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

const KEY = "fake-key";
const CHUNK = 48 * 1024;
const UPLOAD_ID = "ab".repeat(16);

beforeEach(() => {
  vi.clearAllMocks();
  rpcCall.mockReset();
});

describe("chat RPC domain bindings", () => {
  it("sends the original and UTF-8 extracted text without encoding binary as text", async () => {
    rpcCall.mockResolvedValue({
      case: "uploaded",
      value: create(RpcUploadedSchema, { id: UPLOAD_ID }),
    });
    const binary = Uint8Array.from(
      { length: 2 * CHUNK + 13 },
      (_, i) => i % 256,
    );
    const text = "표의 내용\n";
    await expect(
      uploadFile(KEY, {
        name: "표.pdf",
        type: "pdf",
        data: new Blob([binary]),
        text,
        truncated: true,
      }),
    ).resolves.toBe(UPLOAD_ID);
    const request = rpcCall.mock.calls[0]?.[0];
    if (request?.case !== "upload") throw new Error("missing upload");
    const extracted = new TextEncoder().encode(text);
    expect(request.value).toMatchObject({
      name: "표.pdf",
      kind: "pdf",
      size: binary.length,
      textSize: extracted.length,
      truncated: true,
    });
    expect(request.value.token).toHaveLength(16);
    const bytes = new Uint8Array(await request.bytes.arrayBuffer());
    expect(Array.from(bytes.subarray(0, binary.length))).toEqual(
      Array.from(binary),
    );
    expect(Array.from(bytes.subarray(binary.length))).toEqual(
      Array.from(extracted),
    );
    expect(rpcCall.mock.calls[0]?.[1]).toMatchObject({ timeoutMs: 180_000 });
    expect(rpcFor).toHaveBeenCalledWith(KEY);

    await uploadFile(KEY, {
      name: "a.txt",
      type: "text",
      data: new Blob(["hi"]),
    });
    const next = rpcCall.mock.calls[1]?.[0];
    if (next?.case !== "upload") throw new Error("missing upload");
    expect(next.value).toMatchObject({
      size: 2,
      textSize: 0,
      truncated: false,
    });
    expect(next.value.token).not.toEqual(request.value.token);
    expect(await next.bytes.text()).toBe("hi");
  });

  it("lists ordered file labels without downloading their data", async () => {
    rpcCall.mockResolvedValue({
      case: "files",
      value: create(RpcFilesSchema, {
        files: [
          { name: "표.pdf", kind: "pdf", size: 72_000, truncated: true },
          { name: "notes.txt", kind: "text", size: 17 },
        ],
      }),
    });
    const controller = new AbortController();
    await expect(
      chatFiles(KEY, 2n ** 53n + 7n, controller.signal),
    ).resolves.toEqual([
      { name: "표.pdf", type: "pdf", bytes: 72_000, truncated: true },
      { name: "notes.txt", type: "text", bytes: 17, truncated: false },
    ]);
    expect(rpcCall.mock.calls).toMatchObject([
      [
        { case: "listFiles", value: { cursor: 2n ** 53n + 7n } },
        { timeoutMs: 15_000, signal: controller.signal },
      ],
    ]);
    expect(rpcCall.mock.calls[0]?.[1]?.signal).toBe(controller.signal);
  });

  it("joins multiple download ranges byte for byte into a non-executable Blob", async () => {
    const bytes = Uint8Array.from({ length: 2 * CHUNK + 3 }, (_, i) => i % 251);
    rpcCall.mockImplementation((request) => {
      if (request.case !== "download") throw new Error("unexpected call");
      const { offset } = request.value;
      return Promise.resolve({
        case: "data",
        value: create(RpcDataSchema, {
          offset,
          size: bytes.length,
          data: bytes.subarray(offset, offset + CHUNK),
        }),
      });
    });
    const blob = await chatFile(KEY, 900n, 2);
    expect(blob.type).toBe("application/octet-stream");
    expect(new Uint8Array(await blob.arrayBuffer())).toEqual(bytes);
    expect(rpcCall.mock.calls.map(([request]) => request.value)).toMatchObject([
      { cursor: 900n, index: 2, offset: 0 },
      { cursor: 900n, index: 2, offset: CHUNK },
      { cursor: 900n, index: 2, offset: 2 * CHUNK },
    ]);
  });

  it.each(["offset", "size", "short"])(
    "refuses a corrupt %s in a later download range",
    async (bad) => {
      const size = CHUNK + 3;
      rpcCall
        .mockResolvedValueOnce({
          case: "data",
          value: create(RpcDataSchema, {
            offset: 0,
            size,
            data: new Uint8Array(CHUNK),
          }),
        })
        .mockResolvedValueOnce({
          case: "data",
          value: create(RpcDataSchema, {
            offset: bad === "offset" ? 0 : CHUNK,
            size: bad === "size" ? size + 1 : size,
            data: new Uint8Array(bad === "short" ? 2 : 3),
          }),
        });
      await expect(chatFile(KEY, 900n, 0)).rejects.toMatchObject({
        code: "invalid",
      });
    },
  );

  it("uses one total deadline across download ranges and forwards cancellation", async () => {
    let now = 1000;
    const clock = vi.spyOn(Date, "now").mockImplementation(() => now);
    onTestFinished(() => {
      clock.mockRestore();
    });
    const controller = new AbortController();
    rpcCall.mockImplementation((request) => {
      if (request.case !== "download") throw new Error("unexpected call");
      const { offset } = request.value;
      now += 1000;
      return Promise.resolve({
        case: "data",
        value: create(RpcDataSchema, {
          offset,
          size: CHUNK + 1,
          data: new Uint8Array(offset === 0 ? CHUNK : 1),
        }),
      });
    });
    await chatFile(KEY, 900n, 0, controller.signal);
    expect(rpcCall.mock.calls.map(([, options]) => options)).toEqual([
      { timeoutMs: 180_000, signal: controller.signal },
      { timeoutMs: 179_000, signal: controller.signal },
    ]);
  });

  it("keeps exact chat cursors and selects only the corresponding read-mark pair", async () => {
    rpcCall.mockResolvedValue({ case: "ok", value: create(RpcOkSchema) });
    await markRead(KEY, { chat: 7, cursor: 2n ** 53n + 9n });
    await markRead(KEY, { room: "a:b", count: 31 });
    expect(rpcCall.mock.calls.map(([request]) => request)).toMatchObject([
      {
        case: "markRead",
        value: { chat: 7n, cursor: 2n ** 53n + 9n, room: "", count: 0n },
      },
      {
        case: "markRead",
        value: { chat: 0n, cursor: 0n, room: "a:b", count: 31n },
      },
    ]);
  });

  it.each([
    ["unauthorized", 401],
    ["forbidden", 403],
    ["not_found", 404],
    ["limited", 429],
    ["timeout", 408],
    ["unavailable", 503],
    ["cancelled", 0],
  ])(
    "preserves %s for consumers without an HTTP fallback",
    async (code, status) => {
      rpcCall.mockRejectedValue(new RpcError(code));
      const result = chatFiles(KEY, 900n);
      await expect(result).rejects.toBeInstanceOf(RequestError);
      await expect(result).rejects.toMatchObject({ code, status });
    },
  );

  it("refuses incorrect reply kinds and malformed upload IDs", async () => {
    rpcCall.mockResolvedValue({ case: "ok", value: create(RpcOkSchema) });
    await expect(chatFiles(KEY, 900n)).rejects.toMatchObject({
      code: "invalid",
    });
    await expect(chatFile(KEY, 900n, 0)).rejects.toMatchObject({
      code: "invalid",
    });
    rpcCall.mockResolvedValue({
      case: "uploaded",
      value: create(RpcUploadedSchema, { id: "../unsafe" }),
    });
    await expect(
      uploadFile(KEY, { name: "a.txt", type: "text", data: new Blob(["a"]) }),
    ).rejects.toMatchObject({ code: "invalid" });
    await expect(markRead(KEY, { chat: 1, cursor: 2n })).rejects.toMatchObject({
      code: "invalid",
    });
  });

  it.each([
    { name: "", kind: "pdf", size: 1 },
    { name: "a.exe", kind: "exe", size: 1 },
    { name: "a.txt", kind: "text", size: 1024 * 1024 + 1 },
    { name: "a.pdf", kind: "pdf", size: 10 * 1024 * 1024 + 1 },
  ])("refuses invalid file labels %#", async (file) => {
    rpcCall.mockResolvedValue({
      case: "files",
      value: create(RpcFilesSchema, { files: [file] }),
    });
    await expect(chatFiles(KEY, 900n)).rejects.toMatchObject({
      code: "invalid",
    });
  });
});
