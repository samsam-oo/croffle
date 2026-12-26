import { isTauri } from "@tauri-apps/api/core";

import { inAndroidApp } from "../../android";
import { loadKey } from "./index";
import { PLAIN_ENTRY } from "./plain";

const CHANNEL = "croffle-pairing";

/**
 * Browser tabs share one credential. Announce only that it changed, never
 * send it (or any identifier) to another tab. A suspended page can miss a
 * broadcast, so check the store again when it comes back.
 */
export class PairingStore {
  readonly #native = isTauri() || inAndroidApp();
  #channel: BroadcastChannel | null = null;

  watch(check: () => void): () => void {
    if (this.#native) return () => undefined;
    const changed = ({ key }: StorageEvent) => {
      if (key === PLAIN_ENTRY || key === null) check();
    };
    const shown = () => {
      if (document.visibilityState === "visible") check();
    };
    const restored = ({ persisted }: PageTransitionEvent) => {
      if (persisted) check();
    };
    // Plain HTTP already gets the storage event for every key write.
    if (globalThis.isSecureContext && typeof BroadcastChannel !== "undefined") {
      this.#channel = new BroadcastChannel(CHANNEL);
      this.#channel.onmessage = check;
    }
    window.addEventListener("storage", changed);
    window.addEventListener("pageshow", restored);
    document.addEventListener("visibilitychange", shown);
    return () => {
      this.#channel?.close();
      this.#channel = null;
      window.removeEventListener("storage", changed);
      window.removeEventListener("pageshow", restored);
      document.removeEventListener("visibilitychange", shown);
    };
  }

  /** The native app has a single window and no shared browser storage. */
  async current(expected: string): Promise<boolean> {
    return this.#native || ((await loadKey()) ?? "") === expected;
  }

  /**
   * Consent to replace one pairing is not consent to replace another. Check
   * again at commit (also for a late 401 clearing a key), serializing the
   * read and write across tabs where the browser provides Web Locks.
   */
  change(expected: string, write: () => Promise<void>): Promise<boolean> {
    const commit = async () => {
      if (!this.#native && !(await this.current(expected))) return false;
      await write();
      this.#channel?.postMessage(null);
      return true;
    };
    return !this.#native && "locks" in navigator
      ? navigator.locks.request(CHANNEL, commit)
      : commit();
  }
}
