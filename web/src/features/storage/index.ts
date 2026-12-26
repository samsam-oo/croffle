import { isTauri } from "@tauri-apps/api/core";

import { inAndroidApp } from "../../android";
import { isDeviceKey } from "./deviceKey";
import { clearNative, loadNative, saveNative } from "./native";
import { clearPlain, loadPlain, savePlain } from "./plain";
import { clearSealed, loadSealed, saveSealed } from "./vault";

/**
 * Persistence of this device's key across restarts (ADR 0007 owner
 * clarification). This module stores only the device key, never chat or
 * metadata. The local display preferences are kept separately, outside this
 * module (../../preferences.ts, proposed ADR 0033).
 *
 * - Native shell: the shell's own key store only (native.ts).
 * - Browser with WebCrypto and IndexedDB (secure contexts, including
 *   loopback): ciphertext under a non-extractable AES-GCM key.
 * - Other browsers, such as plain HTTP on a LAN address: localStorage.
 *
 * The choice follows what the platform offers. A store that exists but
 * fails, or holds an unreadable key, rejects instead of downgrading.
 */
type Store = "native" | "sealed" | "plain";

function store(): Store {
  if (isTauri() || inAndroidApp()) return "native";
  const sealable =
    globalThis.isSecureContext &&
    "subtle" in globalThis.crypto &&
    "indexedDB" in globalThis;
  return sealable ? "sealed" : "plain";
}

export async function loadKey(): Promise<string | null> {
  switch (store()) {
    case "native":
      return loadNative();
    case "plain":
      return loadPlain();
    case "sealed": {
      const sealed = await loadSealed();
      if (sealed !== null) {
        clearPlain();
        return sealed;
      }
      // A key saved while this origin lacked WebCrypto moves into the vault.
      const leftover = loadPlain();
      if (leftover !== null) {
        await saveSealed(leftover);
        clearPlain();
      }
      return leftover;
    }
  }
}

export async function saveKey(key: string): Promise<void> {
  if (!isDeviceKey(key)) throw new Error("This is not a device key.");
  switch (store()) {
    case "native":
      await saveNative(key);
      return;
    case "sealed":
      await saveSealed(key);
      clearPlain();
      return;
    case "plain":
      if ("indexedDB" in globalThis) await clearSealed();
      savePlain(key);
      return;
  }
}

export async function clearKey(): Promise<void> {
  if (store() === "native") {
    await clearNative();
    return;
  }
  if ("indexedDB" in globalThis) await clearSealed();
  clearPlain();
}
