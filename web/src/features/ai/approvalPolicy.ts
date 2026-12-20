/**
 * Per-bot approval policies: which kinds of action a bot runs at once
 * (`auto`) and which wait for an approval in the chat (`manual`). A bot
 * without a stored policy follows the engine's `CROFFLE_APPROVAL_MODE`; the
 * engine reports every bot's effective policy, and a stored one applies
 * from the bot's next action. Same request rules as the rest of the app
 * (connection/http.ts).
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

const ROUTE = "/api/ai/approvals";

export type ApprovalMode = "auto" | "manual";

/** The kinds of action a policy covers, in the order the page lists them. */
export const APPROVAL_KINDS = [
  "commands",
  "computer",
  "channels",
  "soul",
  "skills",
  "schedules",
  "bots",
] as const;

export type ApprovalKind = (typeof APPROVAL_KINDS)[number];

/** Every kind's mode; the engine requires all of them in every write. */
export type ApprovalPolicy = Readonly<Record<ApprovalKind, ApprovalMode>>;

/** One bot's effective policy, stored or the engine's fallback. */
export interface BotApprovals {
  readonly botId: number;
  readonly approvals: ApprovalPolicy;
}

function mode(value: Json | undefined): ApprovalMode {
  if (value !== "auto" && value !== "manual") {
    throw invalid();
  }
  return value;
}

/** A policy naming exactly the known kinds, each `auto` or `manual`. */
function policy(value: Json | undefined): ApprovalPolicy {
  const fields = record(value ?? null);
  if (Object.keys(fields).length !== APPROVAL_KINDS.length) {
    throw invalid();
  }
  return {
    commands: mode(fields["commands"]),
    computer: mode(fields["computer"]),
    channels: mode(fields["channels"]),
    soul: mode(fields["soul"]),
    skills: mode(fields["skills"]),
    schedules: mode(fields["schedules"]),
    bots: mode(fields["bots"]),
  };
}

/**
 * `GET /api/ai/approvals`: every bot's effective policy, in ID order. A
 * reply out of order, naming a bot twice, or with a policy that misses or
 * adds a kind is refused.
 */
export async function getApprovals(key: string): Promise<BotApprovals[]> {
  const fields = record(await request("GET", ROUTE, key));
  let last = 0;
  return list(fields["bots"] ?? null).map((item) => {
    const entry = record(item);
    const botId = id(entry["bot_id"]);
    if (botId <= last) {
      throw invalid();
    }
    last = botId;
    return { botId, approvals: policy(entry["approvals"]) };
  });
}

/**
 * `POST /api/ai/approvals`: stores the bot's whole policy. Any reply but
 * exactly `{"ok":true}` is refused.
 */
export async function saveApprovals(
  key: string,
  botId: number,
  approvals: ApprovalPolicy,
): Promise<void> {
  const fields = record(
    await request("POST", ROUTE, key, {
      bot_id: botId,
      approvals,
    }),
  );
  if (fields["ok"] !== true || Object.keys(fields).length !== 1) {
    throw invalid();
  }
}

/** One mode for every kind. */
export function uniform(value: ApprovalMode): ApprovalPolicy {
  return {
    commands: value,
    computer: value,
    channels: value,
    soul: value,
    skills: value,
    schedules: value,
    bots: value,
  };
}

/** The mode every kind shares, or null when they differ. */
export function sharedMode(approvals: ApprovalPolicy): ApprovalMode | null {
  const first = approvals[APPROVAL_KINDS[0]];
  return APPROVAL_KINDS.every((kind) => approvals[kind] === first)
    ? first
    : null;
}

/** "Auto" or "Manual" when every kind agrees, otherwise "Custom". */
export function policySummary(
  approvals: ApprovalPolicy,
): "Auto" | "Manual" | "Custom" {
  switch (sharedMode(approvals)) {
    case "auto":
      return "Auto";
    case "manual":
      return "Manual";
    default:
      return "Custom";
  }
}

function samePolicy(a: ApprovalPolicy, b: ApprovalPolicy): boolean {
  return APPROVAL_KINDS.every((kind) => a[kind] === b[kind]);
}

/** `approvals`, or null when it is what `base` already holds. */
function prune(
  approvals: ApprovalPolicy | null,
  base: ApprovalPolicy,
): ApprovalPolicy | null {
  return approvals === null || samePolicy(approvals, base) ? null : approvals;
}

export type SaveState =
  | { readonly kind: "idle" }
  | { readonly kind: "saving" }
  | { readonly kind: "saved" }
  /** Another device's change replaced unsaved local work. */
  | { readonly kind: "replaced" }
  | { readonly kind: "failed"; readonly message: string };

export interface ApprovalEdit {
  /** The policy changed here that the engine has not confirmed, or null. */
  readonly dirty: ApprovalPolicy | null;
  /** The policy being written right now. */
  readonly sending: ApprovalPolicy | null;
  readonly state: SaveState;
}

export interface ApprovalsSnapshot {
  /** The engine's policies by bot, or null until the first load. */
  readonly stored: ReadonlyMap<number, ApprovalPolicy> | null;
  /** The newest load: running, done, or failed (`stored` is then older). */
  readonly load: "loading" | "loaded" | "failed";
  readonly edits: ReadonlyMap<number, ApprovalEdit>;
}

const IDLE: ApprovalEdit = {
  dirty: null,
  sending: null,
  state: { kind: "idle" },
};

/** What the page shows for a bot, or null while it is not known. */
export function shownPolicy(
  snapshot: ApprovalsSnapshot,
  botId: number,
): ApprovalPolicy | null {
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
 * The loaded policies and their autosave for one engine, as an external
 * store for useSyncExternalStore. Writes in flight finish after the page
 * that started them is gone.
 */
export class ApprovalAutosave {
  readonly #key: string;
  /** Counts loads; only the newest one may apply. */
  #loads = 0;
  /** Bots with a change made while their write was in flight. */
  readonly #queued = new Set<number>();
  #snapshot: ApprovalsSnapshot = {
    stored: null,
    load: "loading",
    edits: new Map(),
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

  readonly getSnapshot = (): ApprovalsSnapshot => this.#snapshot;

  /** Loads every bot's policy; a load started earlier is dropped. */
  readonly load = (): void => {
    this.#loads += 1;
    const mine = this.#loads;
    if (this.#snapshot.load !== "loading") {
      this.#snapshot = { ...this.#snapshot, load: "loading" };
      this.#emit();
    }
    getApprovals(this.#key).then(
      (bots) => {
        if (mine === this.#loads) {
          this.#sync(bots);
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
   * Takes a loaded list. Where another device changed the policy of a bot
   * that only has unsaved local work (not a write in flight), its change
   * wins; a bot that is gone drops its local work.
   */
  #sync(bots: readonly BotApprovals[]): void {
    const previous = this.#snapshot.stored;
    const stored = new Map(bots.map((bot) => [bot.botId, bot.approvals]));
    const edits = new Map<number, ApprovalEdit>();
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
  readonly change = (botId: number, approvals: ApprovalPolicy): void => {
    const stored = this.#snapshot.stored?.get(botId);
    if (stored === undefined) {
      return;
    }
    const edit = this.#edit(botId);
    this.#setEdit(botId, {
      ...edit,
      dirty: prune(approvals, edit.sending ?? stored),
    });
    this.#schedule(botId);
  };

  /** Writes a failed change again. */
  readonly retry = (botId: number): void => {
    this.#schedule(botId);
  };

  #edit(botId: number): ApprovalEdit {
    return this.#snapshot.edits.get(botId) ?? IDLE;
  }

  #setEdit(botId: number, edit: ApprovalEdit): void {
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
    const approvals = edit.dirty;
    if (approvals === null) {
      if (edit.state.kind === "failed") {
        this.#setEdit(botId, { ...edit, state: { kind: "idle" } });
      }
      this.#emit();
      return;
    }
    this.#setEdit(botId, {
      dirty: null,
      sending: approvals,
      state: { kind: "saving" },
    });
    this.#emit();
    saveApprovals(this.#key, botId, approvals).then(
      () => {
        const stored = new Map(this.#snapshot.stored);
        stored.set(botId, approvals);
        this.#snapshot = { ...this.#snapshot, stored };
        const now = this.#edit(botId);
        this.#setEdit(botId, {
          dirty: prune(now.dirty, approvals),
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
        const base = this.#snapshot.stored?.get(botId) ?? approvals;
        this.#setEdit(botId, {
          // The failed policy stays local, under any newer change.
          dirty: prune(now.dirty ?? approvals, base),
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
