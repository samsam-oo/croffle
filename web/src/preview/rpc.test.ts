import { afterEach, describe, expect, it, vi } from "vitest";

import { watch } from "../features/connection/changes";
import { invoke } from "../features/connection/domainRpc";
import { closeRpc } from "../features/connection/rpc";
import { RpcMethod } from "../generated/croffle/v1/rpc_pb";
import { installFixtureRpc } from "./rpc";

// Exercise the real client and value codec against the DEV-only socket.
vi.unmock("../features/connection/domainRpc");

const KEY = "ab".repeat(32);
const NativeSocket = window.WebSocket;
afterEach(() => {
  closeRpc(KEY);
  window.WebSocket = NativeSocket;
  vi.unstubAllGlobals();
});

describe("offline preview RPC", () => {
  it("answers real RPC calls and refusals without using fetch or a native socket", async () => {
    const network = vi.fn(() => {
      throw new Error("Network forbidden in preview");
    });
    vi.stubGlobal("fetch", network);
    const fixture = vi
      .fn<typeof fetch>()
      .mockResolvedValueOnce(Response.json({ enabled: true }))
      .mockResolvedValueOnce(
        Response.json({ error: "forbidden" }, { status: 403 }),
      );
    installFixtureRpc(fixture);
    await expect(
      invoke(KEY, RpcMethod.AUTO_ORGANIZE_GET),
    ).resolves.toMatchObject({ status: 200, raw: '{"enabled":true}' });
    await expect(invoke(KEY, RpcMethod.VAULT_GET)).resolves.toMatchObject({
      status: 403,
      raw: '{"error":"forbidden"}',
    });
    expect(network).not.toHaveBeenCalled();
    expect(fixture.mock.calls.map(([path]) => path)).toEqual([
      "/api/chat/auto-organize",
      "/api/vault",
    ]);
  });

  it("transfers credited requests and chunked replies through the real codec", async () => {
    const text = "다".repeat(30_000);
    const raw = JSON.stringify({ text });
    const fixture = vi.fn<typeof fetch>().mockImplementation((_path, init) => {
      expect(init?.body).toBe(raw);
      return Promise.resolve(
        new Response(raw, {
          headers: { "Content-Type": "application/json" },
        }),
      );
    });
    installFixtureRpc(fixture);
    const reply = await invoke(KEY, RpcMethod.SKILLS, { body: raw });
    expect(reply.status).toBe(200);
    expect(reply.raw).toBe(raw);
    expect(fixture).toHaveBeenCalledOnce();
  });

  it("invalidates mounted views after a successful mutation, never a fixture read", async () => {
    const fixture = vi
      .fn<typeof fetch>()
      .mockImplementation(() =>
        Promise.resolve(Response.json({ enabled: true })),
      );
    installFixtureRpc(fixture);
    const refresh = vi.fn();
    const stop = watch(KEY, [RpcMethod.AUTO_ORGANIZE_GET], refresh);
    try {
      await invoke(KEY, RpcMethod.AUTO_ORGANIZE_GET);
      expect(refresh).not.toHaveBeenCalled();
      await invoke(KEY, RpcMethod.AUTO_ORGANIZE_SET, {
        body: '{"enabled":true}',
      });
      expect(refresh).toHaveBeenCalledOnce();
    } finally {
      stop();
    }
  });

  it("suppresses media connections rather than opening a real screen", async () => {
    const fixture = vi.fn<typeof fetch>();
    installFixtureRpc(fixture);
    const socket = new WebSocket(
      "ws://engine.example.com/rpc/media",
      "croffle.media.v1",
    );
    const opened = Promise.withResolvers<Event>();
    socket.onopen = (event) => {
      opened.resolve(event);
    };
    await opened.promise;
    socket.send(new Uint8Array([1, 2, 3]));
    expect(fixture).not.toHaveBeenCalled();
    socket.close();
  });
});
