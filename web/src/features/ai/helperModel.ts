/**
 * The engine-wide helper model and its autosave, as an external store for
 * useSyncExternalStore.
 *
 * Every change is written at once. One write is in flight at a time; a
 * change made meanwhile goes out after it, newest only. A failed write keeps
 * its choice here for a retry until another device changes the stored one.
 * A write in flight finishes after the page that started it is gone.
 */
import { getHelperModel, saveHelperModel, type HelperModel } from "./api";
import type { SaveState } from "./botAutosave";
import { errorCode } from "./names";

export interface HelperSnapshot {
  /** The engine's choice, or null until the first load. */
  readonly stored: HelperModel | null;
  /**
   * The newest load that finished: done, or failed (`stored` is then
   * older). "loading" only while there is nothing to show yet, so a refresh
   * changes nothing until its outcome.
   */
  readonly load: "loading" | "loaded" | "failed";
  /** The choice made here that is neither stored nor being written. */
  readonly dirty: HelperModel | null;
  /** The choice being written right now. */
  readonly sending: HelperModel | null;
  readonly state: SaveState;
}

function same(a: HelperModel, b: HelperModel): boolean {
  return a.accountId === b.accountId && a.model === b.model;
}

/** `choice`, or null when it is what `base` already holds. */
function prune(
  choice: HelperModel | null,
  base: HelperModel,
): HelperModel | null {
  return choice === null || same(choice, base) ? null : choice;
}

function message(error: unknown): string {
  switch (errorCode(error)) {
    case "invalid":
      return "Not saved: the engine refused this choice.";
    case "conflict":
      return "Not saved: this account is not signed in. Check it in AI Accounts.";
    case "limited":
      return "Not saved: too many changes. Retry in a moment.";
    default:
      return "Not saved: the engine is unreachable.";
  }
}

export class HelperAutosave {
  readonly #key: string;
  /** Counts loads; only the newest one may apply. */
  #loads = 0;
  #snapshot: HelperSnapshot = {
    stored: null,
    load: "loading",
    dirty: null,
    sending: null,
    state: { kind: "idle" },
  };
  readonly #listeners = new Set<() => void>();

  constructor(key: string) {
    this.#key = key;
  }

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  readonly getSnapshot = (): HelperSnapshot => this.#snapshot;

  /**
   * Starts a load of the stored choice, whose outcome goes to the returned
   * function, so the caller can apply it with what it belongs to; a load
   * started later drops it.
   */
  begin(): (outcome: PromiseSettledResult<HelperModel>) => void {
    this.#loads += 1;
    const mine = this.#loads;
    if (this.#snapshot.stored === null && this.#snapshot.load === "failed") {
      this.#set({ load: "loading" });
    }
    return (outcome) => {
      if (mine !== this.#loads) return;
      if (outcome.status === "fulfilled") this.#sync(outcome.value);
      else this.#set({ load: "failed" });
    };
  }

  /** Applies a choice made on the page and writes it. */
  readonly change = (choice: HelperModel): void => {
    const { stored, sending } = this.#snapshot;
    if (stored === null) return;
    this.#set({ dirty: prune(choice, sending ?? stored) });
    this.#write();
  };

  /** Writes a failed choice again. */
  readonly retry = (): void => {
    this.#write();
  };

  /**
   * Takes a loaded choice. Where another device changed it, its change wins
   * over a failed one kept here, but not over a write in flight.
   */
  #sync(stored: HelperModel): void {
    const { stored: before, dirty, sending, state } = this.#snapshot;
    if (sending !== null || before === null) {
      this.#set({ stored, load: "loaded" });
      return;
    }
    const local = prune(dirty, stored);
    const remote = local !== null && !same(stored, before);
    this.#set({
      stored,
      load: "loaded",
      dirty: remote ? null : local,
      state: remote
        ? { kind: "replaced" }
        : local === null && state.kind === "failed"
          ? { kind: "idle" }
          : state,
    });
  }

  /** Writes the unsaved choice, unless a write in flight goes first. */
  #write(): void {
    const { dirty, sending, state } = this.#snapshot;
    if (sending !== null) return;
    if (dirty === null) {
      // Back to the stored choice: nothing is left to retry.
      if (state.kind === "failed") this.#set({ state: { kind: "idle" } });
      return;
    }
    this.#set({ dirty: null, sending: dirty, state: { kind: "saving" } });
    saveHelperModel(this.#key, dirty).then(
      (stored) => {
        this.#set({
          stored,
          dirty: prune(this.#snapshot.dirty, stored),
          sending: null,
          state: { kind: "saved" },
        });
        this.#write();
        // Drops any load that started before the write and would show the
        // old choice.
        void this.#reload();
      },
      (error: unknown) => {
        const { stored, dirty: newer } = this.#snapshot;
        const base = stored ?? dirty;
        this.#set({
          // The failed choice stays here, under any newer one.
          dirty: prune(newer ?? dirty, base),
          sending: null,
          state: { kind: "failed", message: message(error) },
        });
        if (newer !== null) this.#write();
      },
    );
  }

  async #reload(): Promise<void> {
    const settle = this.begin();
    const [stored] = await Promise.allSettled([getHelperModel(this.#key)]);
    settle(stored);
  }

  #set(next: Partial<HelperSnapshot>): void {
    this.#snapshot = { ...this.#snapshot, ...next };
    for (const listener of this.#listeners) {
      listener();
    }
  }
}
