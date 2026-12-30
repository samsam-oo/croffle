/**
 * Autosave of the per-bot model order on a bot's page of Bot settings.
 *
 * Every valid change is written at once. Per bot one write is in flight at a
 * time; changes made meanwhile queue behind it and go out as one write of the
 * newest order. A change back to what the engine already has writes nothing.
 * An order changed here stays "dirty" over the stored one until the engine
 * confirms it, so a reload that crosses a write never shows an old order.
 * An order the engine would refuse (see `orderProblem`) is kept here, shown
 * with its problem, and written once a change fixes it.
 *
 * A custom model ID is typed as a draft for one step and committed on Enter,
 * blur, a bot switch, or when the page goes away; choosing a model for that
 * step replaces the draft. Another device's change wins over local work that
 * is not on its way to the engine: a failed write's order, or a draft the
 * user did not explicitly confirm.
 *
 * A bot always has a step: the engine never stores an empty order, and a
 * bot whose order has no account to use shows the unbound Auto step, which
 * choosing an account binds.
 */
import { t, type PlainKey } from "../../i18n";
import { MODEL, isEffort } from "../connection/protocol";
import * as api from "./api";
import { type ModelOption, effortOptions, supportsFast } from "./models";
import { PROVIDER_NAMES, errorCode } from "./names";

export type SaveState =
  | { readonly kind: "idle" }
  | { readonly kind: "saving" }
  | { readonly kind: "saved" }
  /** Another device's change replaced unsaved local work. */
  | { readonly kind: "replaced" }
  | { readonly kind: "failed"; readonly message: PlainKey };

export interface BotEdit {
  /** The order changed here that the engine has not confirmed, or null. */
  readonly dirty: readonly api.AiStep[] | null;
  /** The choice being written right now. */
  readonly sending: api.BotAi | null;
  readonly state: SaveState;
}

/** The model being typed for one step, not yet committed. */
export interface ModelDraft {
  readonly botId: number;
  /** The step the model is typed for, as it is in the order. */
  readonly step: api.AiStep;
  /** Where the step stood, to follow another device's model change. */
  readonly index: number;
  readonly text: string;
  /** Another device changed the model meanwhile: only Enter commits. */
  readonly remote: boolean;
  /**
   * The models the step's account offers, as the row had them: what the
   * committed model keeps of the step's effort and Fast mode.
   */
  readonly models: readonly ModelOption[] | null;
}

export interface Snapshot {
  readonly edits: ReadonlyMap<number, BotEdit>;
  readonly draft: ModelDraft | null;
}

/** How a model draft is committed: Enter is the only explicit one. */
export type Commit = "enter" | "blur" | "leave";

/** Why a typed model ID that `MODEL` refuses cannot be used. */
export function modelIdProblem(): string {
  return t("ai.model.idProblem");
}

const IDLE: BotEdit = { dirty: null, sending: null, state: { kind: "idle" } };

/**
 * The step of a bot with no account to answer: no provider, no account,
 * and Auto. It only ever stands alone; choosing an account binds it.
 */
export const UNBOUND: api.AiStep = {
  provider: null,
  accountId: null,
  model: "",
};

/** What a step with every account of `provider` is called. */
export function allAccounts(provider: api.Provider): string {
  return t("ai.order.allAccounts", { provider: PROVIDER_NAMES[provider] });
}

/**
 * Whether two steps name the same account (all accounts, or none) and model,
 * whatever their efforts: what identifies a step within one order.
 */
export function sameStep(a: api.AiStep, b: api.AiStep): boolean {
  return (
    a.provider === b.provider &&
    a.accountId === b.accountId &&
    a.model === b.model
  );
}

/** The step's effort, empty for Auto. */
function effortOf(step: api.AiStep): string {
  return step.effort ?? "";
}

/** Whether two orders are the same steps, efforts and Fast mode included. */
function sameSteps(
  a: readonly api.AiStep[],
  b: readonly api.AiStep[],
): boolean {
  return (
    a.length === b.length &&
    a.every((step, index) => {
      const other = b[index];
      return (
        other !== undefined &&
        sameStep(step, other) &&
        effortOf(step) === effortOf(other) &&
        (step.fast === true) === (other.fast === true)
      );
    })
  );
}

/**
 * The index of another step than `index` with the same account as
 * `steps[index]` and `model`, or -1.
 */
export function repeatOf(
  steps: readonly api.AiStep[],
  index: number,
  model: string,
): number {
  const step = steps[index];
  return step === undefined
    ? -1
    : steps.findIndex(
        (other, at) => at !== index && sameStep(other, { ...step, model }),
      );
}

/** `steps`, or null when they are what `base` already holds. */
function prune(
  steps: readonly api.AiStep[] | null,
  base: readonly api.AiStep[],
): readonly api.AiStep[] | null {
  return steps === null || sameSteps(steps, base) ? null : steps;
}

/**
 * What the page shows for a bot: the stored order, under the write in
 * flight, under the unconfirmed local order. Steps of accounts that no
 * longer exist are left out; the rest keep their order. An order left
 * with nothing shows the unbound step, never an empty list.
 */
export function shown(
  stored: api.BotAi,
  edit: BotEdit | undefined,
  known: ReadonlyMap<number, api.Account>,
): api.BotAi {
  const steps = (edit?.dirty ?? edit?.sending?.steps ?? stored.steps).filter(
    (step) => step.accountId === null || known.has(step.accountId),
  );
  return {
    botId: stored.botId,
    steps: steps.length === 0 ? [UNBOUND] : steps,
  };
}

/**
 * Why the engine would refuse this order, or null. Only the order's shape
 * is checked here; which models, efforts, and Fast modes an account offers
 * is for the pickers (from its models) and the engine to know.
 */
export function orderProblem(
  steps: readonly api.AiStep[],
  known: ReadonlyMap<number, api.Account>,
): string | null {
  if (steps.length === 0) {
    return t("ai.order.empty");
  }
  if (steps.length > api.MAX_STEPS) {
    return t("ai.order.full", { max: api.MAX_STEPS });
  }
  for (const [index, step] of steps.entries()) {
    const number = index + 1;
    const effort = effortOf(step);
    if (step.provider === null) {
      if (
        steps.length > 1 ||
        step.accountId !== null ||
        step.model !== "" ||
        effort !== "" ||
        step.fast === true
      ) {
        return t("ai.order.chooseAccount", { number });
      }
      continue;
    }
    if (step.accountId === null) {
      if (steps.length > 1) {
        return t("ai.order.onlyModel", {
          accounts: allAccounts(step.provider),
        });
      }
    } else if (known.get(step.accountId)?.provider !== step.provider) {
      return t("ai.order.chooseProvider", {
        number,
        provider: PROVIDER_NAMES[step.provider],
      });
    }
    if (!MODEL.test(step.model)) {
      return t("ai.order.badModel", { number, problem: modelIdProblem() });
    }
    if (effort !== "" && !isEffort(effort)) {
      return t("ai.order.chooseEffort", { number });
    }
    if (step.fast === true && step.model === "") {
      return t("ai.order.fastNeedsModel", { number });
    }
    const repeat = repeatOf(steps, index, step.model);
    if (repeat > index) {
      return t("ai.order.same", { first: number, second: repeat + 1 });
    }
  }
  return null;
}

function message(error: unknown): PlainKey {
  switch (errorCode(error)) {
    case "invalid":
      return "ai.policy.refused";
    case "limited":
      return "ai.policy.limited";
    default:
      return "ai.policy.unreachable";
  }
}

/**
 * The autosave state of one engine's bot choices, as an external store for
 * useSyncExternalStore. It outlives the page: writes in flight finish and
 * queued ones still go out after the page is gone.
 */
export class BotAutosave {
  readonly #key: string;
  /** Called with each confirmed choice so the shared state shows it. */
  readonly #onSaved: (choice: api.BotAi) => void;
  #stored = new Map<number, api.BotAi>();
  #known: ReadonlyMap<number, api.Account> = new Map();
  /** Bots with a change made while their write was in flight. */
  readonly #queued = new Set<number>();
  #snapshot: Snapshot = { edits: new Map(), draft: null };
  readonly #listeners = new Set<() => void>();

  constructor(
    key: string,
    onSaved: (choice: api.BotAi) => void = () => undefined,
  ) {
    this.#key = key;
    this.#onSaved = onSaved;
  }

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  readonly getSnapshot = (): Snapshot => this.#snapshot;

  /**
   * Takes a newly loaded state. Where another device changed the order of
   * a bot that only has unsaved local work (not a write in flight), its
   * change wins.
   */
  sync(state: api.AiState): void {
    const previous = this.#stored;
    this.#stored = new Map(state.bots.map((bot) => [bot.botId, bot]));
    this.#known = new Map(
      state.accounts.map((account) => [account.id, account]),
    );
    const edits = new Map<number, BotEdit>();
    for (const [botId, edit] of this.#snapshot.edits) {
      const stored = this.#stored.get(botId);
      const before = previous.get(botId);
      if (stored === undefined) {
        continue;
      }
      if (edit.sending !== null || before === undefined) {
        edits.set(botId, edit);
        continue;
      }
      const remote = !sameSteps(stored.steps, before.steps);
      const dirty = remote ? null : prune(edit.dirty, stored.steps);
      const replaced = remote && prune(edit.dirty, stored.steps) !== null;
      edits.set(botId, {
        dirty,
        sending: null,
        state: replaced
          ? { kind: "replaced" }
          : dirty === null && edit.state.kind === "failed"
            ? { kind: "idle" }
            : edit.state,
      });
    }
    this.#snapshot = { edits, draft: this.#followDraft(previous, edits) };
    this.#emit();
  }

  /**
   * The model draft after a reload. A step another device gave a new model
   * keeps the draft, which then only Enter commits; a step that is gone
   * drops it.
   */
  #followDraft(
    previous: ReadonlyMap<number, api.BotAi>,
    edits: Map<number, BotEdit>,
  ): ModelDraft | null {
    const draft = this.#snapshot.draft;
    if (draft === null) {
      return null;
    }
    const stored = this.#stored.get(draft.botId);
    const before = previous.get(draft.botId);
    const edit = edits.get(draft.botId);
    if (stored === undefined) {
      return null;
    }
    if (
      before === undefined ||
      (edit?.sending ?? null) !== null ||
      sameSteps(stored.steps, before.steps)
    ) {
      return draft;
    }
    const { steps } = shown(stored, edit, this.#known);
    if (steps.some((step) => sameStep(step, draft.step))) {
      return draft;
    }
    const moved = steps[draft.index];
    if (
      moved?.provider === draft.step.provider &&
      moved.accountId === draft.step.accountId
    ) {
      return draft.text.trim() === moved.model
        ? null
        : { ...draft, step: moved, remote: true };
    }
    edits.set(draft.botId, { ...(edit ?? IDLE), state: { kind: "replaced" } });
    return null;
  }

  /**
   * Applies a new order made on the page and writes it if valid. A draft
   * whose step is no longer in the order is dropped. An empty order is no
   * change: a bot always keeps a step.
   */
  change(botId: number, steps: readonly api.AiStep[]): void {
    const stored = this.#stored.get(botId);
    if (stored === undefined || steps.length === 0) {
      return;
    }
    const draft = this.#snapshot.draft;
    if (
      draft?.botId === botId &&
      !steps.some((step) => sameStep(step, draft.step))
    ) {
      this.#snapshot = { ...this.#snapshot, draft: null };
    }
    const edit = this.#edit(botId);
    this.#setEdit(botId, {
      ...edit,
      dirty: prune(steps, (edit.sending ?? stored).steps),
    });
    this.#schedule(botId);
  }

  /** Writes a failed change again. */
  retry(botId: number): void {
    this.#schedule(botId);
  }

  /**
   * Starts or continues typing the model of the step at `index`, whose
   * account offers `models` (null while loading).
   */
  editModel(
    botId: number,
    index: number,
    step: api.AiStep,
    text: string,
    models: readonly ModelOption[] | null,
  ): void {
    const draft = this.#snapshot.draft;
    this.#snapshot = {
      ...this.#snapshot,
      draft: {
        botId,
        step,
        index,
        text,
        models,
        remote:
          draft?.botId === botId && sameStep(draft.step, step)
            ? draft.remote
            : false,
      },
    };
    this.#emit();
  }

  /**
   * Commits the model draft. A draft the engine would refuse, or one that
   * repeats another step, stays for the user to fix, except when the page
   * goes away. A draft that crossed another device's change is only
   * committed by Enter.
   */
  commitModel(how: Commit): void {
    const draft = this.#snapshot.draft;
    if (draft === null) {
      return;
    }
    const model = draft.text.trim();
    const stored = this.#stored.get(draft.botId);
    const steps =
      stored === undefined
        ? []
        : shown(stored, this.#snapshot.edits.get(draft.botId), this.#known)
            .steps;
    const index = steps.findIndex((step) => sameStep(step, draft.step));
    const valid = MODEL.test(model) && repeatOf(steps, index, model) < 0;
    if (how !== "leave" && (!valid || (draft.remote && how !== "enter"))) {
      return;
    }
    this.#snapshot = { ...this.#snapshot, draft: null };
    if (valid && (how === "enter" || !draft.remote) && index >= 0) {
      // Effort and Fast mode stay while the new model offers them.
      const { models } = draft;
      this.change(
        draft.botId,
        steps.map((step, at) =>
          at !== index
            ? step
            : {
                ...step,
                model,
                effort:
                  step.effort !== undefined &&
                  effortOptions(models, model).includes(step.effort)
                    ? step.effort
                    : undefined,
                fast: step.fast === true && supportsFast(models, model),
              },
        ),
      );
    } else {
      this.#emit();
    }
  }

  #edit(botId: number): BotEdit {
    return this.#snapshot.edits.get(botId) ?? IDLE;
  }

  #setEdit(botId: number, edit: BotEdit): void {
    const edits = new Map(this.#snapshot.edits);
    edits.set(botId, edit);
    this.#snapshot = { ...this.#snapshot, edits };
  }

  #schedule(botId: number): void {
    const edit = this.#edit(botId);
    const stored = this.#stored.get(botId);
    if (edit.sending !== null) {
      this.#queued.add(botId);
      this.#emit();
      return;
    }
    if (stored === undefined || edit.dirty === null) {
      if (edit.state.kind === "failed") {
        this.#setEdit(botId, { ...edit, state: { kind: "idle" } });
      }
      this.#emit();
      return;
    }
    const choice = shown(stored, edit, this.#known);
    if (orderProblem(choice.steps, this.#known) !== null) {
      // A wrong order is shown next to it and written once a change fixes it.
      this.#setEdit(botId, { ...edit, state: { kind: "idle" } });
      this.#emit();
      return;
    }
    this.#setEdit(botId, {
      ...edit,
      sending: choice,
      state: { kind: "saving" },
    });
    this.#emit();
    api.saveBotAi(this.#key, choice).then(
      () => {
        this.#stored.set(botId, choice);
        const now = this.#edit(botId);
        this.#setEdit(botId, {
          dirty: prune(now.dirty, choice.steps),
          sending: null,
          state: { kind: "saved" },
        });
        this.#onSaved(choice);
        this.#queued.delete(botId);
        this.#schedule(botId);
      },
      (error: unknown) => {
        const now = this.#edit(botId);
        const base = this.#stored.get(botId) ?? choice;
        this.#setEdit(botId, {
          // The failed order stays local, under any newer change.
          dirty: prune(now.dirty ?? choice.steps, base.steps),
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
