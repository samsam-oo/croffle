import { CheckIcon, ChevronDownIcon } from "lucide-react";
import { useId, useState } from "react";

import { Button, Input, SettingsSelect, cn } from "../../ui";
import { MODEL } from "../connection/protocol";
import type * as api from "./api";
import { MODEL_PROBLEM, allAccounts } from "./botAutosave";
import { focusPickerButton, useFloatingList } from "./floatingList";
import {
  AUTO_LABEL,
  type ModelOption,
  effortOptions,
  supportsFast,
} from "./models";
import { PROVIDER_NAMES } from "./names";

const PROVIDERS: readonly api.Provider[] = ["codex", "claude"];

/** The "Custom…" entry of the model picker; no model ID contains "@". */
const CUSTOM = "@custom";

/** The account picker's value for every account of a provider. */
const ALL = "all:";

/** What the account picker shows while a step has no account. */
const UNCHOSEN = "Choose an account";

/**
 * A full-width row of a step card's grid under its header line: the whole
 * width on a phone, from the account's column on wider screens.
 */
export const STEP_ROW = `
  col-span-3 col-start-1 min-w-0
  lg:col-span-2 lg:col-start-2
`;

/** The models of a step's account: null while loading, empty if unknown. */
export type Models = readonly ModelOption[] | null;

/** The account picker's value for `step`; empty while it has no account. */
export function accountValue(step: api.AiStep): string {
  if (step.provider === null) {
    return "";
  }
  return step.accountId === null
    ? `${ALL}${step.provider}`
    : String(step.accountId);
}

/**
 * What an account picker value names: every account of a provider, an
 * account, or nothing (no account chosen yet, or a stale value).
 */
export function pickedAccount(
  value: string,
  known: ReadonlyMap<number, api.Account>,
): { provider: api.Provider; account: api.Account | null } | null {
  const all = PROVIDERS.find((provider) => value === `${ALL}${provider}`);
  if (all !== undefined) {
    return { provider: all, account: null };
  }
  const account = value === "" ? undefined : known.get(Number(value));
  return account === undefined ? null : { provider: account.provider, account };
}

/**
 * A step as it is saved: Auto (no effort) and Fast mode off are left out,
 * and Fast mode needs a named model.
 */
export function stepOf(
  provider: api.Provider,
  accountId: number | null,
  model: string,
  effort: string | undefined,
  fast: boolean | undefined,
): api.AiStep {
  return {
    provider,
    accountId,
    model,
    ...(effort === undefined || effort === "" ? {} : { effort }),
    ...(fast === true && model !== "" ? { fast } : {}),
  };
}

/** A step's model with its effort and Fast mode. */
export interface Tuning {
  readonly model: string;
  /** Undefined for Auto. */
  readonly effort: string | undefined;
  readonly fast: boolean;
}

/**
 * `tuning` with `model`: an effort level or Fast mode that `models` does
 * not list for the new model goes back to Auto or off.
 */
export function retuned(models: Models, tuning: Tuning, model: string): Tuning {
  return {
    model,
    effort:
      tuning.effort !== undefined &&
      effortOptions(models, model).includes(tuning.effort)
        ? tuning.effort
        : undefined,
    fast: tuning.fast && supportsFast(models, model),
  };
}

/**
 * The account of step `number`: a quiet button in the card's header line
 * naming the account (its provider muted) with an attached chevron. It
 * opens the accounts as a compact list floating from the button's left edge
 * (`step-popover`), one per line, the current one checked and scrolled
 * into view, so nothing in the card moves. The list floats under the button,
 * or over it where more of it shows there, and scrolls where the
 * Settings pane shows less room than it needs; it is placed again after
 * every render, scroll, and resize. Every account of a provider ("All Codex
 * accounts") is offered only where it may stand: as the bot's single step.
 *
 * Picking one, or Escape (which leaves Settings open), closes the list and
 * returns the focus to the button. The arrow keys, Home, and End walk the
 * list from the button or a choice without picking; a press outside, or the
 * focus leaving the button and the list (Tab), closes it without moving the
 * focus.
 *
 * Its box is an item of the card's three-column grid: from `lg` up, the
 * header line's middle cell; on a phone, a full row under the header line,
 * so a long account name stays readable beside the step's actions.
 */
export function AccountPicker({
  number,
  value,
  accounts,
  automatic,
  defaultOpen = false,
  onChange,
}: {
  readonly number: number;
  /** See `accountValue`; empty while the step has no account. */
  readonly value: string;
  /** Every account, oldest first. */
  readonly accounts: readonly api.Account[];
  /** Offer every account of a provider as one entry. */
  readonly automatic: boolean;
  /** Show the tray from the start, for a step being added. */
  readonly defaultOpen?: boolean;
  readonly onChange: (value: string) => void;
}) {
  const listId = useId();
  const [open, setOpen] = useState(defaultOpen);

  const known = new Map(accounts.map((account) => [account.id, account]));
  const picked = pickedAccount(value, known);
  const choices = PROVIDERS.flatMap((provider) => {
    const all = `${ALL}${provider}`;
    const own = accounts
      .filter((account) => account.provider === provider)
      .map((account) => ({
        value: String(account.id),
        name: `${account.label} (${PROVIDER_NAMES[account.provider]})`,
      }));
    return automatic || value === all
      ? [{ value: all, name: allAccounts(provider) }, ...own]
      : own;
  });
  const current =
    choices.find((choice) => choice.value === value)?.name ?? UNCHOSEN;
  const label = `Account ${String(number)}`;
  const shown = open && choices.length > 0;
  const { root, trigger, list, attributes, close, onKeyDown, onBlur } =
    useFloatingList<HTMLDivElement>(shown, setOpen, "below");

  return (
    <div
      ref={root}
      className="
        relative col-span-3 col-start-1 row-start-2 flex min-w-0
        lg:col-span-1 lg:col-start-2 lg:row-start-1
      "
      data-settings-escape={shown ? "" : undefined}
      onKeyDown={onKeyDown}
      onBlur={onBlur}
      onMouseDown={focusPickerButton}
    >
      <Button
        ref={trigger}
        variant="ghost"
        size="sm"
        data-account={number}
        disabled={choices.length === 0}
        aria-label={`${label}: ${current}`}
        aria-expanded={shown}
        aria-controls={shown ? listId : undefined}
        title={current}
        onClick={() => {
          if (shown) close();
          else setOpen(true);
        }}
        className={cn(
          `
            max-w-full min-w-0 shrink px-2 text-sm
            max-lg:py-1 max-lg:text-left max-lg:text-lg max-lg:wrap-anywhere
            max-lg:whitespace-normal
          `,
          picked === null ? "text-muted-foreground" : "text-foreground",
        )}
      >
        {picked === null || picked.account === null ? (
          <span
            className="
              min-w-0
              lg:truncate
            "
          >
            {current}
          </span>
        ) : (
          <span
            className="
              min-w-0
              lg:contents
            "
          >
            <span
              className="
                min-w-0
                lg:truncate
              "
            >
              {picked.account.label}
            </span>{" "}
            <span
              className="
                shrink-0 font-normal text-muted-foreground
                max-lg:text-base
              "
            >
              {`(${PROVIDER_NAMES[picked.provider]})`}
            </span>
          </span>
        )}
        <ChevronDownIcon
          aria-hidden="true"
          className={cn(
            `
              size-4 shrink-0 text-muted-foreground transition-transform
              duration-150 ease-standard
            `,
            shown && "rotate-180",
          )}
        />
      </Button>
      {shown ? (
        <div
          ref={list}
          id={listId}
          role="group"
          aria-label={label}
          {...attributes}
          // Focusable, so a press on its padding keeps the focus inside.
          tabIndex={-1}
          className="
            step-popover z-overlay flex w-max max-w-full flex-col gap-0.5
            overflow-y-auto overscroll-contain rounded-xl bg-surface-raised p-1
            text-foreground shadow-md
            focus-visible:outline-none
          "
        >
          {choices.map((choice) => {
            const pressed = choice.value === value;
            return (
              <Button
                key={choice.value}
                variant="ghost"
                size="sm"
                aria-pressed={pressed}
                className="
                  w-full min-w-0 justify-start px-2 text-sm font-normal
                  max-lg:gap-2 max-lg:py-1 max-lg:text-left max-lg:text-lg
                  max-lg:wrap-anywhere max-lg:whitespace-normal
                "
                onClick={() => {
                  close();
                  if (!pressed) onChange(choice.value);
                }}
              >
                <CheckIcon
                  aria-hidden="true"
                  className={cn("size-4 shrink-0", !pressed && "invisible")}
                />
                <span
                  className="
                    min-w-0
                    lg:truncate
                  "
                >
                  {choice.name}
                </span>
              </Button>
            );
          })}
        </div>
      ) : null}
    </div>
  );
}

/**
 * Whether the model picker shows a custom ID rather than a listed model:
 * one being typed, or a saved ID the account's models do not list. While
 * they load, a saved ID is shown as it is.
 */
export function isCustom(
  models: Models,
  model: string,
  typing: string | null,
): boolean {
  return (
    typing !== null ||
    (model !== "" &&
      models !== null &&
      !models.some((option) => option.id === model))
  );
}

/**
 * The model of step `number`: Auto (the CLI's default), the models the
 * account offers, or "Custom…", whose ID is typed into `CustomModel` under
 * it. A saved model stays shown while the models load.
 */
export function ModelPicker({
  number,
  disabled,
  models,
  model,
  typing,
  onPick,
  onCustom,
}: {
  readonly number: number;
  /** No account yet: nothing to pick. */
  readonly disabled: boolean;
  readonly models: Models;
  readonly model: string;
  /** The custom ID being typed, or null. */
  readonly typing: string | null;
  readonly onPick: (model: string) => void;
  /**
   * "Custom…" was chosen; the field it shows is marked `data-custom` with
   * the step's number for the caller to focus.
   */
  readonly onCustom: () => void;
}) {
  const custom = isCustom(models, model, typing);
  const listed = models ?? [];
  return (
    <SettingsSelect
      data-model={number}
      mobileField
      aria-label={`Model ${String(number)}`}
      disabled={disabled}
      value={custom ? CUSTOM : model}
      options={[
        { value: "", label: AUTO_LABEL },
        ...listed.map((option) => ({ value: option.id, label: option.label })),
        ...(models === null && model !== "" && !custom
          ? [{ value: model, label: model }]
          : []),
        ...(disabled ? [] : [{ value: CUSTOM, label: "Custom…" }]),
      ]}
      onValueChange={(next) => {
        if (next === CUSTOM) {
          onCustom();
        } else {
          onPick(next);
        }
      }}
    />
  );
}

/**
 * The custom model ID of step `number`, shown while its model picker is on
 * "Custom…". `typing` is the ID being typed, or null for the saved one.
 */
export function CustomModel({
  number,
  provider,
  model,
  typing,
  problem,
  remote = false,
  onType,
  onCommit,
}: {
  readonly number: number;
  readonly provider: api.Provider;
  readonly model: string;
  readonly typing: string | null;
  /** Why the typed ID cannot be used beyond its format, or null. */
  readonly problem: string | null;
  /** Another device changed the model meanwhile. */
  readonly remote?: boolean | undefined;
  readonly onType: (text: string) => void;
  readonly onCommit: (how: "enter" | "blur") => void;
}) {
  const problemId = useId();
  const invalid =
    typing !== null && !MODEL.test(typing.trim()) ? MODEL_PROBLEM : problem;
  const name = PROVIDER_NAMES[provider];
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <Input
        data-custom={number}
        className="max-lg:text-lg"
        aria-label={`Custom model ID ${String(number)}`}
        aria-invalid={invalid !== null}
        aria-describedby={invalid === null ? undefined : problemId}
        value={typing ?? model}
        maxLength={96}
        placeholder={`${name} model ID`}
        autoComplete="off"
        autoCapitalize="none"
        autoCorrect="off"
        spellCheck={false}
        onChange={(event) => {
          onType(event.target.value);
        }}
        // Only the field being typed in commits; a saved ID shown in
        // another row's field must not commit this row's draft.
        onBlur={() => {
          if (typing !== null) onCommit("blur");
        }}
        onKeyDown={(event) => {
          if (event.key === "Enter") {
            event.preventDefault();
            if (typing !== null) onCommit("enter");
          }
        }}
      />
      {invalid !== null ? (
        <span
          id={problemId}
          role="alert"
          className="
            px-1 text-sm text-destructive
            max-lg:text-base
          "
        >
          {invalid}
        </span>
      ) : typing === null ? null : (
        <span
          className="
            px-1 text-sm text-muted-foreground
            max-lg:text-base
          "
        >
          {remote
            ? "Changed on another device. Press Enter to keep yours."
            : `Any model ID ${name} accepts. Saved on Enter or when you leave the field.`}
        </span>
      )}
    </div>
  );
}
