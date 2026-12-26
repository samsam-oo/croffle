import { invoke } from "@tauri-apps/api/core";

import { isDeviceKey } from "./deviceKey";

/**
 * Native shell: its key store through the load_key, save_key, and clear_key
 * commands. That is a private file on macOS and the system's credential store
 * elsewhere. A failure rejects; it never falls back to web storage.
 */
async function call(
  command: "load_key" | "save_key" | "clear_key",
  args?: { key: string },
): Promise<unknown> {
  try {
    return await invoke<unknown>(command, args);
  } catch (cause) {
    throw new Error("The app's key store is unavailable.", { cause });
  }
}

export async function loadNative(): Promise<string | null> {
  const key = await call("load_key");
  if (key === null) return null;
  if (!isDeviceKey(key)) {
    throw new Error("The app's key store returned an unreadable device key.");
  }
  return key;
}

export async function saveNative(key: string): Promise<void> {
  await call("save_key", { key });
}

export async function clearNative(): Promise<void> {
  await call("clear_key");
}
