import { isTauri } from "@tauri-apps/api/core";

import { inAndroidApp } from "../../android";
import { isQuickChatWindow } from "../quickChat/window";
import { isDeviceKey } from "./deviceKey";
import { clearNative, loadNative, saveNative } from "./native";
import { clearPlain, loadPlain, PLAIN_ENTRY, savePlain } from "./plain";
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
  // The secondary only reads the app's current key; never migrate web data.
  if (isQuickChatWindow()) return loadNative();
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

/**
 * Web Locks are unavailable on an HTTP LAN. Check after the async vault
 * cleanup too, immediately before touching the shared localStorage entry.
 */
async function changePlain(key: string | null): Promise<void> {
  if ("indexedDB" in globalThis) {
    const before = localStorage.getItem(PLAIN_ENTRY);
    await clearSealed();
    if (localStorage.getItem(PLAIN_ENTRY) !== before) {
      throw new Error("The saved pairing changed.");
    }
  }
  if (key === null) clearPlain();
  else savePlain(key);
}

export async function saveKey(key: string): Promise<void> {
  if (isQuickChatWindow()) throw new Error("Pair this device in the main app.");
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
      return changePlain(key);
  }
}

export async function clearKey(): Promise<void> {
  if (isQuickChatWindow()) throw new Error("Manage pairing in the main app.");
  switch (store()) {
    case "native":
      return clearNative();
    case "sealed":
      await clearSealed();
      clearPlain();
      return;
    case "plain":
      return changePlain(null);
  }
}
