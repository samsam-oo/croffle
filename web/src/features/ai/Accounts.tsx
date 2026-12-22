import { KeyRound, Plus } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";

import { Button, SettingsGroup, SettingsPage, SettingsSection } from "../../ui";
import { AccountRow, type RowView } from "./AccountRow";
import { AddAccount } from "./AddAccount";
import * as api from "./api";
import { nextLabel } from "./connect";
import { message, type Step } from "./login";
import { LoginDialog } from "./LoginDialog";
import { PROVIDER_NAMES, SIGN_IN_ACTIONS, SIGN_IN_NAMES } from "./names";

/** The page's header, also shown while the accounts load. */
export const ACCOUNTS_PAGE = {
  title: "AI Accounts",
  description:
    "Each account is its own sign-in on the engine. Its files stay in the engine's private storage, never in the database.",
} as const;

/** The search target of the page (the settings item `accounts`). */
const TARGET = "accounts";

const PROVIDERS: readonly api.AccountProvider[] = ["codex", "claude"];

/** A request of an account that failed; `task` runs it again, if it can. */
interface Failed {
  accountId: number;
  step: Step;
  text: string;
  task: (() => Promise<string>) | null;
}

/** The sign-in the dialog runs: an existing account, or a new one. */
interface Signing {
  provider: api.AccountProvider;
  label: string;
  accountId?: number;
}

/** Announces what an action did; the rows show the result themselves. */
function Announcer({ note }: { readonly note: string | null }) {
  return (
    <p role="status" className="sr-only">
      {note}
    </p>
  );
}

function StaleNotice() {
  return (
    <SettingsSection>
      <SettingsGroup>
        <p role="alert" className="px-3 py-2 text-sm text-destructive">
          Could not refresh the AI accounts. Showing the last loaded ones.
        </p>
      </SettingsGroup>
    </SettingsSection>
  );
}

/** No account yet: one tap names a new one and starts its sign-in. */
function EmptyState({
  disabled,
  onStart,
}: {
  readonly disabled: boolean;
  readonly onStart: (provider: api.AccountProvider) => void;
}) {
  return (
    <SettingsSection id={TARGET}>
      <SettingsGroup>
        <div className="flex flex-col items-center gap-3 px-6 py-8 text-center">
          <span
            aria-hidden="true"
            className="
              flex h-12 w-12 items-center justify-center rounded-full
              bg-secondary text-secondary-foreground
            "
          >
            <KeyRound className="size-6" />
          </span>
          <div className="flex flex-col gap-1">
            <p className="text-base font-medium text-foreground">
              No accounts yet.
            </p>
            <p className="text-sm text-muted-foreground">
              Sign in once and your bots can answer with that AI.
            </p>
          </div>
          <div className="flex flex-wrap justify-center gap-2">
            {PROVIDERS.map((provider, index) => (
              <Button
                key={provider}
                variant={index === 0 ? "default" : "secondary"}
                disabled={disabled}
                onClick={() => {
                  onStart(provider);
                }}
              >
                {SIGN_IN_ACTIONS[provider]}
              </Button>
            ))}
          </div>
        </div>
      </SettingsGroup>
    </SettingsSection>
  );
}

/**
 * The AI Accounts page: the engine's CLI accounts grouped by provider. Each
 * one is its own sign-in on the engine; adding one, or signing one in
 * again, opens the shared sign-in dialog. `botId` is the bot the user works
 * with, so a first sign-in can become its default; `onAccountsChanged`
 * tells the app about every change made here; `stale` says the newest
 * refresh failed and the accounts shown are the last loaded ones.
 */
export function Accounts({
  engineKey,
  accounts,
  reload,
  botId,
  onAccountsChanged,
  stale = false,
}: {
  readonly engineKey: string;
  readonly accounts: readonly api.Account[];
  readonly reload: () => Promise<void>;
  readonly botId?: number | undefined;
  readonly onAccountsChanged?: (() => void) | undefined;
  readonly stale?: boolean | undefined;
}) {
  const addButton = useRef<HTMLButtonElement>(null);
  /** A request runs: set at once, so a second commit cannot slip through. */
  const working = useRef(false);
  /** The account just removed, until its row is gone. */
  const removed = useRef<number | null>(null);
  const [signing, setSigning] = useState<Signing | null>(null);
  const [adding, setAdding] = useState(false);
  const [active, setActive] = useState<{
    accountId: number;
    view: Exclude<RowView, null>;
  } | null>(null);
  const [pending, setPending] = useState<{
    accountId: number;
    step: Step;
  } | null>(null);
  const [failure, setFailure] = useState<Failed | null>(null);
  const [note, setNote] = useState<string | null>(null);

  // A removed row took the focus with it: continue at "Add account".
  useLayoutEffect(() => {
    const id = removed.current;
    if (id === null || accounts.some((account) => account.id === id)) {
      return;
    }
    removed.current = null;
    if (
      document.activeElement === null ||
      document.activeElement === document.body
    ) {
      addButton.current?.focus();
    }
  }, [accounts]);

  const changed = () => {
    void reload();
    onAccountsChanged?.();
  };

  const refresh = async () => {
    await reload();
    onAccountsChanged?.();
  };

  /** Closes the row's view, unless the user has moved on meanwhile. */
  const leave = (accountId: number, view: Exclude<RowView, null>) => {
    setActive((current) =>
      current?.accountId === accountId && current.view === view
        ? null
        : current,
    );
  };

  /** Runs one request of an account; a failure offers to run it again. */
  const run = (accountId: number, step: Step, task: () => Promise<string>) => {
    if (working.current) return;
    working.current = true;
    setPending({ accountId, step });
    setFailure(null);
    setNote(null);
    task().then(
      (done) => {
        working.current = false;
        setPending(null);
        setNote(done);
      },
      (error: unknown) => {
        working.current = false;
        setPending(null);
        setFailure({ accountId, step, text: message(step, error), task });
      },
    );
  };

  /** The failure shown at an account, with its retry. */
  const failureOf = (accountId: number) => {
    if (failure?.accountId !== accountId) return null;
    const { step, text, task } = failure;
    return {
      text,
      retry:
        task === null
          ? null
          : () => {
              run(accountId, step, task);
            },
    };
  };

  const sign = (next: Signing) => {
    setActive(null);
    setFailure(null);
    setNote(null);
    setSigning(next);
  };

  const check = (account: api.Account) => {
    run(account.id, "check", async () => {
      const login = await api.signIn(engineKey, account.id, "check");
      await refresh();
      return login.phase === "done"
        ? `${account.label} is signed in.`
        : `${account.label} is signed out.`;
    });
  };

  const rename = (account: api.Account, name: string) => {
    if (working.current) return;
    if (name === account.label) {
      leave(account.id, "rename");
      setFailure(null);
      return;
    }
    if (!api.LABEL.test(name)) {
      setNote(null);
      setFailure({
        accountId: account.id,
        step: "rename",
        text: message("rename", new api.RequestError(400, "invalid")),
        task: null,
      });
      return;
    }
    run(account.id, "rename", async () => {
      await api.renameAccount(engineKey, account.id, name);
      await refresh();
      leave(account.id, "rename");
      return `Renamed to ${name}.`;
    });
  };

  const remove = (account: api.Account) => {
    run(account.id, "remove", async () => {
      await api.removeAccount(engineKey, account.id);
      removed.current = account.id;
      await refresh();
      leave(account.id, "confirm");
      return `${account.label} was removed.`;
    });
  };

  const locked = pending !== null || signing !== null;
  const groups = PROVIDERS.map((provider) => ({
    provider,
    list: accounts.filter((account) => account.provider === provider),
  })).filter((group) => group.list.length > 0);

  return (
    <SettingsPage
      title={ACCOUNTS_PAGE.title}
      description={ACCOUNTS_PAGE.description}
      action={
        <Button
          ref={addButton}
          variant="secondary"
          aria-expanded={adding}
          onClick={() => {
            setAdding((shown) => !shown);
          }}
        >
          <Plus aria-hidden="true" className="size-4" />
          Add account
        </Button>
      }
    >
      <Announcer note={note} />
      {stale ? <StaleNotice /> : null}
      {adding ? (
        <AddAccount
          disabled={signing !== null}
          onCancel={() => {
            setAdding(false);
            addButton.current?.focus();
          }}
          onAdd={(provider, label) => {
            setAdding(false);
            sign({ provider, label });
          }}
        />
      ) : null}
      {groups.length === 0 ? (
        <EmptyState
          disabled={locked}
          onStart={(provider) => {
            sign({ provider, label: nextLabel(provider, accounts) });
          }}
        />
      ) : null}
      {groups.map(({ provider, list }, index) => (
        <SettingsSection
          key={provider}
          id={index === 0 ? TARGET : undefined}
          title={PROVIDER_NAMES[provider]}
          description={`Signs in with a ${SIGN_IN_NAMES[provider]} account.`}
        >
          <SettingsGroup>
            <ul className="flex flex-col">
              {list.map((account) => (
                <li key={account.id}>
                  <AccountRow
                    account={account}
                    view={active?.accountId === account.id ? active.view : null}
                    locked={locked}
                    pending={
                      pending?.accountId === account.id ? pending.step : null
                    }
                    failure={failureOf(account.id)}
                    onView={(view) => {
                      setFailure(null);
                      setActive(
                        view === null ? null : { accountId: account.id, view },
                      );
                    }}
                    onSignIn={() => {
                      sign({
                        provider: account.provider,
                        label: account.label,
                        accountId: account.id,
                      });
                    }}
                    onCheck={() => {
                      check(account);
                    }}
                    onRename={(name) => {
                      rename(account, name);
                    }}
                    onRemove={() => {
                      remove(account);
                    }}
                  />
                </li>
              ))}
            </ul>
          </SettingsGroup>
        </SettingsSection>
      ))}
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
    </SettingsPage>
  );
}
