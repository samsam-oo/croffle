/**
 * What a user sets per bot as one flat object or one word, such as its
 * approvals: read for every bot at once and written whole for one. Same
 * request rules as the rest of the app (connection/http.ts).
 *
 * The autosave writes every change at once. Per bot one write is in flight
 * at a time; changes made meanwhile queue behind it and go out as one write
 * of the newest policy, so writes never land out of order. A policy changed
 * here stays over the loaded one until the engine confirms it, so a reload
 * that crosses a write never shows an old policy, and only the newest load
 * is applied. Another device's change wins over local work that is not on
 * its way to the engine (a failed write's policy).
 */
import {
  id,
  invalid,
  list,
  record,
  request,
  type Json,
} from "../connection/http";
import { errorCode } from "./names";

/**
 * One word, or a flat object of plain values with the same fields for every
 * bot.
 */
export type Policy =
  string | Readonly<Record<string, string | number | boolean>>;

/** Where one kind of policy is read and written. */
export interface PolicyRoute<T extends Policy> {
  readonly path: string;
  /** The field that holds the policy, beside `bot_id`. */
  readonly field: string;
  /** Checks a policy the engine sent; throws for any other value. */
  readonly parse: (value: Json) => T;
}

/**
 * `GET`: every bot's effective policy, by bot. A reply out of ID order, or
 * naming a bot twice, is refused.
 */
export async function loadPolicies<T extends Policy>(
  key: string,
  { path, field, parse }: PolicyRoute<T>,
): Promise<ReadonlyMap<number, T>> {
  const fields = record(await request("GET", path, key));
  const found = new Map<number, T>();
  let last = 0;
  for (const item of list(fields["bots"] ?? null)) {
    const entry = record(item);
    const botId = id(entry["bot_id"]);
    if (botId <= last) {
      throw invalid();
    }
    last = botId;
    found.set(botId, parse(entry[field] ?? null));
  }
  return found;
}

/** Refuses any reply to a write but exactly `{"ok":true}`. */
export function expectOk(reply: Json): void {
  const fields = record(reply);
  if (fields["ok"] !== true || Object.keys(fields).length !== 1) {
    throw invalid();
  }
}

/** `POST`: stores the bot's whole policy. */
export async function savePolicy<T extends Policy>(
  key: string,
  { path, field }: PolicyRoute<T>,
  botId: number,
  policy: T,
): Promise<void> {
  expectOk(
    await request("POST", path, key, { bot_id: botId, [field]: policy }),
  );
}

function samePolicy(a: Policy, b: Policy): boolean {
  if (typeof a === "string" || typeof b === "string") {
    return a === b;
  }
  return Object.keys(a).every((name) => a[name] === b[name]);
}

/** `policy`, or null when it is what `base` already holds. */
function prune<T extends Policy>(policy: T | null, base: T): T | null {
  return policy === null || samePolicy(policy, base) ? null : policy;
}

export type SaveState =
  | { readonly kind: "idle" }
  | { readonly kind: "saving" }
  | { readonly kind: "saved" }
  /** Another device's change replaced unsaved local work. */
  | { readonly kind: "replaced" }
  | { readonly kind: "failed"; readonly message: string };

export interface PolicyEdit<T extends Policy> {
  /** The policy changed here that the engine has not confirmed, or null. */
  readonly dirty: T | null;
  /** The policy being written right now. */
  readonly sending: T | null;
  readonly state: SaveState;
}

export interface PolicySnapshot<T extends Policy> {
  /** The engine's policies by bot, or null until the first load. */
  readonly stored: ReadonlyMap<number, T> | null;
  /**
   * The newest load that finished: done, or failed (`stored` is then
   * older). "loading" only while there is nothing to show yet, so a refresh
   * changes nothing until its outcome.
   */
  readonly load: "loading" | "loaded" | "failed";
  readonly edits: ReadonlyMap<number, PolicyEdit<T>>;
}

const IDLE = {
  dirty: null,
  sending: null,
  state: { kind: "idle" },
} as const;

/** What the page shows for a bot, or null while it is not known. */
export function shownPolicy<T extends Policy>(
  snapshot: PolicySnapshot<T>,
  botId: number,
): T | null {
  const edit = snapshot.edits.get(botId);
  return edit?.dirty ?? edit?.sending ?? snapshot.stored?.get(botId) ?? null;
}

function message(error: unknown): string {
  switch (errorCode(error)) {
    case "invalid":
      return "Not saved: the engine refused this choice.";
    case "limited":
      return "Not saved: too many changes. Retry in a moment.";
    default:
      return "Not saved: the engine is unreachable.";
  }
}

/**
 * The loaded policies of one route and their autosave for one engine, as an
 * external store for useSyncExternalStore. Writes in flight finish after the
 * page that started them is gone.
 */
export class PolicyAutosave<T extends Policy> {
  readonly #key: string;
  readonly #route: PolicyRoute<T>;
  /** Counts loads; only the newest one may apply. */
  #loads = 0;
  /** Bots with a change made while their write was in flight. */
  readonly #queued = new Set<number>();
  #snapshot: PolicySnapshot<T> = {
    stored: null,
    load: "loading",
    edits: new Map(),
  };
  readonly #listeners = new Set<() => void>();

  constructor(key: string, route: PolicyRoute<T>) {
    this.#key = key;
    this.#route = route;
  }

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  readonly getSnapshot = (): PolicySnapshot<T> => this.#snapshot;

  /** Loads every bot's policy; a load started earlier is dropped. */
  readonly load = (): void => {
    this.#loads += 1;
    const mine = this.#loads;
    if (this.#snapshot.stored === null && this.#snapshot.load === "failed") {
      this.#snapshot = { ...this.#snapshot, load: "loading" };
      this.#emit();
    }
    loadPolicies(this.#key, this.#route).then(
      (stored) => {
        if (mine === this.#loads) {
          this.#sync(stored);
        }
      },
      () => {
        if (mine === this.#loads) {
          this.#snapshot = { ...this.#snapshot, load: "failed" };
          this.#emit();
        }
      },
    );
  };

  /**
   * Takes the loaded policies. Where another device changed the policy of a
   * bot that only has unsaved local work (not a write in flight), its change
   * wins; a bot that is gone drops its local work.
   */
  #sync(stored: ReadonlyMap<number, T>): void {
    const previous = this.#snapshot.stored;
    const edits = new Map<number, PolicyEdit<T>>();
    for (const [botId, edit] of this.#snapshot.edits) {
      const now = stored.get(botId);
      const before = previous?.get(botId);
      if (now === undefined) {
        continue;
      }
      if (edit.sending !== null || before === undefined) {
        edits.set(botId, edit);
        continue;
      }
      const remote = !samePolicy(now, before);
      const local = prune(edit.dirty, now);
      edits.set(botId, {
        dirty: remote ? null : local,
        sending: null,
        state:
          remote && local !== null
            ? { kind: "replaced" }
            : local === null && edit.state.kind === "failed"
              ? { kind: "idle" }
              : edit.state,
      });
    }
    this.#snapshot = { stored, load: "loaded", edits };
    this.#emit();
  }

  /** Applies a policy chosen on the page and writes it. */
  readonly change = (botId: number, policy: T): void => {
    const stored = this.#snapshot.stored?.get(botId);
    if (stored === undefined) {
      return;
    }
    const edit = this.#edit(botId);
    this.#setEdit(botId, {
      ...edit,
      dirty: prune(policy, edit.sending ?? stored),
    });
    this.#schedule(botId);
  };

  /** Writes a failed change again. */
  readonly retry = (botId: number): void => {
    this.#schedule(botId);
  };

  #edit(botId: number): PolicyEdit<T> {
    return this.#snapshot.edits.get(botId) ?? IDLE;
  }

  #setEdit(botId: number, edit: PolicyEdit<T>): void {
    const edits = new Map(this.#snapshot.edits);
    edits.set(botId, edit);
    this.#snapshot = { ...this.#snapshot, edits };
  }

  #schedule(botId: number): void {
    const edit = this.#edit(botId);
    if (edit.sending !== null) {
      this.#queued.add(botId);
      this.#emit();
      return;
    }
    const policy = edit.dirty;
    if (policy === null) {
      if (edit.state.kind === "failed") {
        this.#setEdit(botId, { ...edit, state: { kind: "idle" } });
      }
      this.#emit();
      return;
    }
    this.#setEdit(botId, {
      dirty: null,
      sending: policy,
      state: { kind: "saving" },
    });
    this.#emit();
    savePolicy(this.#key, this.#route, botId, policy).then(
      () => {
        const stored = new Map(this.#snapshot.stored);
        stored.set(botId, policy);
        this.#snapshot = { ...this.#snapshot, stored };
        const now = this.#edit(botId);
        this.#setEdit(botId, {
          dirty: prune(now.dirty, policy),
          sending: null,
          state: { kind: "saved" },
        });
        this.#queued.delete(botId);
        this.#schedule(botId);
        // Drops any load that started before the write and would show
        // the old policy.
        this.load();
      },
      (error: unknown) => {
        const now = this.#edit(botId);
        const base = this.#snapshot.stored?.get(botId) ?? policy;
        this.#setEdit(botId, {
          // The failed policy stays local, under any newer change.
          dirty: prune(now.dirty ?? policy, base),
          sending: null,
          state: { kind: "failed", message: message(error) },
        });
        if (this.#queued.delete(botId)) {
          this.#schedule(botId);
        } else {
          this.#emit();
        }
      },
    );
  }

  #emit(): void {
    for (const listener of this.#listeners) {
      listener();
    }
  }
}
