import { isDeviceKey } from "./deviceKey";

/**
 * Fallback for pages without WebCrypto or IndexedDB, such as plain HTTP on
 * a LAN address: the bare device key, and nothing else, in localStorage.
 */
export const PLAIN_ENTRY = "croffle.device-key";

export function loadPlain(): string | null {
  const key = localStorage.getItem(PLAIN_ENTRY);
  if (key === null) return null;
  if (!isDeviceKey(key)) throw new Error("The saved device key is unreadable.");
  return key;
}

export function savePlain(key: string): void {
  localStorage.setItem(PLAIN_ENTRY, key);
}

export function clearPlain(): void {
  localStorage.removeItem(PLAIN_ENTRY);
}
