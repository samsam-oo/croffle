import { create } from "@bufbuild/protobuf";
import { beforeEach, describe, expect, it, vi } from "vitest";

import {
  RpcDataSchema,
  RpcFilesSchema,
} from "../../generated/croffle/v1/rpc_pb";
import type { RpcClient } from "../connection/rpc";
import { RpcError } from "../connection/rpc";
import { copiesOf } from "./copies";

const { rpcCall } = vi.hoisted(() => ({ rpcCall: vi.fn<RpcClient["call"]>() }));

vi.mock(import("../connection/rpc"), async (importOriginal) => {
  const original = await importOriginal();
  return {
    ...original,
    rpcFor: vi.fn((key: string) =>
      Object.assign(new original.RpcClient(key), { call: rpcCall }),
    ),
  };
});

beforeEach(() => {
  rpcCall.mockReset();
});

describe("restoring the attachments of a message", () => {
  it("returns every original and its file metadata for editing, including multi-range files", async () => {
    const texts = ["hello,표\n".repeat(6000), "name,value\nrow,2\n"] as const;
    const originals = [
      new TextEncoder().encode(texts[0]),
      new TextEncoder().encode(texts[1]),
    ] as const;
    rpcCall.mockImplementation((request) => {
      if (request.case === "listFiles")
        return Promise.resolve({
          case: "files",
          value: create(RpcFilesSchema, {
            files: [
              { name: "notes.txt", kind: "text", size: originals[0].length },
              { name: "a.csv", kind: "csv", size: originals[1].length },
            ],
          }),
        });
      if (request.case !== "download") throw new Error("unexpected RPC");
      const bytes = originals[request.value.index];
      if (bytes === undefined) throw new Error("unexpected file");
      const { offset } = request.value;
      return Promise.resolve({
        case: "data",
        value: create(RpcDataSchema, {
          offset,
          size: bytes.length,
          data: bytes.subarray(offset, offset + 48 * 1024),
        }),
      });
    });
    const restored = await copiesOf("fake-key", 45n, 0, 2);
    expect(restored.images).toEqual([]);
    expect(restored.files).toMatchObject([
      { name: "notes.txt", type: "text", truncated: false },
      { name: "a.csv", type: "csv", truncated: false },
    ]);
    expect(
      await Promise.all(restored.files.map(({ data }) => data.text())),
    ).toEqual(texts);
    expect(
      rpcCall.mock.calls
        .filter(([request]) => request.case === "download")
        .map(([request]) => request.value),
    ).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ cursor: 45n, index: 0, offset: 48 * 1024 }),
        expect.objectContaining({ cursor: 45n, index: 1, offset: 0 }),
      ]),
    );
  });

  it("refuses to take a message back when an original cannot be recovered", async () => {
    rpcCall
      .mockResolvedValueOnce({
        case: "files",
        value: create(RpcFilesSchema, {
          files: [{ name: "a.txt", kind: "text", size: 8 }],
        }),
      })
      .mockRejectedValueOnce(new RpcError("not_found"));
    await expect(copiesOf("fake-key", 45n, 0, 1)).rejects.toMatchObject({
      code: "not_found",
    });
  });

  it("does not silently restore only a subset of a message's files", async () => {
    rpcCall.mockResolvedValue({ case: "files", value: create(RpcFilesSchema) });
    await expect(copiesOf("fake-key", 45n, 0, 2)).rejects.toThrow("no file");
  });
});
