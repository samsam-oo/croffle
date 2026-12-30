import { create } from "@bufbuild/protobuf";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { RpcMethod, RpcReplySchema } from "../../generated/croffle/v1/rpc_pb";
import { invoke, type InvokeReply } from "./domainRpc";
import type * as DomainRpc from "./domainRpc";
import {
  createBot,
  listBots,
  listNodes,
  loadTree,
  loadBotReply,
  loadBotWaits,
  request,
  requestIfChanged,
  revokeDevice,
} from "./http";
import { RpcError, rpcFor } from "./rpc";

vi.mock("./domainRpc", () => ({ invoke: vi.fn() }));

const call = vi.mocked(invoke);
const KEY = "test-device";

function reply(raw: string, overrides: Partial<InvokeReply> = {}): InvokeReply {
  return {
    status: 200,
    raw,
    etag: "",
    browser: false,
    mime: "",
    bytes: new Uint8Array(),
    ...overrides,
  };
}

beforeEach(() => {
  call.mockReset();
});

describe("paired domain adapters", () => {
  it("loads the startup bot list and chat tree without node-only scope metadata", async () => {
    const actual = await vi.importActual<typeof DomainRpc>("./domainRpc");
    call.mockImplementation(actual.invoke);
    const transport = vi
      .spyOn(rpcFor(KEY), "call")
      .mockImplementation((payload) => {
        if (payload.case !== "invoke")
          return Promise.reject(new RpcError("invalid"));
        // The domain admission contract rejects nonzero scopes on these calls.
        expect(payload.value.scopes).toBe(0);
        const data = actual.encodeValue(
          payload.value.method === RpcMethod.BOTS_LIST
            ? "[]"
            : '{"chats":[],"folders":[],"order":[]}',
        );
        return Promise.resolve({
          case: "reply",
          value: create(RpcReplySchema, {
            status: 200,
            size: data.length,
            data,
          }),
        });
      });
    try {
      await expect(listBots(KEY)).resolves.toEqual([]);
      await expect(loadTree(KEY)).resolves.toEqual({
        chats: [],
        folders: [],
        order: [],
      });
      expect(
        transport.mock.calls.map(([payload]) =>
          payload.case === "invoke" ? payload.value.method : null,
        ),
      ).toEqual([RpcMethod.BOTS_LIST, RpcMethod.CHAT_TREE_GET]);
    } finally {
      transport.mockRestore();
    }
  });

  it("preserves exact request integers and structured refusal details", async () => {
    call.mockResolvedValue(
      reply('{"error":"conflict","revision":9223372036854775807}', {
        status: 409,
      }),
    );
    await expect(
      request(RpcMethod.CHAT_REWIND, KEY, { cursor: 9007199254740993n }),
    ).rejects.toMatchObject({
      status: 409,
      code: "conflict",
      details: { revision: 9223372036854775807n },
    });
    expect(call).toHaveBeenCalledExactlyOnceWith(
      KEY,
      RpcMethod.CHAT_REWIND,
      expect.objectContaining({ body: '{"cursor":9007199254740993}' }),
    );
  });

  it("keeps authentication loss terminal for revocation callers", async () => {
    call.mockRejectedValue(new RpcError("unauthorized"));
    await expect(revokeDevice(KEY, 7)).rejects.toMatchObject({
      status: 401,
      code: "unauthorized",
    });
    expect(call).toHaveBeenCalledExactlyOnceWith(
      KEY,
      RpcMethod.DEVICE_REVOKE,
      expect.objectContaining({ target: 7n }),
    );
  });

  it("accepts the self-revocation acknowledgement before the socket closes", async () => {
    call.mockResolvedValue(reply(""));
    await expect(revokeDevice(KEY, 7)).resolves.toBeUndefined();
    expect(call).toHaveBeenCalledExactlyOnceWith(
      KEY,
      RpcMethod.DEVICE_REVOKE,
      expect.objectContaining({ target: 7n }),
    );
  });

  it("still checks nonempty revocation acknowledgements against the target", async () => {
    call.mockResolvedValueOnce(reply('{"id":7}'));
    await expect(revokeDevice(KEY, 7)).resolves.toBeUndefined();
    call.mockResolvedValueOnce(reply('{"id":8}'));
    await expect(revokeDevice(KEY, 7)).rejects.toMatchObject({
      code: "invalid",
    });
  });

  it("does not replay an interrupted mutation", async () => {
    const controller = new AbortController();
    controller.abort();
    call.mockRejectedValue(new RpcError("cancelled"));
    await expect(
      request(
        RpcMethod.CHAT_TREE_CHANGE,
        KEY,
        { op: "organize" },
        undefined,
        95_000,
        controller.signal,
      ),
    ).rejects.toMatchObject({ code: "cancelled" });
    expect(call).toHaveBeenCalledTimes(1);
    expect(call).toHaveBeenCalledWith(
      KEY,
      RpcMethod.CHAT_TREE_CHANGE,
      expect.objectContaining({ signal: controller.signal, timeoutMs: 95_000 }),
    );
  });

  it("accepts a conditional unchanged reply without parsing an empty body", async () => {
    call.mockResolvedValue(reply("", { status: 304, etag: '"current"' }));
    await expect(
      requestIfChanged(RpcMethod.PEOPLE_GET, KEY, '"current"', 4096, 15_000),
    ).resolves.toBeNull();
    expect(call).toHaveBeenCalledWith(
      KEY,
      RpcMethod.PEOPLE_GET,
      expect.objectContaining({ etag: '"current"', maxBytes: 4096 }),
    );
  });

  it("takes browser availability from typed reply metadata", async () => {
    call.mockResolvedValue(reply("[]", { browser: true }));
    await expect(listNodes(KEY)).resolves.toEqual({
      nodes: [],
      defaultBrowser: true,
    });
    expect(call).toHaveBeenCalledWith(
      KEY,
      RpcMethod.NODES_LIST,
      expect.objectContaining({ scopes: 31 }),
    );
  });

  it("encodes delegation list queries as string fields, not a URL", async () => {
    call.mockResolvedValue(
      reply(
        '{"session_id":13,"title":null,"hidden":true,"waits":[],"next_before":null}',
      ),
    );
    const signal = new AbortController().signal;
    await loadBotWaits(KEY, 13n, "17:3", signal);
    expect(call).toHaveBeenCalledExactlyOnceWith(
      KEY,
      RpcMethod.BOT_WAITS_LIST,
      expect.objectContaining({
        body: '{"session_id":"13","limit":"100","before":"17:3"}',
        timeoutMs: 15_000,
        signal,
      }),
    );
  });

  it("binds full-reply pages to the job target and original byte offset", async () => {
    call.mockResolvedValue(
      reply(
        '{"job_id":7,"target_bot_id":2,"target_bot_name":null,"text":"reply","offset":12,"next":18}',
      ),
    );
    const signal = new AbortController().signal;
    await expect(loadBotReply(KEY, 13n, 7, 12, signal)).resolves.toMatchObject({
      job_id: 7,
      offset: 12,
      next: 18,
    });
    expect(call).toHaveBeenCalledExactlyOnceWith(
      KEY,
      RpcMethod.BOT_WAIT_REPLY,
      expect.objectContaining({
        target: 7n,
        body: '{"session_id":"13","offset":"12"}',
        signal,
      }),
    );
  });

  it("rejects oversized reviewed imports before sending any RPC", async () => {
    await expect(
      createBot(KEY, "Imported bot", undefined, {
        soul: "x".repeat(1024 * 1024),
      }),
    ).rejects.toMatchObject({ status: 413, code: "payload_too_large" });
    expect(call).not.toHaveBeenCalled();
  });
});
