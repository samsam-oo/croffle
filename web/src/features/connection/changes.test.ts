import { describe, expect, it, vi } from "vitest";

import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { changed, watch } from "./changes";

describe("RPC resource invalidations", () => {
  it("coalesces matching resources independently for each pairing", async () => {
    const first = vi.fn();
    const other = vi.fn();
    const unrelated = vi.fn();
    const stops = [
      watch("first", [RpcMethod.INBOX_GET, RpcMethod.PEOPLE_GET], first),
      watch("other", [RpcMethod.INBOX_GET], other),
      watch("first", [RpcMethod.USAGE_GET], unrelated),
    ];
    try {
      changed("first", [RpcMethod.INBOX_GET]);
      changed("other", [RpcMethod.INBOX_GET]);
      changed("first", [RpcMethod.PEOPLE_GET, RpcMethod.INBOX_GET]);
      await Promise.resolve();
      expect(first).toHaveBeenCalledTimes(1);
      expect(other).toHaveBeenCalledTimes(1);
      expect(unrelated).not.toHaveBeenCalled();
      // Registering, dispatching and completing a refresh produce no reads
      // or further invalidations on their own.
      await Promise.resolve();
      expect(first).toHaveBeenCalledTimes(1);
    } finally {
      for (const stop of stops) stop();
    }
  });

  it("resyncs all watched resources once on reconnect, not another pairing", async () => {
    const inbox = vi.fn();
    const usage = vi.fn();
    const other = vi.fn();
    const stops = [
      watch("paired", [RpcMethod.INBOX_GET], inbox),
      watch("paired", [RpcMethod.USAGE_GET], usage),
      watch("other", [RpcMethod.INBOX_GET], other),
    ];
    try {
      changed("paired", []);
      changed("paired", [RpcMethod.INBOX_GET]);
      changed("paired", []);
      await Promise.resolve();
      expect(inbox).toHaveBeenCalledTimes(1);
      expect(usage).toHaveBeenCalledTimes(1);
      expect(other).not.toHaveBeenCalled();
    } finally {
      for (const stop of stops) stop();
    }
  });

  it("discards queued callbacks when unmounted or replaced", async () => {
    const old = vi.fn();
    const next = vi.fn();
    const stop = watch("paired", [RpcMethod.INBOX_GET], old);
    changed("paired", []);
    stop();
    const stopNext = watch("paired", [RpcMethod.INBOX_GET], next);
    try {
      await Promise.resolve();
      expect(old).not.toHaveBeenCalled();
      expect(next).not.toHaveBeenCalled();
      changed("paired", []);
      await Promise.resolve();
      expect(next).toHaveBeenCalledTimes(1);
    } finally {
      stopNext();
    }
  });
});
