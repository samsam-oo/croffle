import { ArrowDown, ArrowUp, GripVertical, Plus, X } from "lucide-react";
import {
  useEffect,
  useId,
  useRef,
  useState,
  type PointerEvent,
  type ReactNode,
  type Ref,
} from "react";

import { Button, SettingsGroup, SettingsRow, cn } from "../../ui";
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

/** `list` with the entry at `from` moved to `to`. */
function moved<T>(list: readonly T[], from: number, to: number): T[] {
  const next = [...list];
  const [entry] = next.splice(from, 1);
  if (entry !== undefined) {
    next.splice(to, 0, entry);
  }
  return next;
}

/** A row being dragged by its handle, and where it would land. */
interface Drag {
  readonly from: number;
  readonly to: number;
  /** Vertical centers of the rows when the drag began, in order. */
  readonly centers: readonly number[];
}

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
      problem: `Model 1 has no ${PROVIDER_NAMES[everyOf]} account yet. Add one in AI Accounts or remove model 1 first.`,
    };
  }
  if (base.length >= api.MAX_STEPS) {
    return { problem: `Up to ${String(api.MAX_STEPS)} models.` };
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
      problem: `Model ${String(automatic ? 1 : repeat + 1)} already uses this account and model. Choose another model.`,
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
  const [drag, setDrag] = useState<Drag | null>(null);
  const [adding, setAdding] = useState<Adding | null>(null);
  /**
   * Cards by place. Cards are keyed by place, not by step, so a control keeps
   * its focus when its step changes; moves refocus explicitly.
   */
  const rows = useRef(new Map<number, HTMLLIElement>());
  const groupId = useId();
  /** Where focus goes after the next render, first match that is enabled. */
  const refocus = useRef<readonly string[] | null>(null);

  useEffect(() => {
    const selectors = refocus.current;
    if (selectors === null) {
      return;
    }
    refocus.current = null;
    const group = document.getElementById(groupId);
    for (const selector of selectors) {
      const target = group?.querySelector<HTMLElement>(selector);
      if (target?.matches(":disabled") === false) {
        target.focus();
        return;
      }
    }
  });

  const known = new Map(state.accounts.map((account) => [account.id, account]));
  const accounts = [...state.accounts].sort((a, b) => a.id - b.id);
  const preview =
    drag === null
      ? steps.map((_, index) => index)
      : moved(
          steps.map((_, index) => index),
          drag.from,
          drag.to,
        );
  const change = (next: readonly api.AiStep[]) => {
    saver.change(botId, next);
  };
  const replace = (index: number, step: api.AiStep) =>
    steps.map((other, at) => (at === index ? step : other));

  const start = (event: PointerEvent<HTMLSpanElement>, from: number) => {
    if (event.button !== 0) {
      return;
    }
    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
    const centers = steps.map((_, index) => {
      const rect = rows.current.get(index)?.getBoundingClientRect();
      return rect === undefined ? 0 : rect.top + rect.height / 2;
    });
    setDrag({ from, to: from, centers });
  };
  const follow = (event: PointerEvent<HTMLSpanElement>) => {
    if (drag === null) {
      return;
    }
    // Rows the pointer passed, measured where they stood at the start.
    const to = drag.centers.filter(
      (center, index) => index !== drag.from && center < event.clientY,
    ).length;
    if (to !== drag.to) {
      setDrag({ ...drag, to });
    }
  };
  const drop = () => {
    if (drag !== null && drag.to !== drag.from) {
      change(moved(steps, drag.from, drag.to));
    }
    setDrag(null);
  };
  const move = (index: number, up: boolean) => {
    const to = up ? index - 1 : index + 1;
    const number = String(to + 1);
    // At either end the button is disabled; the other one keeps the focus.
    refocus.current = [
      `[data-move="${number}-${up ? "up" : "down"}"]`,
      `[data-move="${number}-${up ? "down" : "up"}"]`,
    ];
    change(moved(steps, index, to));
  };
  const remove = (index: number) => {
    const next = steps.filter((_, at) => at !== index);
    refocus.current = [
      `[data-account="${String(Math.min(index, next.length - 1) + 1)}"]`,
    ];
    change(next);
  };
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
      refocus.current = [`[data-model="${String(placed.steps.length)}"]`];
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
  const addingNumber = steps.length + 1;
  const unbound = steps.length === 1 && steps[0]?.provider === null;
  const full = steps.length >= api.MAX_STEPS;
  /** Nothing to add after the unbound step: choosing its account binds it. */
  const canAdd = !full && accounts.length > 0 && !unbound;
  /** Steps can be dragged or moved only when there is more than one. */
  const reorder = steps.length > 1;
  /**
   * Every card keeps the grip's place while there are several, so a step
   * being added lines up with the saved ones and nothing shifts once saved.
   */
  const gripSlot = steps.length + (adding === null ? 0 : 1) > 1;

  return (
    <>
      {accounts.length === 0 ? (
        <SettingsGroup>
          <SettingsRow
            label="No accounts yet."
            description="Add one in AI Accounts."
            control={null}
          />
        </SettingsGroup>
      ) : null}
      <SettingsGroup id={groupId} layout="list">
        <ol aria-label="Model order" className="flex flex-col gap-2">
          {preview.map((index, position) => {
            const step = steps[index];
            if (step === undefined) {
              return null;
            }
            const number = position + 1;
            const label = String(number);
            const typing =
              draft?.botId === botId && sameStep(draft.step, step)
                ? draft
                : null;
            const repeat =
              typing === null ? -1 : repeatOf(steps, index, typing.text.trim());
            const dragged = drag?.from === index;
            const own =
              step.provider !== null && step.accountId === null
                ? accounts.filter(
                    (account) => account.provider === step.provider,
                  ).length
                : null;
            const tune = (next: Tuning) => {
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
            };
            return (
              <StepCard
                key={position}
                ref={(row) => {
                  if (row !== null) {
                    rows.current.set(position, row);
                  }
                  return () => {
                    rows.current.delete(position);
                  };
                }}
                settings={settings}
                accounts={accounts}
                number={number}
                lifted={dragged}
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
                  repeat < 0
                    ? null
                    : `Model ${String(repeat + 1)} already uses this account and model.`
                }
                automatic={steps.length === 1}
                grip={
                  reorder ? (
                    <span
                      aria-hidden="true"
                      title="Drag to reorder"
                      className={cn(
                        GRIP_SLOT,
                        `
                          cursor-grab touch-none rounded-md
                          text-muted-foreground transition-colors duration-150
                          ease-standard
                          hover:bg-muted hover:text-foreground
                          active:cursor-grabbing
                        `,
                        dragged && "cursor-grabbing text-foreground",
                      )}
                      onPointerDown={(event) => {
                        start(event, index);
                      }}
                      onPointerMove={follow}
                      onPointerUp={drop}
                      onPointerCancel={() => {
                        setDrag(null);
                      }}
                    >
                      <GripVertical className="size-4" />
                    </span>
                  ) : gripSlot ? (
                    <span aria-hidden="true" className={cn(GRIP_SLOT)} />
                  ) : null
                }
                actions={
                  // The only step has no Remove: a bot always keeps a step.
                  reorder ? (
                    <>
                      <Button
                        variant="ghost"
                        size="icon"
                        data-move={`${label}-up`}
                        aria-label={`Move ${label} up`}
                        title="Move up"
                        disabled={position === 0}
                        onClick={() => {
                          move(index, true);
                        }}
                      >
                        <ArrowUp aria-hidden="true" className="size-4" />
                      </Button>
                      <Button
                        variant="ghost"
                        size="icon"
                        data-move={`${label}-down`}
                        aria-label={`Move ${label} down`}
                        title="Move down"
                        disabled={position === steps.length - 1}
                        onClick={() => {
                          move(index, false);
                        }}
                      >
                        <ArrowDown aria-hidden="true" className="size-4" />
                      </Button>
                      <Button
                        variant="ghost"
                        size="icon"
                        aria-label={`Remove ${label}`}
                        title="Remove"
                        onClick={() => {
                          remove(index);
                        }}
                      >
                        <X aria-hidden="true" className="size-4" />
                      </Button>
                    </>
                  ) : null
                }
                note={
                  own === null || step.provider === null
                    ? null
                    : own === 0
                      ? `No ${PROVIDER_NAMES[step.provider]} accounts yet. Add one in AI Accounts.`
                      : `Every ${PROVIDER_NAMES[step.provider]} account, oldest first.`
                }
                alert={null}
                onAccount={(value) => {
                  pickAccount(index, value);
                }}
                onTune={tune}
                onCustom={(models) => {
                  refocus.current = [`[data-custom="${label}"]`];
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
          })}
          {adding === null ? null : (
            <StepCard
              settings={settings}
              accounts={accounts}
              number={addingNumber}
              value={adding.value}
              provider={addingPicked?.provider ?? null}
              accountId={addingPicked?.account?.id ?? null}
              tuning={adding}
              typing={adding.typing}
              customProblem={null}
              automatic={false}
              defaultOpen
              grip={
                gripSlot ? (
                  <span aria-hidden="true" className={cn(GRIP_SLOT)} />
                ) : null
              }
              actions={
                <Button
                  variant="ghost"
                  size="icon"
                  aria-label={`Remove ${String(addingNumber)}`}
                  title="Remove"
                  onClick={() => {
                    setAdding(null);
                    refocus.current = ["[data-add]"];
                  }}
                >
                  <X aria-hidden="true" className="size-4" />
                </Button>
              }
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
                refocus.current = [`[data-custom="${String(addingNumber)}"]`];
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
          )}
        </ol>
        {/* The step being added is the one place to finish adding. */}
        {adding === null && !unbound ? (
          <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
            <Button
              data-add
              className="max-lg:text-base"
              variant="secondary"
              disabled={!canAdd}
              onClick={() => {
                setAdding(NEW_STEP);
                refocus.current = [`[data-account="${String(addingNumber)}"]`];
              }}
            >
              <Plus aria-hidden="true" className="size-4" />
              Add model
            </Button>
            {full ? (
              <span
                className="
                  text-sm text-muted-foreground
                  max-lg:text-base
                "
              >
                {`Up to ${String(api.MAX_STEPS)} models.`}
              </span>
            ) : null}
          </div>
        ) : null}
      </SettingsGroup>
    </>
  );
}

/**
 * The drag handle's place at the start of a card's header line. Small
 * touch screens leave it out for room, where the Move buttons reorder.
 */
const GRIP_SLOT = `
  -ml-1 flex h-8 w-6 shrink-0 items-center justify-center
  pointer-coarse:h-11 pointer-coarse:w-8
  pointer-coarse:max-sm:hidden
`;

/**
 * One step of the order as a card on a three-column grid. The header line
 * holds the step's place (drag handle, number, "Primary" or "Fallback"),
 * the account button from `lg` up (on mobile it takes the next row, for
 * room), and the actions flush right. Under it, each a row of `STEP_ROW`:
 * the account tray when open, the model line (model, effort, Fast mode)
 * wrapping as room requires, the custom model field, and notes. In the
 * DOM the actions come last, so the account is the card's first control.
 * The models are those of the step's account, loaded here; a model,
 * effort, or Fast mode they do not list stays as saved.
 */
function StepCard({
  ref,
  settings,
  accounts,
  number,
  lifted = false,
  value,
  provider,
  accountId,
  tuning,
  typing,
  remote,
  customProblem,
  automatic,
  defaultOpen = false,
  grip,
  actions,
  note,
  alert,
  onAccount,
  onTune,
  onCustom,
  onType,
  onCommit,
}: {
  readonly ref?: Ref<HTMLLIElement>;
  readonly settings: AiSettings;
  /** Every account, oldest first. */
  readonly accounts: readonly api.Account[];
  readonly number: number;
  /** Being dragged. */
  readonly lifted?: boolean;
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
  /** The drag handle, its empty place, or null. */
  readonly grip: ReactNode;
  readonly actions: ReactNode;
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
  const label = String(number);
  const primary = number === 1;
  const { model, effort, fast } = tuning;

  return (
    <li
      ref={ref}
      className={cn(
        `
          grid step-columns items-center gap-x-1 gap-y-2 rounded-xl
          bg-surface-raised p-2 transition-shadow duration-150 ease-standard
        `,
        lifted && "shadow-md",
      )}
    >
      <span
        className="
          col-start-1 row-start-1 flex min-w-0 items-center gap-1
          max-lg:col-span-2 max-lg:flex-wrap
        "
      >
        {grip}
        <span
          aria-hidden="true"
          className={cn(
            `
              flex size-6 shrink-0 items-center justify-center rounded-full
              text-xs font-semibold tabular-nums
            `,
            primary
              ? "bg-primary text-primary-foreground"
              : "bg-muted text-muted-foreground",
          )}
        >
          {number}
        </span>
        {/* Keep desktop columns aligned regardless of the step's role. */}
        <span
          className="
            px-1 text-base font-medium wrap-anywhere text-muted-foreground
            lg:w-16 lg:shrink-0 lg:text-xs
          "
        >
          {primary ? "Primary" : "Fallback"}
        </span>
      </span>
      <AccountPicker
        number={number}
        value={value}
        accounts={accounts}
        automatic={automatic}
        defaultOpen={defaultOpen}
        onChange={onAccount}
      />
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
                label={`Effort ${label}`}
                models={models}
                model={model}
                value={effort}
                onChange={(next) => {
                  onTune({ ...tuning, effort: next });
                }}
              />
              {fast || supportsFast(models, model) ? (
                <FastToggle
                  label={`Fast mode ${label}`}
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
                Models unavailable.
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
                Loading models…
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
      {note === null ? null : (
        <p
          className={cn(
            STEP_ROW,
            `
              px-1 text-base text-muted-foreground
              lg:text-sm
            `,
          )}
        >
          {note}
        </p>
      )}
      {alert === null ? null : (
        <p
          role="alert"
          className={cn(
            STEP_ROW,
            `
              px-1 text-base text-destructive
              lg:text-sm
            `,
          )}
        >
          {alert}
        </p>
      )}
      <div className="col-start-3 row-start-1 flex items-center">{actions}</div>
    </li>
  );
}
