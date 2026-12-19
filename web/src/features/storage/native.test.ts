import { invoke } from "@tauri-apps/api/core";
import { IDBFactory } from "fake-indexeddb";
import { webcrypto } from "node:crypto";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { clearKey, loadKey, saveKey } from ".";

vi.mock("@tauri-apps/api/core", () => ({
  isTauri: () => true,
  invoke: vi.fn(),
}));

const KEY = "0123456789abcdef".repeat(4);
const invoked = vi.mocked(invoke);

let opened: number;

beforeEach(() => {
  invoked.mockReset();
  localStorage.clear();
  opened = 0;
  const factory = new IDBFactory();
  vi.stubGlobal("isSecureContext", true);
  vi.stubGlobal("crypto", webcrypto);
  vi.stubGlobal("indexedDB", {
    open(name: string, version?: number) {
      opened += 1;
      return factory.open(name, version);
    },
    deleteDatabase(name: string) {
      opened += 1;
      return factory.deleteDatabase(name);
    },
  });
});

function untouchedWebStorage() {
  expect(localStorage.length).toBe(0);
  expect(opened).toBe(0);
}

describe("native shell", () => {
  it("loads the key from the keychain", async () => {
    invoked.mockResolvedValueOnce(KEY);

    await expect(loadKey()).resolves.toBe(KEY);
    expect(invoked).toHaveBeenCalledExactlyOnceWith("load_key", undefined);
    untouchedWebStorage();
  });

  it("reports an empty keychain as no key", async () => {
    invoked.mockResolvedValueOnce(null);

    await expect(loadKey()).resolves.toBeNull();
  });

  it("saves and clears through the keychain only", async () => {
    invoked.mockResolvedValue(null);

    await saveKey(KEY);
    await clearKey();

    expect(invoked.mock.calls).toEqual([
      ["save_key", { key: KEY }],
      ["clear_key", undefined],
    ]);
    untouchedWebStorage();
  });

  it("ignores web storage even when it holds a key", async () => {
    localStorage.setItem("croffle.device-key", KEY);
    invoked.mockResolvedValueOnce(null);

    await expect(loadKey()).resolves.toBeNull();
    expect(opened).toBe(0);
  });

  it("fails closed when the keychain is unavailable", async () => {
    invoked.mockRejectedValue("keychain_unavailable");

    await expect(loadKey()).rejects.toThrow("system keychain is unavailable");
    const saving = saveKey(KEY);
    await expect(saving).rejects.toThrow("system keychain is unavailable");
    await saving.catch((error: unknown) => {
      expect(String(error)).not.toContain(KEY);
    });
    await expect(clearKey()).rejects.toThrow("system keychain is unavailable");
    untouchedWebStorage();
  });

  it("rejects an unreadable value from the keychain", async () => {
    invoked.mockResolvedValueOnce("tampered");

    await expect(loadKey()).rejects.toThrow("unreadable device key");
    untouchedWebStorage();
  });

  it("never hands a malformed key to the keychain", async () => {
    await expect(saveKey("not-a-key")).rejects.toThrow("not a device key");

    expect(invoked).not.toHaveBeenCalled();
  });
});
