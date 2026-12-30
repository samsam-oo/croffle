import { describe, expect, it, vi } from "vitest";

import { RpcMethod } from "../generated/croffle/v1/rpc_pb";
import { domainFixture } from "../preview/domainFixtures";
import { invokeFixture } from "./domainFixtures";

describe("memory-only domain fixtures", () => {
  it("preserves query values and an exact target without adding an input body", () => {
    expect(
      domainFixture(RpcMethod.BOT_WAIT_REPLY, {
        target: 9_007_199_254_740_993n,
        body: '{"session_id":"10","offset":"7"}',
      }),
    ).toEqual({
      verb: "GET",
      path: "/api/bot-waits/9007199254740993/reply?session_id=10&offset=7",
      body: undefined,
    });
    expect(() => domainFixture(RpcMethod.UNSPECIFIED)).toThrow();
  });

  it("keeps refusals and raw malformed data for the actual service parser", async () => {
    const fixture = vi
      .fn<typeof fetch>()
      .mockResolvedValue(
        new Response("private malformed diagnostic", { status: 403 }),
      );
    await expect(
      invokeFixture(fixture, "fixture-key", RpcMethod.VAULT_GET),
    ).resolves.toMatchObject({
      status: 403,
      raw: "private malformed diagnostic",
      mime: "",
    });
    expect(fixture).toHaveBeenCalledOnce();
  });

  it("does not turn raw node bytes into JSON", async () => {
    const fixture = vi.fn<typeof fetch>().mockResolvedValue(
      new Response(new Uint8Array([0, 255, 17]), {
        headers: { "Content-Type": "application/octet-stream" },
      }),
    );
    const reply = await invokeFixture(
      fixture,
      "fixture-key",
      RpcMethod.NODE_BOT_IMPORT,
      { target: 3n },
    );
    expect(reply).toMatchObject({
      raw: "",
      mime: "application/octet-stream",
      bytes: new Uint8Array([0, 255, 17]),
    });
  });

  it("keeps an image fixture without HTTP MIME as opaque raw RPC bytes", async () => {
    const bytes = new Uint8Array([0x89, 0x50, 0x4e, 0x47]);
    const fixture = vi
      .fn<typeof fetch>()
      .mockResolvedValue(new Response(bytes));
    const reply = await invokeFixture(
      fixture,
      "fixture-key",
      RpcMethod.IMAGE_DOWNLOAD,
      { target: 7n, index: 0 },
    );
    expect(reply).toMatchObject({
      raw: "",
      mime: "application/octet-stream",
      bytes,
    });
  });

  it("bounds streamed UTF-8 replies even without Content-Length", async () => {
    const fixture = vi
      .fn<typeof fetch>()
      .mockResolvedValue(new Response("다음"));
    await expect(
      invokeFixture(fixture, "fixture-key", RpcMethod.BOTS_LIST, {
        maxBytes: 5,
      }),
    ).rejects.toMatchObject({ code: "invalid" });
  });

  it("never calls even a fixture for an already cancelled operation", async () => {
    const fixture = vi.fn<typeof fetch>();
    const controller = new AbortController();
    controller.abort();
    await expect(
      invokeFixture(fixture, "fixture-key", RpcMethod.BOTS_LIST, {
        signal: controller.signal,
      }),
    ).rejects.toMatchObject({ code: "cancelled" });
    expect(fixture).not.toHaveBeenCalled();
  });
});
