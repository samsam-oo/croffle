import { webcrypto } from "node:crypto";
import { IDBFactory } from "fake-indexeddb";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { clearKey, loadKey, saveKey } from ".";
import { PLAIN_ENTRY } from "./plain";
import {
  SEALED_ENTRY,
  VAULT_DATABASE,
  VAULT_STORE,
  WRAPPING_ENTRY,
} from "./vault";

const KEY = "0123456789abcdef".repeat(4);
const OTHER = "fedcba9876543210".repeat(4);

function secureBrowser() {
  vi.stubGlobal("isSecureContext", true);
  vi.stubGlobal("crypto", webcrypto);
  vi.stubGlobal("indexedDB", new IDBFactory());
}

function insecureBrowser() {
  vi.stubGlobal("isSecureContext", false);
  vi.stubGlobal("crypto", {
    getRandomValues: webcrypto.getRandomValues.bind(webcrypto),
  });
  vi.stubGlobal("indexedDB", new IDBFactory());
}

/** Raw access to the vault store, as another script on the origin sees it. */
function vault<T>(
  mode: IDBTransactionMode,
  run: (store: IDBObjectStore) => IDBRequest<T>,
): Promise<T> {
  return new Promise((resolve, reject) => {
    const opening = indexedDB.open(VAULT_DATABASE, 1);
    opening.onupgradeneeded = () => {
      opening.result.createObjectStore(VAULT_STORE);
    };
    opening.onerror = () => {
      reject(new Error("open failed"));
    };
    opening.onsuccess = () => {
      const database = opening.result;
      const pending = run(
        database.transaction(VAULT_STORE, mode).objectStore(VAULT_STORE),
      );
      pending.onsuccess = () => {
        database.close();
        resolve(pending.result);
      };
      pending.onerror = () => {
        database.close();
        reject(new Error("request failed"));
      };
    };
  });
}

const entry = (name: string) =>
  vault<unknown>("readonly", (store) => store.get(name));

beforeEach(() => {
  localStorage.clear();
});

describe("secure browser", () => {
  beforeEach(secureBrowser);

  it("starts without a key", async () => {
    await expect(loadKey()).resolves.toBeNull();
  });

  it("keeps the key sealed under a non-extractable key, never in plain form", async () => {
    await saveKey(KEY);

    await expect(loadKey()).resolves.toBe(KEY);
    expect(localStorage.length).toBe(0);

    const wrapping = await entry(WRAPPING_ENTRY);
    expect(wrapping).toBeInstanceOf(CryptoKey);
    const cryptoKey = wrapping as CryptoKey;
    expect(cryptoKey.extractable).toBe(false);
    expect(cryptoKey.algorithm.name).toBe("AES-GCM");
    await expect(
      webcrypto.subtle.exportKey("raw", cryptoKey),
    ).rejects.toThrow();

    const sealed = (await entry(SEALED_ENTRY)) as { data: Uint8Array };
    expect(new TextDecoder().decode(sealed.data)).not.toContain(KEY);
    expect(JSON.stringify(sealed)).not.toContain(KEY);
  });

  it("replaces the key on save", async () => {
    await saveKey(KEY);
    await saveKey(OTHER);

    await expect(loadKey()).resolves.toBe(OTHER);
  });

  it("clears the vault and tolerates clearing twice", async () => {
    await saveKey(KEY);
    await clearKey();
    await clearKey();

    await expect(loadKey()).resolves.toBeNull();
    expect(await entry(WRAPPING_ENTRY)).toBeUndefined();
    expect(await entry(SEALED_ENTRY)).toBeUndefined();
  });

  it("rejects a tampered ciphertext without downgrading", async () => {
    await saveKey(KEY);
    const sealed = (await entry(SEALED_ENTRY)) as {
      iv: Uint8Array;
      data: Uint8Array;
    };
    sealed.data[0] = (sealed.data[0] ?? 0) ^ 1;
    await vault("readwrite", (store) => store.put(sealed, SEALED_ENTRY));

    const failure = loadKey();
    await expect(failure).rejects.toThrow("unreadable");
    await failure.catch((error: unknown) => {
      expect(String(error)).not.toContain(KEY);
    });
    expect(localStorage.length).toBe(0);
  });

  it("rejects a vault missing its wrapping key", async () => {
    await saveKey(KEY);
    await vault("readwrite", (store) => store.delete(WRAPPING_ENTRY));

    await expect(loadKey()).rejects.toThrow("unreadable");
  });

  it("rejects an extractable wrapping key", async () => {
    await saveKey(KEY);
    const extractable = await webcrypto.subtle.generateKey(
      { name: "AES-GCM", length: 256 },
      true,
      ["encrypt", "decrypt"],
    );
    await vault("readwrite", (store) => store.put(extractable, WRAPPING_ENTRY));

    await expect(loadKey()).rejects.toThrow("unreadable");
  });

  it("fails closed when IndexedDB is broken", async () => {
    vi.stubGlobal("indexedDB", {
      open() {
        throw new DOMException("denied", "SecurityError");
      },
    });

    await expect(saveKey(KEY)).rejects.toThrow();
    expect(localStorage.length).toBe(0);
    await expect(loadKey()).rejects.toThrow();
  });

  it("moves a key left in localStorage into the vault", async () => {
    localStorage.setItem(PLAIN_ENTRY, KEY);

    await expect(loadKey()).resolves.toBe(KEY);
    expect(localStorage.length).toBe(0);
    expect(await entry(WRAPPING_ENTRY)).toBeInstanceOf(CryptoKey);
    await expect(loadKey()).resolves.toBe(KEY);
  });

  it("drops a localStorage leftover when the vault holds the key", async () => {
    await saveKey(KEY);
    localStorage.setItem(PLAIN_ENTRY, "leftover");

    await expect(loadKey()).resolves.toBe(KEY);
    expect(localStorage.length).toBe(0);
  });

  it("refuses to store anything but a device key", async () => {
    await expect(saveKey("not-a-key")).rejects.toThrow("not a device key");
    await expect(saveKey(KEY.toUpperCase())).rejects.toThrow();

    await expect(loadKey()).resolves.toBeNull();
  });
});

describe("browser without WebCrypto", () => {
  beforeEach(insecureBrowser);

  it("keeps only the device key in localStorage", async () => {
    await saveKey(KEY);

    expect(localStorage.length).toBe(1);
    expect(localStorage.getItem(PLAIN_ENTRY)).toBe(KEY);
    await expect(loadKey()).resolves.toBe(KEY);
  });

  it("never erases a newer pairing while cleaning up the old vault", async () => {
    await saveKey(KEY);
    const clearing = clearKey();
    localStorage.setItem(PLAIN_ENTRY, OTHER);
    await expect(clearing).rejects.toThrow("pairing changed");
    await expect(loadKey()).resolves.toBe(OTHER);
  });

  it("clears localStorage and the vault", async () => {
    await saveKey(KEY);
    await clearKey();

    expect(localStorage.length).toBe(0);
    await expect(loadKey()).resolves.toBeNull();
  });

  it("rejects a malformed stored key", async () => {
    localStorage.setItem(PLAIN_ENTRY, "tampered");

    await expect(loadKey()).rejects.toThrow("unreadable");
  });

  it("selects the fallback in a secure context lacking WebCrypto", async () => {
    vi.stubGlobal("isSecureContext", true);
    await saveKey(KEY);

    expect(localStorage.getItem(PLAIN_ENTRY)).toBe(KEY);
  });
});

describe("store changes on one origin", () => {
  it("removes a sealed key when the fallback saves", async () => {
    secureBrowser();
    await saveKey(KEY);
    vi.stubGlobal("isSecureContext", false);

    await saveKey(OTHER);

    expect(await entry(WRAPPING_ENTRY)).toBeUndefined();
    expect(await entry(SEALED_ENTRY)).toBeUndefined();
    await expect(loadKey()).resolves.toBe(OTHER);
  });

  it("clears both stores from the fallback", async () => {
    secureBrowser();
    await saveKey(KEY);
    vi.stubGlobal("isSecureContext", false);
    localStorage.setItem(PLAIN_ENTRY, OTHER);

    await clearKey();

    expect(localStorage.length).toBe(0);
    vi.stubGlobal("isSecureContext", true);
    await expect(loadKey()).resolves.toBeNull();
  });
});
