import { beforeEach, describe, expect, it, vi } from "vitest";

import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { invoke } from "../connection/domainRpc";
import { RpcError } from "../connection/rpc";
import { vaultRequest } from "./api";

vi.mock("../connection/domainRpc", () => ({ invoke: vi.fn() }));

const call = vi.mocked(invoke);
function reply(raw: string, status = 200, mime = "") {
  return {
    status,
    raw,
    etag: "",
    browser: false,
    mime,
    bytes: new Uint8Array(),
  };
}

beforeEach(() => {
  call.mockReset();
});

describe("Vault RPC safety", () => {
  it("keeps revoked authentication distinguishable from a gateway failure", async () => {
    call.mockRejectedValue(new RpcError("unauthorized"));
    await expect(
      vaultRequest("device", RpcMethod.VAULT_GET),
    ).rejects.toMatchObject({ status: 401, message: "Vault request failed" });
  });

  it("refuses unrelated methods before any transport access", async () => {
    await expect(
      vaultRequest(
        "device",
        RpcMethod.NODES_LIST as typeof RpcMethod.VAULT_GET,
      ),
    ).rejects.toMatchObject({ status: 403 });
    expect(call).not.toHaveBeenCalled();
  });

  it("refuses oversized secret input before any transport access", async () => {
    await expect(
      vaultRequest("device", RpcMethod.VAULT_CHANGE, {
        value: "x".repeat(256 * 1024),
      }),
    ).rejects.toMatchObject({ status: 413 });
    expect(call).not.toHaveBeenCalled();
  });

  it.each([
    reply("private parser diagnostic"),
    reply('{"private":"diagnostic"}', 403),
    reply("", 200, "application/octet-stream"),
  ])(
    "never exposes refusal bodies or parser diagnostics (#$#)",
    async (response) => {
      call.mockResolvedValue(response);
      await expect(
        vaultRequest("device", RpcMethod.VAULT_GET),
      ).rejects.toMatchObject({
        message: "Vault request failed",
        status: response.status === 403 ? 403 : 502,
      });
    },
  );

  it("does not propagate a transport diagnostic containing secret material", async () => {
    call.mockRejectedValue(new Error("private diagnostic"));
    await expect(
      vaultRequest("device", RpcMethod.VAULT_CHANGE, { value: "secret" }),
    ).rejects.toMatchObject({
      message: "Vault request failed",
      status: 502,
    });
  });
});
