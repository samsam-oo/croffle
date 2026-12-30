import { beforeEach, describe, expect, it, vi } from "vitest";

import { invoke } from "../connection/domainRpc";
import { RpcError } from "../connection/rpc";
import { loadNodeFiles } from "./nodeImport";

vi.mock("../connection/domainRpc", () => ({ invoke: vi.fn() }));

const call = vi.mocked(invoke);
function reply(raw: string, bytes = new Uint8Array(), mime = "", status = 200) {
  return { status, raw, etag: "", browser: false, mime, bytes };
}
const signal = () => new AbortController().signal;

beforeEach(() => {
  call.mockReset();
});

describe("node import RPC", () => {
  it("preserves revoked authentication during a raw file download", async () => {
    call.mockResolvedValueOnce(
      reply('{"files":[{"path":"SOUL.md","size":2}]}'),
    );
    call.mockRejectedValueOnce(new RpcError("unauthorized"));
    await expect(
      loadNodeFiles("device", 1, "", false, signal()),
    ).rejects.toMatchObject({ status: 401, code: "unauthorized" });
  });

  it("validates the entire manifest before downloading its first file", async () => {
    call.mockResolvedValueOnce(
      reply(
        JSON.stringify({
          files: [
            { path: "SOUL.md", size: 1 },
            { path: "../secrets", size: 1 },
          ],
        }),
      ),
    );
    await expect(
      loadNodeFiles("device", 1, "", false, signal()),
    ).rejects.toThrow();
    expect(call).toHaveBeenCalledOnce();
  });

  it.each([new Uint8Array([1]), new Uint8Array([1, 2, 3])])(
    "rejects raw file bytes that differ from the validated manifest (#$#)",
    async (bytes) => {
      call.mockResolvedValueOnce(
        reply('{"files":[{"path":"SOUL.md","size":2}]}'),
      );
      call.mockResolvedValueOnce(reply("", bytes, "application/octet-stream"));
      await expect(
        loadNodeFiles("device", 1, "", false, signal()),
      ).rejects.toThrow();
    },
  );

  it("keeps binary snapshot bytes intact without exposing the home directory", async () => {
    const snapshot = "0123456789abcdef".repeat(2);
    const bytes = new Uint8Array([0, 255, 128, 13]);
    call.mockResolvedValueOnce(
      reply(
        JSON.stringify({
          files: [{ path: "state.db", size: bytes.length, snapshot }],
        }),
      ),
    );
    call.mockResolvedValueOnce(reply("", bytes, "application/octet-stream"));
    const [file] = await loadNodeFiles("device", 1, ".hermes", true, signal());
    expect(file?.webkitRelativePath).toBe("node/state.db");
    expect(await file?.arrayBuffer()).toEqual(bytes.buffer);
  });

  it("preserves an expired snapshot refusal for the import error UI", async () => {
    call.mockResolvedValueOnce(
      reply('{"files":[{"path":"SOUL.md","size":2}]}'),
    );
    call.mockResolvedValueOnce(
      reply('{"error":"gone"}', new Uint8Array(), "", 410),
    );
    await expect(
      loadNodeFiles("device", 1, "", false, signal()),
    ).rejects.toMatchObject({ status: 410 });
  });
});
