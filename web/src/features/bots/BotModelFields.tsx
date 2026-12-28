import { RefreshCw } from "lucide-react";
import { useId, useState } from "react";

import {
  Button,
  cn,
  Input,
  SettingsSelect,
  type SettingsSelectProps,
} from "../../ui";
import type { Account } from "../ai/api";
import { MODEL_PROBLEM } from "../ai/botAutosave";
import type { AiView } from "../ai/ChatAi";
import {
  AUTO_LABEL,
  CUSTOM_MODEL,
  type ModelOption,
  useFreshModels,
} from "../ai/models";
import { PROVIDER_NAMES } from "../ai/names";
import type { BotModel } from "../connection";
import { MODEL } from "../connection/protocol";

/** What the account select calls leaving the choice to the engine. */
const DEFAULT_LABEL = "Default";

const NO_ACCOUNTS: readonly Account[] = [];

/** The picked account and model, with their names in case they go away. */
interface Choice extends BotModel {
  readonly accountName: string;
  /** The CLI label, empty for Auto, null only for an explicitly typed ID. */
  readonly modelName: string | null;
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
  /** Waiting for a listed model to be checked or a custom ID to be typed. */
  readonly awaitingModel: boolean;
  readonly refresh: () => void;
  readonly pickAccount: (account: Account | null) => void;
  readonly pickModel: (next: string) => void;
  readonly typeModel: (text: string) => void;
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
  const accounts = known
    .filter((account) => account.status === "signed_in")
    .sort((a, b) => a.id - b.id);
  const selected = accounts.find((account) => account.id === choice?.accountId);
  const { models, refresh } = useFreshModels(engineKey, selected);

  let accountProblem: string | null = null;
  let modelProblem: string | null = null;
  let awaitingModel = false;
  if (choice !== null) {
    if (selected === undefined) {
      accountProblem = `${choice.accountName} is no longer signed in. Choose another account or ${DEFAULT_LABEL}.`;
    } else if (choice.modelName === null) {
      const id = choice.model.trim();
      awaitingModel = id === "";
      if (!MODEL.test(id)) modelProblem = MODEL_PROBLEM;
    } else if (choice.model !== "") {
      if (models === null) {
        awaitingModel = true;
      } else if (!models.some((option) => option.id === choice.model)) {
        modelProblem = `${choice.modelName} is not available from this account right now. Refresh models or choose another model.`;
      }
    }
  }

  return {
    accounts,
    loaded: ai.state !== null,
    choice,
    models,
    accountProblem,
    modelProblem,
    awaitingModel,
    refresh,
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
    pickModel(next) {
      if (choice === null) return;
      if (next === CUSTOM_MODEL.value) {
        setChoice({ ...choice, model: "", modelName: null });
      } else {
        const option = models?.find((item) => item.id === next);
        setChoice({ ...choice, model: next, modelName: option?.label ?? "" });
      }
    },
    typeModel(text) {
      if (choice !== null) setChoice({ ...choice, model: text });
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
  onRefresh,
  options,
  onChange,
}: {
  readonly label: string;
  readonly value: string;
  readonly hint?: string | null;
  readonly problem: string | null;
  readonly disabled?: boolean;
  readonly onRefresh?: (() => void) | null;
  readonly options: SettingsSelectProps["options"];
  readonly onChange: (value: string) => void;
}) {
  const fieldId = useId();
  const noteId = useId();
  return (
    <div
      className="
        flex min-w-0 flex-col gap-2
        sm:only:col-span-full
      "
    >
      <div
        className="
          flex items-center justify-between gap-2
          sm:min-h-8
          sm:pointer-coarse:min-h-11
        "
      >
        <label
          htmlFor={fieldId}
          className="
            text-sm font-medium text-foreground
            max-lg:text-base
          "
        >
          {label}
        </label>
        {onRefresh === undefined ? null : (
          <Button
            variant="ghost"
            size="sm"
            className="px-2"
            disabled={disabled || onRefresh === null}
            onClick={onRefresh ?? undefined}
          >
            <RefreshCw aria-hidden="true" className="size-4" />
            Refresh models
          </Button>
        )}
      </div>
      <div
        className="
          flex min-w-0 flex-col
          *:*:w-full *:*:justify-between *:*:py-2
        "
      >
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
          role="status"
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
 * The AI account of a bot and, once one is picked, its model: Auto, one
 * its CLI reports, or a custom ID. A bot can also be made without an account.
 */
export function BotModelFields({ value }: { readonly value: BotModelChoice }) {
  const { accounts, loaded, choice, models, accountProblem, modelProblem } =
    value;
  const customId = useId();
  const problemId = useId();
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
    <div
      className={cn(
        "grid min-w-0 grid-cols-1 gap-4",
        choice !== null && "sm:grid-cols-2",
      )}
    >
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
          value={choice.modelName === null ? CUSTOM_MODEL.value : choice.model}
          disabled={accountProblem !== null}
          onRefresh={models === null ? null : value.refresh}
          hint={
            accountProblem !== null
              ? null
              : models === null
                ? "Loading models…"
                : models.length === 0
                  ? "Model list unavailable. Use Auto or a custom ID."
                  : null
          }
          problem={choice.modelName === null ? null : modelProblem}
          options={[
            { value: "", label: AUTO_LABEL },
            ...listed.map((option) => ({
              value: option.id,
              label: option.label,
            })),
            CUSTOM_MODEL,
            ...(choice.modelName === null ||
            choice.model === "" ||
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
          onChange={value.pickModel}
        />
      )}
      {choice?.modelName === null ? (
        <div className="col-span-full flex min-w-0 flex-col gap-2">
          <label
            htmlFor={customId}
            className="
              text-sm font-medium text-foreground
              max-lg:text-base
            "
          >
            Custom model ID
          </label>
          <Input
            id={customId}
            autoFocus
            autoComplete="off"
            autoCapitalize="none"
            autoCorrect="off"
            spellCheck={false}
            className="max-lg:text-lg"
            disabled={accountProblem !== null}
            value={choice.model}
            aria-invalid={modelProblem !== null}
            aria-describedby={modelProblem === null ? undefined : problemId}
            onChange={(event) => {
              value.typeModel(event.target.value);
            }}
          />
          {modelProblem === null ? null : (
            <p
              id={problemId}
              role="alert"
              className="
                text-xs text-destructive
                max-lg:text-base
              "
            >
              {modelProblem}
            </p>
          )}
        </div>
      ) : null}
    </div>
  );
}
