import {
  useEffect,
  useId,
  useRef,
  useState,
  type ReactNode,
  type SubmitEvent,
} from "react";

import { Button, Input } from "../../ui";
import * as api from "./api";
import { message, type Step } from "./login";
import { LoginDialog } from "./LoginDialog";
import { PROVIDER_NAMES, STATUS_NAMES } from "./names";

/** The sign-in the dialog runs: an existing account, or a new one. */
interface Signing {
  provider: api.AccountProvider;
  label: string;
  accountId?: number;
}

function Problem({ children }: { readonly children: string | null }) {
  return children === null ? null : (
    <p role="alert" className="text-sm text-destructive">
      {children}
    </p>
  );
}

function ProviderPicker({
  label,
  value,
  options,
  disabled,
  onChange,
}: {
  readonly label: string;
  readonly value: api.Provider;
  readonly options: readonly api.Provider[];
  readonly disabled: boolean;
  readonly onChange: (provider: api.Provider) => void;
}) {
  return (
    <div role="group" aria-label={label} className="flex flex-wrap gap-2">
      {options.map((option) => (
        <Button
          key={option}
          variant={option === value ? "secondary" : "outline"}
          size="sm"
          aria-pressed={option === value}
          disabled={disabled}
          onClick={() => {
            onChange(option);
          }}
        >
          {PROVIDER_NAMES[option]}
        </Button>
      ))}
    </div>
  );
}

export { Problem, ProviderPicker };

function Confirm({
  account,
  busy,
  onRemove,
  onKeep,
}: {
  readonly account: api.Account;
  readonly busy: boolean;
  readonly onRemove: () => void;
  readonly onKeep: () => void;
}) {
  const keep = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    keep.current?.focus();
  }, []);
  return (
    <div className="flex flex-col gap-2 rounded-md bg-muted p-3">
      <p className="text-sm wrap-break-word text-foreground">
        Remove {account.label}? Its sign-in files are deleted from the engine.
      </p>
      <div className="flex flex-wrap gap-2">
        <Button
          variant="destructive"
          size="sm"
          disabled={busy}
          onClick={onRemove}
        >
          Remove account
        </Button>
        <Button ref={keep} variant="outline" size="sm" onClick={onKeep}>
          Keep
        </Button>
      </div>
    </div>
  );
}

function Rename({
  account,
  busy,
  onSave,
  onCancel,
}: {
  readonly account: api.Account;
  readonly busy: boolean;
  readonly onSave: (label: string) => void;
  readonly onCancel: () => void;
}) {
  const fieldId = useId();
  const [label, setLabel] = useState(account.label);
  return (
    <form
      noValidate
      className="flex flex-col gap-2 rounded-md bg-muted p-3"
      onSubmit={(event: SubmitEvent<HTMLFormElement>) => {
        event.preventDefault();
        onSave(label.trim());
      }}
    >
      <label htmlFor={fieldId} className="text-sm text-foreground">
        New name
      </label>
      <Input
        id={fieldId}
        value={label}
        maxLength={48}
        autoComplete="off"
        autoFocus
        disabled={busy}
        onChange={(event) => {
          setLabel(event.target.value);
        }}
      />
      <div className="flex flex-wrap gap-2">
        <Button type="submit" size="sm" disabled={busy}>
          Save name
        </Button>
        <Button variant="outline" size="sm" onClick={onCancel}>
          Cancel
        </Button>
      </div>
    </form>
  );
}

/**
 * The engine's AI accounts: each one is its own CLI sign-in on the engine.
 * Adding one, or signing one in again, opens the shared sign-in dialog.
 * `botId` is the bot the user works with, so a first sign-in can become its
 * default; `onAccountsChanged` tells the app about every change made here.
 */
export function Accounts({
  engineKey,
  accounts,
  reload,
  botId,
  onAccountsChanged,
}: {
  readonly engineKey: string;
  readonly accounts: readonly api.Account[];
  readonly reload: () => Promise<void>;
  readonly botId?: number | undefined;
  readonly onAccountsChanged?: (() => void) | undefined;
}) {
  const labelId = useId();
  const [signing, setSigning] = useState<Signing | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [confirming, setConfirming] = useState<number | null>(null);
  const [renaming, setRenaming] = useState<number | null>(null);
  const [provider, setProvider] = useState<api.AccountProvider>("codex");
  const [label, setLabel] = useState("");

  const changed = () => {
    void reload();
    onAccountsChanged?.();
  };

  const act = (step: Step, call: Promise<void>) => {
    setBusy(true);
    setProblem(null);
    setNote(null);
    call.then(
      () => {
        setBusy(false);
      },
      (error: unknown) => {
        setBusy(false);
        setProblem(message(step, error));
      },
    );
  };

  const sign = (next: Signing) => {
    setConfirming(null);
    setRenaming(null);
    setProblem(null);
    setNote(null);
    setSigning(next);
  };

  const add = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const name = label.trim();
    if (!api.LABEL.test(name)) {
      setNote(null);
      setProblem(message("create", new api.RequestError(400, "invalid")));
      return;
    }
    setLabel("");
    sign({ provider, label: name });
  };

  const rename = (account: api.Account, name: string) => {
    if (!api.LABEL.test(name)) {
      setNote(null);
      setProblem(message("rename", new api.RequestError(400, "invalid")));
      return;
    }
    act(
      "rename",
      api.renameAccount(engineKey, account.id, name).then(async () => {
        setRenaming(null);
        await reload();
        onAccountsChanged?.();
        setNote(`Renamed to ${name}.`);
      }),
    );
  };

  const locked = busy || signing !== null;
  let list: ReactNode;
  if (accounts.length === 0) {
    list = <p className="text-sm text-foreground">No accounts yet.</p>;
  } else {
    list = (
      <ul className="flex flex-col gap-2">
        {accounts.map((account) => (
          <li key={account.id}>
            <div
              role="group"
              aria-label={`Account ${account.label}`}
              className="flex flex-col gap-2 rounded-xl bg-surface-sunken p-3"
            >
              <div className="flex flex-wrap items-center gap-2">
                <div className="mr-auto flex min-w-0 flex-col wrap-break-word">
                  <span className="text-sm font-medium text-foreground">
                    {account.label}
                  </span>
                  <span className="text-xs text-muted-foreground">
                    {PROVIDER_NAMES[account.provider]} ·{" "}
                    {STATUS_NAMES[account.status]}
                    {account.accountLabel === null
                      ? ""
                      : ` · ${account.accountLabel}`}
                  </span>
                </div>
                <div className="flex flex-wrap gap-1">
                  <Button
                    variant="outline"
                    size="sm"
                    aria-label={`Sign in ${account.label}`}
                    disabled={locked}
                    onClick={() => {
                      sign({
                        provider: account.provider,
                        label: account.label,
                        accountId: account.id,
                      });
                    }}
                  >
                    Sign in
                  </Button>
                  <Button
                    variant="outline"
                    size="sm"
                    aria-label={`Check ${account.label}`}
                    disabled={locked}
                    onClick={() => {
                      act(
                        "check",
                        api
                          .signIn(engineKey, account.id, "check")
                          .then(async (login) => {
                            await reload();
                            onAccountsChanged?.();
                            setNote(
                              login.phase === "done"
                                ? `${account.label} is signed in.`
                                : `${account.label} is signed out.`,
                            );
                          }),
                      );
                    }}
                  >
                    Check
                  </Button>
                  <Button
                    variant="outline"
                    size="sm"
                    aria-label={`Rename ${account.label}`}
                    disabled={locked}
                    onClick={() => {
                      setConfirming(null);
                      setRenaming(account.id);
                    }}
                  >
                    Rename
                  </Button>
                  <Button
                    variant="outline"
                    size="sm"
                    aria-label={`Remove ${account.label}`}
                    disabled={locked}
                    onClick={() => {
                      setRenaming(null);
                      setConfirming(account.id);
                    }}
                  >
                    Remove
                  </Button>
                </div>
              </div>
              {renaming === account.id ? (
                <Rename
                  account={account}
                  busy={busy}
                  onCancel={() => {
                    setRenaming(null);
                  }}
                  onSave={(name) => {
                    rename(account, name);
                  }}
                />
              ) : null}
              {confirming === account.id ? (
                <Confirm
                  account={account}
                  busy={busy}
                  onKeep={() => {
                    setConfirming(null);
                  }}
                  onRemove={() => {
                    act(
                      "remove",
                      api
                        .removeAccount(engineKey, account.id)
                        .then(async () => {
                          setConfirming(null);
                          await reload();
                          onAccountsChanged?.();
                          setNote(`${account.label} was removed.`);
                        }),
                    );
                  }}
                />
              ) : null}
            </div>
          </li>
        ))}
      </ul>
    );
  }

  return (
    <div className="flex flex-col gap-3">
      {list}
      <p role="status" className="text-sm text-foreground">
        {note}
      </p>
      <Problem>{problem}</Problem>
      <form noValidate onSubmit={add} className="flex flex-col gap-2">
        <ProviderPicker
          label="Provider of the new account"
          value={provider}
          options={["codex", "claude"]}
          disabled={locked}
          onChange={(next) => {
            if (next !== "echo") setProvider(next);
          }}
        />
        <label htmlFor={labelId} className="text-sm text-foreground">
          Account name
        </label>
        <div className="flex gap-2">
          <Input
            id={labelId}
            value={label}
            maxLength={48}
            autoComplete="off"
            disabled={locked}
            onChange={(event) => {
              setLabel(event.target.value);
            }}
          />
          <Button type="submit" disabled={locked}>
            Add and sign in
          </Button>
        </div>
        <p className="text-xs text-foreground">
          Each account is its own sign-in on the engine. Its sign-in files stay
          in the engine&apos;s private storage and never in the database.
        </p>
      </form>
      {signing === null ? null : (
        <LoginDialog
          engineKey={engineKey}
          botId={botId}
          provider={signing.provider}
          label={signing.label}
          accountId={signing.accountId}
          onChanged={changed}
          onConnected={() => {
            setNote(`${signing.label} is signed in.`);
          }}
          onClose={() => {
            setSigning(null);
            changed();
          }}
        />
      )}
    </div>
  );
}
