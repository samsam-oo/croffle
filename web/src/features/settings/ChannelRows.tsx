import { useId, useState, type ReactNode, type Ref } from "react";

import { cn, Input, SettingsRow, SettingsSelect, Switch } from "../../ui";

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
  /** Takes the text, or tells why not. */
  readonly onCommit: (typed: string) => string | null;
}) {
  const noteId = useId();
  /** The unsaved text; null while the field shows the saved one. */
  const [draft, setDraft] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const edit = (text: string | null) => {
    setDraft(text);
    setProblem(null);
  };
  const save = () => {
    if (draft === null || disabled) return;
    const refused = draft.trim() === value ? null : onCommit(draft);
    if (refused === null) edit(null);
    else setProblem(refused);
  };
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
          ref={ref}
          aria-label={label}
          aria-invalid={problem !== null}
          aria-describedby={
            problem === null && help === undefined ? undefined : noteId
          }
          data-settings-escape={draft === null ? undefined : ""}
          value={draft ?? value}
          placeholder={placeholder}
          maxLength={maxLength}
          inputMode={numeric ? "numeric" : undefined}
          // On a phone a text field fills the line below its label.
          className={cn(numeric ? "w-20" : "max-sm:w-screen")}
          autoComplete="off"
          autoCapitalize="none"
          autoCorrect="off"
          spellCheck={false}
          enterKeyHint="done"
          disabled={disabled}
          onChange={(event) => {
            edit(event.target.value);
          }}
          onKeyDown={(event) => {
            if (event.nativeEvent.isComposing) return;
            if (event.key === "Enter") {
              event.preventDefault();
              save();
            } else if (event.key === "Escape" && draft !== null) {
              event.preventDefault();
              edit(null);
            }
          }}
          onBlur={save}
        />
      }
    />
  );
}
