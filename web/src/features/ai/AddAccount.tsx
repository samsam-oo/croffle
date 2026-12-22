import { useState, type KeyboardEvent } from "react";

import {
  Button,
  Input,
  SettingsGroup,
  SettingsRow,
  SettingsSection,
  SettingsSelect,
} from "../../ui";
import * as api from "./api";
import { message } from "./login";
import { PROVIDER_NAMES } from "./names";

const PROVIDERS: readonly api.AccountProvider[] = ["codex", "claude"];

function isAccountProvider(value: string): value is api.AccountProvider {
  return PROVIDERS.some((provider) => provider === value);
}

/**
 * A new account with a name of the user's choice: "Add and sign in" (or
 * Enter in the name) opens the sign-in, Escape or Cancel closes the form.
 */
export function AddAccount({
  disabled,
  onAdd,
  onCancel,
}: {
  /** A sign-in runs: the form waits. */
  readonly disabled: boolean;
  readonly onAdd: (provider: api.AccountProvider, label: string) => void;
  readonly onCancel: () => void;
}) {
  const [provider, setProvider] = useState<api.AccountProvider>("codex");
  const [label, setLabel] = useState("");
  const [problem, setProblem] = useState<string | null>(null);

  const add = () => {
    if (disabled) return;
    const name = label.trim();
    if (!api.LABEL.test(name)) {
      setProblem(message("create", new api.RequestError(400, "invalid")));
      return;
    }
    onAdd(provider, name);
  };

  const escape = (event: KeyboardEvent) => {
    if (event.key === "Escape") {
      event.preventDefault();
      onCancel();
    }
  };

  return (
    <SettingsSection
      title="New account"
      description="Name the account, then sign in on the provider's page."
    >
      <SettingsGroup>
        <SettingsRow
          label="Provider"
          control={
            <SettingsSelect
              aria-label="Provider"
              data-settings-escape=""
              value={provider}
              disabled={disabled}
              onKeyDown={escape}
              onChange={(event) => {
                if (isAccountProvider(event.target.value)) {
                  setProvider(event.target.value);
                }
              }}
            >
              {PROVIDERS.map((option) => (
                <option key={option} value={option}>
                  {PROVIDER_NAMES[option]}
                </option>
              ))}
            </SettingsSelect>
          }
        />
        <SettingsRow
          label="Account name"
          description={
            problem === null ? (
              "Each account is its own sign-in on the engine."
            ) : (
              <span role="alert" className="text-destructive">
                {problem}
              </span>
            )
          }
          control={
            <Input
              aria-label="Account name"
              aria-invalid={problem !== null}
              data-settings-escape=""
              value={label}
              maxLength={48}
              autoComplete="off"
              enterKeyHint="go"
              autoFocus
              disabled={disabled}
              onKeyDown={(event) => {
                if (event.key === "Enter") {
                  event.preventDefault();
                  add();
                } else {
                  escape(event);
                }
              }}
              onChange={(event) => {
                setLabel(event.target.value);
                setProblem(null);
              }}
            />
          }
        />
        <div className="flex flex-wrap justify-end gap-2 px-3 py-2">
          <Button
            variant="outline"
            data-settings-escape=""
            onKeyDown={escape}
            onClick={onCancel}
          >
            Cancel
          </Button>
          <Button
            data-settings-escape=""
            disabled={disabled}
            onKeyDown={escape}
            onClick={add}
          >
            Add and sign in
          </Button>
        </div>
      </SettingsGroup>
    </SettingsSection>
  );
}
