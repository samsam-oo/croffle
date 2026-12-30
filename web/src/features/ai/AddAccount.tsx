import { useState, type KeyboardEvent } from "react";

import { t, type PlainKey } from "../../i18n";
import {
  Button,
  Input,
  SettingsGroup,
  SettingsRow,
  SettingsSection,
  SettingsSelect,
} from "../../ui";
import * as api from "./api";
import { problemKey } from "./login";
import { PROVIDER_NAMES } from "./names";

const PROVIDERS: readonly api.AccountProvider[] = ["codex", "claude"];

const PROVIDER_OPTIONS = PROVIDERS.map((provider) => ({
  value: provider,
  label: PROVIDER_NAMES[provider],
}));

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
  const [problem, setProblem] = useState<PlainKey | null>(null);

  const add = () => {
    if (disabled) return;
    const name = label.trim();
    if (!api.LABEL.test(name)) {
      setProblem(problemKey("create", new api.RequestError(400, "invalid")));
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
    <SettingsSection title={t("accounts.new")}>
      <SettingsGroup>
        <SettingsRow
          label={t("accounts.new.provider")}
          control={
            <SettingsSelect
              aria-label={t("accounts.new.provider")}
              data-settings-escape=""
              value={provider}
              disabled={disabled}
              onKeyDown={escape}
              options={PROVIDER_OPTIONS}
              onValueChange={(value) => {
                if (isAccountProvider(value)) setProvider(value);
              }}
            />
          }
        />
        <SettingsRow
          label={t("accounts.new.name")}
          description={
            problem === null ? undefined : (
              <span role="alert" className="text-destructive">
                {t(problem)}
              </span>
            )
          }
          control={
            <Input
              aria-label={t("accounts.new.name")}
              aria-invalid={problem !== null}
              data-settings-escape=""
              // On a phone the field fills the line below its label.
              className="max-sm:w-screen"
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
            {t("accounts.cancel")}
          </Button>
          <Button
            data-settings-escape=""
            disabled={disabled}
            onKeyDown={escape}
            onClick={add}
          >
            {t("accounts.new.confirm")}
          </Button>
        </div>
      </SettingsGroup>
    </SettingsSection>
  );
}
