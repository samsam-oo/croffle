/**
 * Autosave of the channel connections, on the Channels page and in each bot's
 * channel permissions.
 *
 * Every request goes out one at a time, in order, so an answer is never older
 * than the state it replaces. Changes made while a write runs go out as one
 * write of the newest config. A change the engine refused stays here, shown
 * with its problem, until it is corrected, sent again, or undone. A change
 * made on another device wins over one that did not reach the engine.
 */
import * as api from "./channels";

/** A config changed here that the engine has not confirmed. */
export interface Draft {
  readonly config: api.ChannelConfig;
  /** The stored revision the change was made on. */
  readonly revision: number;
  /** Why it was not saved; null while it is on its way. */
  readonly failure: string | null;
}

export interface Snapshot {
  /** The last loaded state; null until the first load. */
  readonly channels: api.Channels | null;
  readonly loadFailed: boolean;
  /** By connection ID. */
  readonly drafts: ReadonlyMap<string, Draft>;
  /** The connections whose unsaved change another device's replaced. */
  readonly replaced: ReadonlySet<string>;
}

export function errorCode(error: unknown): string {
  return error instanceof api.RequestError ? error.code : "";
}

function failureText(error: unknown): string {
  switch (errorCode(error)) {
    case "invalid":
      return "Not saved: the engine refused this change. Correct it or undo it.";
    case "limited":
      return "Not saved: too many changes. Try again in a moment.";
    case "unauthorized":
    case "forbidden":
      return "Not saved: this device can no longer change channels.";
    default:
      return "Not saved: the engine is unreachable.";
  }
}

/** Shown when a conflict was found but not what the engine now holds. */
const OUTDATED =
  "Not saved: the channels changed on another device, and the newest settings could not be loaded.";

/**
 * The channel connections of one engine, as an external store for
 * useSyncExternalStore. It outlives the page: changes already made still go
 * out after the page is gone.
 */
export class ChannelStore {
  readonly #key: string;
  #snapshot: Snapshot = {
    channels: null,
    loadFailed: false,
    drafts: new Map(),
    replaced: new Set(),
  };
  readonly #listeners = new Set<() => void>();
  /** Settles once every request asked for so far has. */
  #tail: Promise<unknown> = Promise.resolve();
  /** A load waits for its turn. */
  #waiting = false;
  /**
   * The connections a write of which conflicted since the last loaded state:
   * no change made on that state is sent again.
   */
  readonly #outdated = new Set<string>();

  constructor(key: string) {
    this.#key = key;
  }

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  readonly getSnapshot = (): Snapshot => this.#snapshot;

  /** Reads the connections again, after the requests before it. */
  load(): void {
    if (this.#waiting) return;
    this.#waiting = true;
    void this.#enqueue(async () => {
      this.#waiting = false;
      try {
        this.#take(await api.getChannels(this.#key));
      } catch {
        this.#set({ loadFailed: true });
      }
    });
  }

  /** Shows a changed config at once and writes it. */
  edit(connectionId: string, config: api.ChannelConfig): void {
    const revision =
      this.#snapshot.drafts.get(connectionId)?.revision ??
      this.#find(connectionId)?.revision;
    if (revision === undefined) return;
    this.#draft(connectionId, { config, revision, failure: null });
    void this.#enqueue(() => this.#flush(connectionId));
  }

  /** Writes a change that was not saved again. */
  retry(connectionId: string): void {
    const draft = this.#snapshot.drafts.get(connectionId);
    if (draft !== undefined) this.edit(connectionId, draft.config);
  }

  /** Drops a change that was not saved. */
  undo(connectionId: string): void {
    this.#draft(connectionId, null);
  }

  /** Adds a connection; answers its ID, or null when it is already gone. */
  add(config: api.ChannelConfig, secrets: api.Secrets): Promise<string | null> {
    return this.#enqueue(async () => {
      const known = new Set(
        this.#snapshot.channels?.connections.map((entry) => entry.id),
      );
      const next = await api.addChannel(this.#key, config, secrets);
      this.#take(next);
      return (
        next.connections.find(
          (entry) => !known.has(entry.id) && entry.config.name === config.name,
        )?.id ?? null
      );
    });
  }

  /** Replaces a connection's credentials; its stored config stays. */
  replaceSecrets(connectionId: string, secrets: api.Secrets): Promise<void> {
    return this.#enqueue(async () => {
      const stored = this.#stored(connectionId);
      const next = await api.saveChannel(
        this.#key,
        connectionId,
        stored.revision,
        stored.config,
        secrets,
      );
      this.#rebase(connectionId, next);
      this.#take(next);
    });
  }

  remove(connectionId: string): Promise<void> {
    return this.#enqueue(async () => {
      const { revision } = this.#stored(connectionId);
      this.#take(await api.removeChannel(this.#key, connectionId, revision));
    });
  }

  /** What the saved rules do with a made-up message. */
  async test(
    connectionId: string,
    message: api.Incoming,
  ): Promise<api.Decision> {
    const { revision } = this.#stored(connectionId);
    return api.testChannel(this.#key, connectionId, revision, message);
  }

  #enqueue<T>(task: () => Promise<T>): Promise<T> {
    const run = this.#tail.then(task);
    this.#tail = run.catch(() => undefined);
    return run;
  }

  /** Writes the newest change of a connection, if one still waits. */
  async #flush(connectionId: string): Promise<void> {
    const draft = this.#snapshot.drafts.get(connectionId);
    if (draft?.failure !== null) return;
    if (this.#outdated.has(connectionId)) {
      await this.#resolve(connectionId);
      return;
    }
    try {
      const next = await api.saveChannel(
        this.#key,
        connectionId,
        draft.revision,
        draft.config,
        null,
      );
      if (this.#snapshot.drafts.get(connectionId) === draft) {
        this.#draft(connectionId, null, false);
      } else {
        this.#rebase(connectionId, next);
      }
      this.#take(next);
    } catch (error) {
      if (errorCode(error) === "conflict") {
        this.#outdated.add(connectionId);
        await this.#resolve(connectionId);
      } else if (this.#snapshot.drafts.get(connectionId) === draft) {
        this.#draft(connectionId, { ...draft, failure: failureText(error) });
      }
    }
  }

  /**
   * Loads what won over a conflicted change, which stays shown until then.
   * Later changes here were made on top of it: all are dropped with it.
   */
  async #resolve(connectionId: string): Promise<void> {
    try {
      this.#take(await api.getChannels(this.#key));
    } catch {
      const draft = this.#snapshot.drafts.get(connectionId);
      if (draft !== undefined) {
        this.#draft(connectionId, { ...draft, failure: OUTDATED }, false);
      }
      this.#set({ loadFailed: true });
    }
  }

  /** Puts a change made meanwhile on top of what this device just saved. */
  #rebase(connectionId: string, next: api.Channels): void {
    const draft = this.#snapshot.drafts.get(connectionId);
    const saved = next.connections.find((entry) => entry.id === connectionId);
    if (draft !== undefined && saved !== undefined) {
      this.#draft(connectionId, { ...draft, revision: saved.revision }, false);
    }
  }

  /**
   * Shows a loaded state, at once with what it does to the changes here:
   * those that conflicted or were made on another revision are dropped.
   */
  #take(channels: api.Channels): void {
    this.#snapshot = { ...this.#snapshot, channels, loadFailed: false };
    const dropped: string[] = [];
    for (const [connectionId, draft] of this.#snapshot.drafts) {
      const stored = this.#find(connectionId);
      if (stored === undefined) {
        this.#draft(connectionId, null, false);
      } else if (
        stored.revision !== draft.revision ||
        this.#outdated.has(connectionId)
      ) {
        this.#draft(connectionId, null, false);
        dropped.push(connectionId);
      }
    }
    this.#outdated.clear();
    this.#set(
      dropped.length === 0
        ? {}
        : { replaced: new Set([...this.#snapshot.replaced, ...dropped]) },
    );
  }

  #draft(connectionId: string, draft: Draft | null, emit = true): void {
    const drafts = new Map(this.#snapshot.drafts);
    const replaced = new Set(this.#snapshot.replaced);
    if (draft === null) drafts.delete(connectionId);
    else drafts.set(connectionId, draft);
    replaced.delete(connectionId);
    this.#snapshot = { ...this.#snapshot, drafts, replaced };
    if (emit) this.#set({});
  }

  #find(connectionId: string): api.Connection | undefined {
    return this.#snapshot.channels?.connections.find(
      (entry) => entry.id === connectionId,
    );
  }

  /** The stored connection, or a refusal as the engine would answer it. */
  #stored(connectionId: string): api.Connection {
    const stored = this.#find(connectionId);
    if (stored === undefined) throw new api.RequestError(0, "conflict");
    return stored;
  }

  #set(change: Partial<Snapshot>): void {
    this.#snapshot = { ...this.#snapshot, ...change };
    for (const listener of this.#listeners) listener();
  }
}
