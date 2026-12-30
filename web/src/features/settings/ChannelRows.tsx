import {
  useId,
  useState,
  type ComponentProps,
  type ReactNode,
  type Ref,
} from "react";

import { t } from "../../i18n";
import { cn, Input, SettingsRow, SettingsSelect, Switch } from "../../ui";
import { MAX_RATE, MAX_RATE_MINUTES } from "./channels";

/** The values a select offers, each with its text. */
export type Choices<T> = readonly (readonly [T, string])[];

/** `values` and the current one, in order, each with its text. */
export function numberChoices(
  values: readonly number[],
  current: number,
  text: (value: number) => string,
): Choices<number> {
  return [...new Set([...values, current])]
    .sort((a, b) => a - b)
    .map((value) => [value, text(value)]);
}

export function SwitchRow({
  label,
  description,
  checked,
  disabled,
  onChange,
}: {
  readonly label: string;
  readonly description?: ReactNode;
  readonly checked: boolean;
  readonly disabled: boolean;
  readonly onChange: (checked: boolean) => void;
}) {
  return (
    <SettingsRow
      label={label}
      description={description}
      control={
        <Switch
          label={label}
          checked={checked}
          disabled={disabled}
          onCheckedChange={onChange}
        />
      }
    />
  );
}

/**
 * One choice of a few; `unset` names a current value none of them is, and
 * `action` goes beside it.
 */
export function ChoiceRow<T extends string | number>({
  label,
  description,
  value,
  choices,
  unset,
  action,
  disabled,
  onChange,
}: {
  readonly label: string;
  readonly description?: ReactNode;
  readonly value: T | null;
  readonly choices: Choices<T>;
  readonly unset?: string;
  readonly action?: ReactNode;
  readonly disabled: boolean;
  readonly onChange: (value: T) => void;
}) {
  return (
    <SettingsRow
      label={label}
      description={description}
      control={
        <span
          className="
            flex max-w-full min-w-0 items-center justify-end gap-2
            max-sm:flex-wrap
          "
        >
          <SettingsSelect
            aria-label={label}
            value={value ?? ""}
            options={[
              ...choices.map(([choice, text]) => ({
                value: choice,
                label: text,
              })),
              ...(value === null
                ? [{ value: "", label: unset ?? "", disabled: true }]
                : []),
            ]}
            disabled={disabled}
            onValueChange={(next) => {
              const picked = choices.find(
                ([choice]) => String(choice) === next,
              );
              if (picked !== undefined) onChange(picked[0]);
            }}
          />
          {action}
        </span>
      }
    />
  );
}

/** Takes the text of a field, or tells why not, worded when it is shown. */
type Commit = (typed: string) => (() => string) | null;

/**
 * What a field saved on Enter or when focus leaves it needs: the props of its
 * `Input`, and why its text was refused. Escape drops what was typed. Refused
 * text stays until it is typed over, or another value is saved elsewhere.
 */
function useCommitField(value: string, disabled: boolean, onCommit: Commit) {
  /** The unsaved text; null while the field shows the saved one. */
  const [draft, setDraft] = useState<string | null>(null);
  const [problem, setProblem] = useState<(() => string) | null>(null);
  const [seen, setSeen] = useState(value);
  const edit = (text: string | null) => {
    setDraft(text);
    setProblem(null);
  };
  if (seen !== value) {
    setSeen(value);
    if (problem !== null) edit(null);
  }
  const save = () => {
    if (draft === null || disabled) return;
    const refused = draft.trim() === value ? null : onCommit(draft);
    if (refused === null) edit(null);
    else setProblem(() => refused);
  };
  const field = {
    "aria-invalid": problem !== null,
    "data-settings-escape": draft === null ? undefined : "",
    value: draft ?? value,
    autoComplete: "off",
    autoCapitalize: "none",
    autoCorrect: "off",
    spellCheck: false,
    enterKeyHint: "done",
    disabled,
    onChange: (event) => {
      edit(event.target.value);
    },
    onKeyDown: (event) => {
      if (event.nativeEvent.isComposing) return;
      if (event.key === "Enter") {
        event.preventDefault();
        save();
      } else if (event.key === "Escape" && draft !== null) {
        event.preventDefault();
        edit(null);
      }
    },
    onBlur: save,
  } satisfies ComponentProps<typeof Input> & {
    readonly "data-settings-escape": string | undefined;
  };
  return { field, problem: problem?.() ?? null };
}

/**
 * A short text, saved on Enter or when focus leaves it; Escape drops what
 * was typed. Refused text stays in the field with the reason under the label.
 * A `numeric` one is a number of a few digits: narrow, so that the label keeps
 * the room, with the number keyboard on phones.
 */
export function TextRow({
  ref,
  label,
  help,
  value,
  placeholder,
  maxLength,
  numeric = false,
  disabled,
  onCommit,
}: {
  readonly ref?: Ref<HTMLInputElement>;
  readonly label: string;
  readonly help?: string;
  readonly value: string;
  readonly placeholder: string;
  readonly maxLength: number;
  readonly numeric?: boolean;
  readonly disabled: boolean;
  readonly onCommit: Commit;
}) {
  const noteId = useId();
  const { field, problem } = useCommitField(value, disabled, onCommit);
  return (
    <SettingsRow
      label={label}
      description={
        problem !== null ? (
          <span id={noteId} role="alert" className="text-destructive">
            {problem}
          </span>
        ) : help === undefined ? undefined : (
          <span id={noteId}>{help}</span>
        )
      }
      control={
        <Input
          {...field}
          ref={ref}
          aria-label={label}
          aria-describedby={
            problem === null && help === undefined ? undefined : noteId
          }
          placeholder={placeholder}
          maxLength={maxLength}
          inputMode={numeric ? "numeric" : undefined}
          // On a phone a text field fills the line below its label.
          className={cn(numeric ? "w-20" : "max-sm:w-screen")}
        />
      }
    />
  );
}

/** Takes a whole number from 1 to `max`, or tells what to enter. */
function countCommit(max: number, onChange: (count: number) => void): Commit {
  return (typed) => {
    const count = /^\s*\d+\s*$/u.test(typed) ? Number(typed) : 0;
    if (count < 1 || count > max) {
      return () => t("channels.limit.range", { max: String(max) });
    }
    onChange(count);
    return null;
  };
}

/** "[20] messages every [1] minute", under the choice of a limit. */
function LimitFields({
  label,
  rate,
  minutes,
  onChange,
}: {
  readonly label: string;
  readonly rate: number;
  readonly minutes: number;
  readonly onChange: (rate: number, minutes: number) => void;
}) {
  const noteId = useId();
  const messages = useCommitField(
    String(rate),
    false,
    countCommit(MAX_RATE, (count) => {
      onChange(count, minutes);
    }),
  );
  const span = useCommitField(
    String(minutes),
    false,
    countCommit(MAX_RATE_MINUTES, (count) => {
      onChange(rate, count);
    }),
  );
  const problem = messages.problem ?? span.problem;
  return (
    <div className="flex flex-col items-end gap-1 px-3 pb-2">
      <div
        className="
          flex max-w-full items-center gap-2 text-base text-muted-foreground
        "
      >
        <Input
          {...messages.field}
          aria-label={t("channels.limit.messages", { label })}
          aria-describedby={messages.problem === null ? undefined : noteId}
          inputMode="numeric"
          className="w-16 px-2"
        />
        <span>
          {t("channels.limit.every", { count: Number(messages.field.value) })}
        </span>
        <Input
          {...span.field}
          aria-label={t("channels.limit.minutes", { label })}
          aria-describedby={span.problem === null ? undefined : noteId}
          inputMode="numeric"
          className="w-16 px-2"
        />
        <span>
          {t("channels.limit.unit", { count: Number(span.field.value) })}
        </span>
      </div>
      {problem === null ? null : (
        <p id={noteId} role="alert" className="text-sm text-destructive">
          {problem}
        </p>
      )}
    </div>
  );
}

/**
 * How many messages are handled in how many minutes, or no limit, which is a
 * `rate` of 0. The minutes stay for the next limit, which starts at `start`.
 */
export function RateRow({
  label,
  rate,
  minutes,
  start,
  onChange,
}: {
  readonly label: string;
  readonly rate: number;
  readonly minutes: number;
  readonly start: number;
  readonly onChange: (rate: number, minutes: number) => void;
}) {
  return (
    <>
      <ChoiceRow
        label={label}
        value={rate === 0 ? "none" : "limited"}
        choices={[
          ["none", t("channels.limit.none")],
          ["limited", t("channels.limit.limited")],
        ]}
        disabled={false}
        onChange={(choice) => {
          onChange(choice === "none" ? 0 : start, minutes);
        }}
      />
      {rate === 0 ? null : (
        <LimitFields
          label={label}
          rate={rate}
          minutes={minutes}
          onChange={onChange}
        />
      )}
    </>
  );
}
