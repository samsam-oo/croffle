import { act, renderHook } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";

import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { changed } from "../connection/changes";
import type { Snapshot } from "./api";
import { usePoll } from "./usePoll";

const METHODS = [RpcMethod.PEOPLE_GET];

afterEach(() => {
  vi.useRealTimers();
});

it("coalesces invalidations received during a read and never periodically polls", async () => {
  vi.useFakeTimers();
  const { promise, resolve: finish } =
    Promise.withResolvers<Snapshot<string>>();
  const read = vi
    .fn<
      (key: string, etag: string | null) => Promise<Snapshot<string> | null>
    >()
    .mockReturnValueOnce(promise)
    .mockResolvedValue({ data: "new messages", etag: '"new"' });
  const { result, unmount } = renderHook(() =>
    usePoll("paired", true, true, read, METHODS),
  );
  await act(async () => {
    changed("other", [RpcMethod.PEOPLE_GET]);
    changed("paired", [RpcMethod.USAGE_GET]);
    await Promise.resolve();
  });
  expect(read).toHaveBeenCalledTimes(1);
  await act(async () => {
    changed("paired", [RpcMethod.PEOPLE_GET]);
    changed("paired", [RpcMethod.PEOPLE_GET]);
    await Promise.resolve();
  });
  expect(read).toHaveBeenCalledTimes(1);
  await act(async () => {
    finish({ data: "old messages", etag: '"old"' });
    await Promise.resolve();
  });
  expect(read).toHaveBeenCalledTimes(2);
  expect(read).toHaveBeenLastCalledWith("paired", '"old"');
  expect(result.current.data).toBe("new messages");
  await act(() => vi.advanceTimersByTimeAsync(60_000));
  expect(read).toHaveBeenCalledTimes(2);
  unmount();
  changed("paired", []);
  await Promise.resolve();
  expect(read).toHaveBeenCalledTimes(2);
});

it("does not let a read started before a confirmed write overwrite its refresh", async () => {
  const { promise, resolve: finish } =
    Promise.withResolvers<Snapshot<string>>();
  const read = vi
    .fn<
      (key: string, etag: string | null) => Promise<Snapshot<string> | null>
    >()
    .mockReturnValueOnce(promise)
    .mockResolvedValue({ data: "confirmed", etag: '"new"' });
  const { result } = renderHook(() =>
    usePoll("paired", true, true, read, METHODS),
  );
  await act(async () => {
    await result.current.refresh();
  });
  await act(async () => {
    finish({ data: "superseded", etag: '"old"' });
    await Promise.resolve();
  });
  expect(result.current.data).toBe("confirmed");
});
