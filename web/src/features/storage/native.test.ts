import { invoke, isTauri } from "@tauri-apps/api/core";
import { IDBFactory } from "fake-indexeddb";
import { webcrypto } from "node:crypto";
import { beforeEach, describe, expect, it, onTestFinished, vi } from "vitest";

import { clearKey, loadKey, saveKey } from ".";
import { PairingStore } from "./pairing";

vi.mock("@tauri-apps/api/core", () => ({
  isTauri: vi.fn(() => true),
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
  it("lets a quick window read the pairing but never change or clear it", async () => {
    document.documentElement.dataset["croffleQuickWindow"] = "true";
    onTestFinished(() => {
      delete document.documentElement.dataset["croffleQuickWindow"];
    });
    invoked.mockResolvedValue(KEY);
    await expect(loadKey()).resolves.toBe(KEY);
    await expect(saveKey(KEY)).rejects.toThrow("main app");
    await expect(clearKey()).rejects.toThrow("main app");
    const write = vi.fn(() => Promise.resolve());
    await expect(new PairingStore().change(KEY, write)).resolves.toBe(false);
    expect(write).not.toHaveBeenCalled();
    expect(invoked.mock.calls).toEqual([["load_key", undefined]]);
    untouchedWebStorage();
  });

  it("loads the key from the app's key store", async () => {
    invoked.mockResolvedValueOnce(KEY);

    await expect(loadKey()).resolves.toBe(KEY);
    expect(invoked).toHaveBeenCalledExactlyOnceWith("load_key", undefined);
    untouchedWebStorage();
  });

  it("reports an empty key store as no key", async () => {
    invoked.mockResolvedValueOnce(null);

    await expect(loadKey()).resolves.toBeNull();
  });

  it("saves and clears through the app's key store only", async () => {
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

  it("fails closed when the app's key store is unavailable", async () => {
    invoked.mockRejectedValue("unavailable");

    await expect(loadKey()).rejects.toThrow("key store is unavailable");
    const saving = saveKey(KEY);
    await expect(saving).rejects.toThrow("key store is unavailable");
    await saving.catch((error: unknown) => {
      expect(String(error)).not.toContain(KEY);
    });
    await expect(clearKey()).rejects.toThrow("key store is unavailable");
    untouchedWebStorage();
  });

  it("never falls back to web storage while the Android bridge is unavailable", async () => {
    document.documentElement.dataset["croffleAndroid"] = "true";
    onTestFinished(() => {
      document.documentElement.removeAttribute("data-croffle-android");
    });
    vi.mocked(isTauri).mockReturnValueOnce(false);
    invoked.mockRejectedValueOnce("unavailable");
    await expect(saveKey(KEY)).rejects.toThrow("key store is unavailable");
    untouchedWebStorage();
  });

  it("rejects an unreadable value from the app's key store", async () => {
    invoked.mockResolvedValueOnce("tampered");

    await expect(loadKey()).rejects.toThrow("unreadable device key");
    untouchedWebStorage();
  });

  it("never hands a malformed key to the app", async () => {
    await expect(saveKey("not-a-key")).rejects.toThrow("not a device key");

    expect(invoked).not.toHaveBeenCalled();
  });
});
