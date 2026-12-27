import { useId, useState } from "react";

import { SettingsSelect, type SettingsSelectProps } from "../../ui";
import type { Account } from "../ai/api";
import type { AiView } from "../ai/ChatAi";
import { AUTO_LABEL, useModels, type ModelOption } from "../ai/models";
import { PROVIDER_NAMES } from "../ai/names";
import type { BotModel } from "../connection";

/** What the account select calls leaving the choice to the engine. */
const DEFAULT_LABEL = "Default";

const NO_ACCOUNTS: readonly Account[] = [];

/** The picked account and model, with their names in case they go away. */
interface Choice extends BotModel {
  readonly accountName: string;
  /** As its CLI reports it; unused while `model` is Auto. */
  readonly modelName: string;
}

/** A bot's account and model as a form edits them. */
interface BotModelChoice {
  /** The signed-in accounts to pick from, oldest first. */
  readonly accounts: readonly Account[];
  /** The accounts are known. */
  readonly loaded: boolean;
  /** Null: nothing chosen, so the engine's default applies. */
  readonly choice: Choice | null;
  /** The chosen account's models; null while they load. */
  readonly models: readonly ModelOption[] | null;
  readonly accountProblem: string | null;
  readonly modelProblem: string | null;
  readonly pickAccount: (account: Account | null) => void;
  readonly pickModel: (option: ModelOption | null) => void;
}

/** The account as a list of accounts and models names it. */
export function accountName(account: Account): string {
  return `${account.label} (${PROVIDER_NAMES[account.provider]})`;
}

/**
 * The account and model picked for a bot, none at first. The models are
 * asked for only once an account is picked, from its own CLI. A pick stays
 * as made when its account signs out or its CLI stops listing the model: it
 * is then a problem to solve, never quietly another choice.
 */
export function useBotModelChoice(
  engineKey: string,
  ai: AiView,
): BotModelChoice {
  const [choice, setChoice] = useState<Choice | null>(null);
  const known = ai.state?.accounts ?? NO_ACCOUNTS;
  const models = useModels(engineKey, known, null, choice?.accountId ?? null);
  const accounts = known
    .filter((account) => account.status === "signed_in")
    .sort((a, b) => a.id - b.id);

  let accountProblem: string | null = null;
  let modelProblem: string | null = null;
  if (choice !== null) {
    if (!accounts.some((account) => account.id === choice.accountId)) {
      accountProblem = `${choice.accountName} is no longer signed in. Choose another account or ${DEFAULT_LABEL}.`;
    } else if (
      choice.model !== "" &&
      models?.some((option) => option.id === choice.model) !== true
    ) {
      modelProblem = `${choice.modelName} is not available from this account right now. Choose another model or ${AUTO_LABEL}.`;
    }
  }

  return {
    accounts,
    loaded: ai.state !== null,
    choice,
    models,
    accountProblem,
    modelProblem,
    pickAccount(account) {
      // A model belongs to its account: another one starts on Auto.
      setChoice(
        account === null
          ? null
          : {
              accountId: account.id,
              accountName: accountName(account),
              model: "",
              modelName: "",
            },
      );
    },
    pickModel(option) {
      setChoice((now) =>
        now === null
          ? null
          : {
              ...now,
              model: option?.id ?? "",
              modelName: option?.label ?? "",
            },
      );
    },
  };
}

/** A labeled select with an optional status or error. */
function SelectField({
  label,
  value,
  hint = null,
  problem,
  disabled = false,
  options,
  onChange,
}: {
  readonly label: string;
  readonly value: string;
  readonly hint?: string | null;
  readonly problem: string | null;
  readonly disabled?: boolean;
  readonly options: SettingsSelectProps["options"];
  readonly onChange: (value: string) => void;
}) {
  const fieldId = useId();
  const noteId = useId();
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <div
        className="
          flex min-w-0 items-center justify-between gap-3
          max-lg:flex-wrap max-lg:gap-y-1
        "
      >
        <label
          htmlFor={fieldId}
          className="
            shrink-0 text-sm font-medium text-foreground
            max-lg:text-base
          "
        >
          {label}
        </label>
        <SettingsSelect
          id={fieldId}
          mobileField
          value={value}
          options={options}
          disabled={disabled}
          aria-invalid={problem === null ? undefined : true}
          aria-describedby={
            problem === null && hint === null ? undefined : noteId
          }
          onValueChange={onChange}
        />
      </div>
      {problem !== null ? (
        <p
          id={noteId}
          role="alert"
          className="
            text-xs wrap-anywhere text-destructive
            max-lg:text-base
          "
        >
          {problem}
        </p>
      ) : hint === null ? null : (
        <p
          id={noteId}
          className="
            text-xs text-muted-foreground
            max-lg:text-base
          "
        >
          {hint}
        </p>
      )}
    </div>
  );
}

/**
 * The AI account of a bot and, once one is picked, its model: Auto or one
 * its CLI reports. A new bot can also be created without an account.
 */
export function BotModelFields({ value }: { readonly value: BotModelChoice }) {
  const { accounts, loaded, choice, models, accountProblem, modelProblem } =
    value;
  if (choice === null && accounts.length === 0) {
    return loaded ? (
      <p
        className="
          text-xs text-muted-foreground
          max-lg:text-base
        "
      >
        No AI account is signed in yet.
      </p>
    ) : null;
  }
  const listed = models ?? [];
  return (
    <div className="flex min-w-0 flex-col gap-3">
      <SelectField
        label="AI account"
        value={choice === null ? "" : String(choice.accountId)}
        problem={accountProblem}
        options={[
          { value: "", label: DEFAULT_LABEL },
          ...accounts.map((account) => ({
            value: account.id,
            label: accountName(account),
          })),
          ...(choice === null || accountProblem === null
            ? []
            : [
                {
                  value: choice.accountId,
                  label: choice.accountName,
                  disabled: true,
                },
              ]),
        ]}
        onChange={(next) => {
          value.pickAccount(
            accounts.find((account) => String(account.id) === next) ?? null,
          );
        }}
      />
      {choice === null ? null : (
        <SelectField
          label="Model"
          value={choice.model}
          disabled={accountProblem !== null}
          hint={
            accountProblem !== null
              ? null
              : models === null
                ? "Loading models…"
                : models.length === 0
                  ? "Model list unavailable. Auto only."
                  : null
          }
          problem={modelProblem}
          options={[
            { value: "", label: AUTO_LABEL },
            ...listed.map((option) => ({
              value: option.id,
              label: option.label,
            })),
            ...(choice.model === "" ||
            listed.some((option) => option.id === choice.model)
              ? []
              : [
                  {
                    value: choice.model,
                    label: choice.modelName,
                    disabled: true,
                  },
                ]),
          ]}
          onChange={(next) => {
            value.pickModel(
              listed.find((option) => option.id === next) ?? null,
            );
          }}
        />
      )}
    </div>
  );
}
