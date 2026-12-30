import { useState } from "react";

import { t } from "../../i18n";
import { SettingsGroup, SettingsRow, cn } from "../../ui";
import { MODEL } from "../connection/protocol";
import type { AiSettings } from "./aiSettings";
import * as api from "./api";
import { type ModelDraft, repeatOf, sameStep } from "./botAutosave";
import {
  AccountPicker,
  CustomModel,
  ModelPicker,
  STEP_ROW,
  type Models,
  type Tuning,
  accountValue,
  isCustom,
  pickedAccount,
  retuned,
  stepOf,
} from "./BotStep";
import { explicit, modelAccount } from "./connect";
import { EffortPicker } from "./EffortPicker";
import { FastToggle } from "./FastToggle";
import { supportsFast, useModels } from "./models";
import { PROVIDER_NAMES } from "./names";
import {
  OrderCard,
  OrderList,
  useOrderFocus,
  type CardFrame,
} from "./OrderList";

/**
 * A step being added. It joins the order only once it can be saved: with
 * an account and a model no other step has for that account.
 */
interface Adding extends Tuning {
  /** The account picker's value; empty until one is chosen. */
  readonly value: string;
  /** The custom model ID being typed, or null. */
  readonly typing: string | null;
}

const NEW_STEP: Adding = {
  value: "",
  model: "",
  typing: null,
  effort: undefined,
  fast: false,
};

/**
 * The order with the step being added at its end, why it cannot be added
 * yet, or null while it has no account. Every account of a provider is
 * spelled out per account first, since it may only stand alone; it is kept
 * when that would leave nothing, so no step is ever dropped unseen.
 */
function placing(
  state: api.AiState,
  choice: api.BotAi,
  adding: Adding,
  model: string,
): { readonly steps: api.AiStep[] } | { readonly problem: string } | null {
  const known = new Map(state.accounts.map((account) => [account.id, account]));
  const picked = pickedAccount(adding.value, known);
  if (picked === null) {
    return null;
  }
  if (picked.account === null) {
    return {
      steps: [stepOf(picked.provider, null, model, adding.effort, adding.fast)],
    };
  }
  const first = choice.steps[0];
  /** Every account of a provider, the only step: spelled out below. */
  const everyOf = first?.accountId === null ? first.provider : null;
  const automatic = everyOf !== null;
  const base = automatic ? explicit(state, choice) : choice.steps;
  if (everyOf !== null && base.length === 0) {
    return {
      problem: t("ai.order.noAccountForFirst", {
        provider: PROVIDER_NAMES[everyOf],
      }),
    };
  }
  if (base.length >= api.MAX_STEPS) {
    return { problem: t("ai.order.full", { max: api.MAX_STEPS }) };
  }
  const step = stepOf(
    picked.provider,
    picked.account.id,
    model,
    adding.effort,
    adding.fast,
  );
  const repeat = base.findIndex((other) => sameStep(other, step));
  if (repeat >= 0) {
    return {
      problem: t("ai.order.repeat.choose", {
        number: automatic ? 1 : repeat + 1,
      }),
    };
  }
  return { steps: [...base, step] };
}

/**
 * A bot's model order: numbered steps, each an account and the model it
 * asks for with its effort and Fast mode, tried top to bottom: the primary,
 * then its fallbacks. Steps are reordered by dragging their handle or with
 * the Move buttons, changed, removed, and added with "Add model". Every
 * change goes to the saver as the whole new order. The order never becomes
 * empty: the only step has no Remove, and a bot with no account to use
 * shows the unbound Auto step, bound by choosing its account.
 */
export function BotOrder({
  settings,
  state,
  choice,
  draft,
}: {
  readonly settings: AiSettings;
  readonly state: api.AiState;
  /** The bot's order as shown, never empty; its accounts are in `state`. */
  readonly choice: api.BotAi;
  readonly draft: ModelDraft | null;
}) {
  const { saver } = settings;
  const { botId, steps } = choice;
  const [adding, setAdding] = useState<Adding | null>(null);
  const focus = useOrderFocus();
  const { refocus } = focus;

  const known = new Map(state.accounts.map((account) => [account.id, account]));
  const accounts = [...state.accounts].sort((a, b) => a.id - b.id);
  const change = (next: readonly api.AiStep[]) => {
    saver.change(botId, next);
  };
  const replace = (index: number, step: api.AiStep) =>
    steps.map((other, at) => (at === index ? step : other));

  /**
   * Whether `step`, given `provider` and `accountId` instead, still runs on
   * the account that answers it now: an account, or the first signed-in one
   * of every account of its provider.
   */
  const sameAccount = (
    step: api.AiStep,
    provider: api.Provider,
    accountId: number | null,
  ) => {
    const before = modelAccount(state, step);
    return (
      before !== null &&
      before === modelAccount(state, { provider, accountId, model: "" })
    );
  };
  const pickAccount = (index: number, value: string) => {
    const step = steps[index];
    const picked = pickedAccount(value, known);
    if (step === undefined || picked === null) {
      return;
    }
    const accountId = picked.account?.id ?? null;
    // A model of another provider (or of the unbound step) makes no sense
    // for the new account. Effort levels and Fast mode are what an account's
    // CLI reports, and Fast mode may cost more: they carry over only while
    // the same account still answers.
    const sameProvider = picked.provider === step.provider;
    const keep = sameProvider && sameAccount(step, picked.provider, accountId);
    const next = stepOf(
      picked.provider,
      accountId,
      sameProvider ? step.model : "",
      keep ? step.effort : undefined,
      keep ? step.fast : undefined,
    );
    change(picked.account === null ? [next] : replace(index, next));
  };

  /** Saves the step being added when it can be, else keeps it here. */
  const add = (next: Adding) => {
    const placed =
      next.typing === null ? placing(state, choice, next, next.model) : null;
    if (placed !== null && "steps" in placed) {
      setAdding(null);
      refocus([`[data-model="${String(placed.steps.length)}"]`]);
      change(placed.steps);
    } else {
      setAdding(next);
    }
  };
  const addingResult =
    adding === null
      ? null
      : placing(
          state,
          choice,
          adding,
          adding.typing === null ? adding.model : adding.typing.trim(),
        );
  const addingPicked =
    adding === null ? null : pickedAccount(adding.value, known);
  const unbound = steps.length === 1 && steps[0]?.provider === null;
  const full = steps.length >= api.MAX_STEPS;
  /** Nothing to add after the unbound step: choosing its account binds it. */
  const canAdd = !full && accounts.length > 0 && !unbound;

  return (
    <>
      {accounts.length === 0 ? (
        <SettingsGroup>
          <SettingsRow
            label={t("ai.order.noAccounts")}
            description={t("ai.order.noAccounts.hint")}
            control={null}
          />
        </SettingsGroup>
      ) : null}
      <OrderList
        focus={focus}
        label={t("ai.order")}
        entries={steps}
        onChange={change}
        card={(step, index, frame) => {
          const typing =
            draft?.botId === botId && sameStep(draft.step, step) ? draft : null;
          const repeat =
            typing === null ? -1 : repeatOf(steps, index, typing.text.trim());
          return (
            <StepCard
              frame={frame}
              settings={settings}
              accounts={accounts}
              value={accountValue(step)}
              provider={step.provider}
              accountId={step.accountId}
              tuning={{
                model: step.model,
                effort: step.effort,
                fast: step.fast === true,
              }}
              typing={typing?.text ?? null}
              remote={typing?.remote}
              customProblem={
                repeat < 0 ? null : t("ai.order.repeat", { number: repeat + 1 })
              }
              automatic={steps.length === 1}
              note={
                step.provider === null ||
                step.accountId !== null ||
                accounts.some((account) => account.provider === step.provider)
                  ? null
                  : t("ai.order.noProviderAccounts", {
                      provider: PROVIDER_NAMES[step.provider],
                    })
              }
              alert={null}
              onAccount={(value) => {
                pickAccount(index, value);
              }}
              onTune={(next) => {
                if (step.provider !== null) {
                  change(
                    replace(
                      index,
                      stepOf(
                        step.provider,
                        step.accountId,
                        next.model,
                        next.effort,
                        next.fast,
                      ),
                    ),
                  );
                }
              }}
              onCustom={(models) => {
                refocus([`[data-custom="${String(frame.number)}"]`]);
                // Starts from the current model, so leaving the field
                // unchanged changes nothing.
                saver.editModel(botId, index, step, step.model, models);
              }}
              onType={(text, models) => {
                saver.editModel(botId, index, step, text, models);
              }}
              onCommit={(how) => {
                saver.commitModel(how);
              }}
            />
          );
        }}
        adding={
          adding === null
            ? null
            : (frame) => (
                <StepCard
                  frame={frame}
                  settings={settings}
                  accounts={accounts}
                  value={adding.value}
                  provider={addingPicked?.provider ?? null}
                  accountId={addingPicked?.account?.id ?? null}
                  tuning={adding}
                  typing={adding.typing}
                  customProblem={null}
                  automatic={false}
                  defaultOpen
                  note={null}
                  alert={
                    addingResult !== null && "problem" in addingResult
                      ? addingResult.problem
                      : null
                  }
                  onAccount={(value) => {
                    const next = pickedAccount(value, known);
                    if (next === null) {
                      return;
                    }
                    // As for a saved step: nothing of another provider, and
                    // effort and Fast mode only while the same account answers.
                    if (next.provider !== addingPicked?.provider) {
                      add({ ...NEW_STEP, value });
                    } else if (
                      sameAccount(
                        {
                          provider: addingPicked.provider,
                          accountId: addingPicked.account?.id ?? null,
                          model: "",
                        },
                        next.provider,
                        next.account?.id ?? null,
                      )
                    ) {
                      add({ ...adding, value });
                    } else {
                      add({ ...adding, value, effort: undefined, fast: false });
                    }
                  }}
                  onTune={(next) => {
                    add({ ...adding, ...next, typing: null });
                  }}
                  onCustom={() => {
                    refocus([`[data-custom="${String(frame.number)}"]`]);
                    setAdding({ ...adding, typing: adding.model });
                  }}
                  onType={(text) => {
                    setAdding({ ...adding, typing: text });
                  }}
                  onCommit={(_, models) => {
                    const text = adding.typing?.trim();
                    if (text !== undefined && MODEL.test(text)) {
                      add({
                        ...adding,
                        ...retuned(models, adding, text),
                        typing: null,
                      });
                    }
                  }}
                />
              )
        }
        onAbandon={() => {
          setAdding(null);
        }}
        add={
          unbound
            ? null
            : {
                label: t("ai.order.add"),
                disabled: !canAdd,
                note: full ? t("ai.order.full", { max: api.MAX_STEPS }) : null,
                onStart: () => {
                  setAdding(NEW_STEP);
                },
              }
        }
      />
    </>
  );
}

/**
 * One step of the order: a card with the step's account, the model line
 * (model, effort, Fast mode) wrapping as room requires, and the custom model
 * field. The models are those of the step's account, loaded here; a model,
 * effort, or Fast mode they do not list stays as saved.
 */
function StepCard({
  frame,
  settings,
  accounts,
  value,
  provider,
  accountId,
  tuning,
  typing,
  remote,
  customProblem,
  automatic,
  defaultOpen = false,
  note,
  alert,
  onAccount,
  onTune,
  onCustom,
  onType,
  onCommit,
}: {
  readonly frame: CardFrame;
  readonly settings: AiSettings;
  /** Every account, oldest first. */
  readonly accounts: readonly api.Account[];
  /** The account picker's value; see `accountValue`. */
  readonly value: string;
  /** Null while the step has no account. */
  readonly provider: api.Provider | null;
  readonly accountId: number | null;
  readonly tuning: Tuning;
  /** The custom model ID being typed, or null. */
  readonly typing: string | null;
  readonly remote?: boolean | undefined;
  /** Why the typed custom ID repeats another step, or null. */
  readonly customProblem: string | null;
  /** Offer every account of a provider as one entry. */
  readonly automatic: boolean;
  /** Show the accounts from the start, for a step being added. */
  readonly defaultOpen?: boolean;
  /** A quiet line under the model, or null. */
  readonly note: string | null;
  /** Why the step cannot be saved yet, or null. */
  readonly alert: string | null;
  readonly onAccount: (value: string) => void;
  /** A new model, effort, or Fast mode, already fitted to the models. */
  readonly onTune: (tuning: Tuning) => void;
  readonly onCustom: (models: Models) => void;
  readonly onType: (text: string, models: Models) => void;
  readonly onCommit: (how: "enter" | "blur", models: Models) => void;
}) {
  const models = useModels(
    settings.engineKey,
    accounts,
    provider,
    accountId,
    settings.models,
  );
  const { number } = frame;
  const { model, effort, fast } = tuning;

  return (
    <OrderCard
      {...frame}
      note={note}
      alert={alert}
      account={
        <AccountPicker
          number={number}
          value={value}
          accounts={accounts}
          automatic={automatic}
          defaultOpen={defaultOpen}
          onChange={onAccount}
        />
      }
    >
      <div
        className={cn(
          STEP_ROW,
          `
            flex flex-wrap items-center gap-2
            lg:gap-1
          `,
        )}
      >
        <ModelPicker
          number={number}
          disabled={provider === null}
          models={models}
          model={model}
          typing={typing}
          onPick={(next) => {
            onTune(retuned(models, tuning, next));
          }}
          onCustom={() => {
            onCustom(models);
          }}
        />
        {/* Without an account the step is plain Auto: nothing to tune. */}
        {provider === null ? null : (
          <>
            {/* They wrap together, so Fast mode never has its own line. */}
            <span
              className="
                flex max-w-full min-w-0 items-center gap-2
                lg:gap-1
              "
            >
              <EffortPicker
                label={t("ai.order.effort", { number })}
                models={models}
                model={model}
                value={effort}
                onChange={(next) => {
                  onTune({ ...tuning, effort: next });
                }}
              />
              {fast || supportsFast(models, model) ? (
                <FastToggle
                  label={t("ai.order.fast", { number })}
                  pressed={fast}
                  onChange={(next) => {
                    onTune({ ...tuning, fast: next });
                  }}
                />
              ) : null}
            </span>
            {models === null || models.length > 0 ? null : (
              <span
                className="
                  px-1 text-sm text-muted-foreground
                  max-lg:text-base
                "
              >
                {t("ai.models.unavailable")}
              </span>
            )}
            {/* Use only spare space on desktop; on mobile let the status wrap. */}
            {models === null ? (
              <span
                className="
                  min-w-0 px-1 text-base text-muted-foreground
                  lg:flex-1 lg:truncate lg:text-sm
                "
              >
                {t("ai.models.loading")}
              </span>
            ) : null}
          </>
        )}
      </div>
      {provider !== null && isCustom(models, model, typing) ? (
        <div className={cn(STEP_ROW)}>
          <CustomModel
            number={number}
            provider={provider}
            model={model}
            typing={typing}
            remote={remote}
            problem={customProblem}
            onType={(text) => {
              onType(text, models);
            }}
            onCommit={(how) => {
              onCommit(how, models);
            }}
          />
        </div>
      ) : null}
    </OrderCard>
  );
}
