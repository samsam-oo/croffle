/**
 * What the AI pages of one opening of Settings loaded, and their autosaves,
 * as an external store for useSyncExternalStore.
 *
 * The pages come and go as the user moves through Settings, while this
 * stays: a page shown again starts from what it last showed and refreshes
 * behind it, and a write in flight or one that failed is still there. It
 * loads nothing by itself. Closing Settings or changing the device ends it;
 * nothing is stored anywhere else.
 */
import { type AiState, type BotAi, getAi, getHelperModel } from "./api";
import { APPROVALS, type ApprovalPolicy } from "./approvalPolicy";
import { ASKING, type AskingMode } from "./askingMode";
import { BotAutosave } from "./botAutosave";
import { HelperAutosave } from "./helperModel";
import { IMAGES, type ImagePolicy } from "./imagePolicy";
import { LEARNING, type LearningPolicy } from "./learningPolicy";
import { type KeptModels, forgetModels } from "./models";
import { PERMISSIONS, type PermissionPolicy } from "./permissionPolicy";
import { PolicyAutosave } from "./policyAutosave";

export interface AiSettingsSnapshot {
  /** The accounts and every bot's order; null until they first load. */
  readonly state: AiState | null;
  /** The newest finished load failed; `state` is then the last loaded one. */
  readonly failed: boolean;
}

export class AiSettings {
  readonly engineKey: string;
  readonly saver: BotAutosave;
  readonly approvals: PolicyAutosave<ApprovalPolicy>;
  readonly permissions: PolicyAutosave<PermissionPolicy>;
  readonly asking: PolicyAutosave<AskingMode>;
  readonly learning: PolicyAutosave<LearningPolicy>;
  readonly images: PolicyAutosave<ImagePolicy>;
  readonly helper: HelperAutosave;
  /** The models its pages last showed, for `useModels`. */
  readonly models: KeptModels = new Map();
  /** Counts loads; only the newest one may apply. */
  #loads = 0;
  #snapshot: AiSettingsSnapshot = { state: null, failed: false };
  readonly #listeners = new Set<() => void>();

  constructor(engineKey: string) {
    this.engineKey = engineKey;
    this.saver = new BotAutosave(engineKey, (choice) => {
      this.#saved(choice);
    });
    this.approvals = new PolicyAutosave(engineKey, APPROVALS);
    this.permissions = new PolicyAutosave(engineKey, PERMISSIONS);
    this.asking = new PolicyAutosave(engineKey, ASKING);
    this.learning = new PolicyAutosave(engineKey, LEARNING);
    this.images = new PolicyAutosave(engineKey, IMAGES);
    this.helper = new HelperAutosave(engineKey);
  }

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  readonly getSnapshot = (): AiSettingsSnapshot => this.#snapshot;

  /** Loads the accounts and orders; never rejects (see `failed`). */
  readonly load = async (): Promise<void> => {
    const settle = this.#begin();
    const [state] = await Promise.allSettled([getAi(this.engineKey)]);
    settle(state);
  };

  /**
   * Loads the accounts and the helper model, and applies both at once: a
   * choice made on another device may name an account added there, which
   * would show as removed until the accounts arrive.
   */
  readonly loadHelper = async (): Promise<void> => {
    const settleState = this.#begin();
    const settleChoice = this.helper.begin();
    const [state, choice] = await Promise.allSettled([
      getAi(this.engineKey),
      getHelperModel(this.engineKey),
    ]);
    settleState(state);
    settleChoice(choice);
  };

  /**
   * Starts a load, whose outcome goes to the returned function; a load
   * started later drops it.
   */
  #begin(): (outcome: PromiseSettledResult<AiState>) => void {
    this.#loads += 1;
    const mine = this.#loads;
    const { state, failed } = this.#snapshot;
    if (state === null && failed) {
      this.#set({ failed: false });
    }
    return (outcome) => {
      if (mine !== this.#loads) {
        return;
      }
      if (outcome.status === "rejected") {
        this.#set({ failed: true });
        return;
      }
      const fresh = outcome.value;
      forgetModels(this.models, fresh.accounts);
      this.saver.sync(fresh);
      this.#set({ state: fresh, failed: false });
    };
  }

  /**
   * Shows a confirmed bot choice at once; the load also drops any started
   * before the write, which would show the old choice.
   */
  #saved(choice: BotAi): void {
    const { state } = this.#snapshot;
    if (state !== null) {
      this.#set({
        state: {
          ...state,
          bots: state.bots.map((bot) =>
            bot.botId === choice.botId ? choice : bot,
          ),
        },
      });
    }
    void this.load();
  }

  #set(next: Partial<AiSettingsSnapshot>): void {
    this.#snapshot = { ...this.#snapshot, ...next };
    for (const listener of this.#listeners) {
      listener();
    }
  }
}
