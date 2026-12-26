import { KeyRound, Plus } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";

import { Button, SettingsGroup, SettingsPage, SettingsSection } from "../../ui";
import { useSettingsDetail } from "../settings/detailRoute";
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
 * again, opens the shared sign-in dialog. The address names the account whose
 * actions or name field are open, or the form for a new one, but never a
 * sign-in or a removal to confirm. `botId` is the bot the user works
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
  const { id: openId, view: openView, show } = useSettingsDetail("ai-accounts");
  /** The ID of the account the address opens, which may not exist. */
  const openAccount = openId === "new" ? null : openId;
  /** The form for a new account shows, also beside a row opened since. */
  const [adding, setAdding] = useState(openId === "new");
  /** `adding` as it is now, for requests that end late. */
  const formOpen = useRef(adding);
  /** The open account's removal waits for its confirmation. */
  const [confirming, setConfirming] = useState(false);
  const [pending, setPending] = useState<{
    accountId: number;
    step: Step;
  } | null>(null);
  const [failure, setFailure] = useState<Failed | null>(null);
  const [note, setNote] = useState<string | null>(null);

  /** What the address opened last, and the accounts known at that moment. */
  const [arrival, setArrival] = useState({ openId, openView, accounts });
  if (arrival.openId !== openId || arrival.openView !== openView) {
    // Back and Forward must not bring a question or a failure with them.
    setArrival({ openId, openView, accounts });
    setConfirming(false);
    setFailure(null);
    // A row keeps the form, and what was typed in it; the bare page does not.
    setAdding(openId === "new" || (openId !== null && adding));
  }

  useLayoutEffect(() => {
    formOpen.current = adding;
  }, [adding]);

  // An address may name an account added elsewhere since the last load, so
  // only accounts loaded after it was opened tell that there is none.
  const missing =
    openAccount !== null &&
    !accounts.some((account) => String(account.id) === openAccount);
  const reloaded = accounts !== arrival.accounts;
  useEffect(() => {
    if (!missing) return;
    if (reloaded) {
      show(adding ? "new" : null, null, "replace");
    } else {
      void reload();
    }
  }, [missing, reloaded, reload, show, adding]);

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

  /** What the row of an account shows besides itself. */
  const viewOf = (account: api.Account): RowView => {
    if (String(account.id) !== openAccount) return null;
    if (confirming) return "confirm";
    return openView === "edit" ? "rename" : "actions";
  };

  /**
   * Closes the open row, back to the form if it still shows. `show` does
   * nothing once the user has moved on; `replace` keeps Back from returning
   * to a finished task.
   */
  const closeRow = (mode: "push" | "replace") => {
    show(formOpen.current ? "new" : null, null, mode);
  };

  /** Closes the form for a new account; a row opened beside it stays. */
  const closeForm = (mode: "push" | "replace") => {
    formOpen.current = false;
    setAdding(false);
    if (openAccount === null) show(null, null, mode);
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
    if (openAccount !== null) closeRow("push");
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
      closeRow("replace");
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
      closeRow("replace");
      return `Renamed to ${name}.`;
    });
  };

  const remove = (account: api.Account) => {
    run(account.id, "remove", async () => {
      await api.removeAccount(engineKey, account.id);
      removed.current = account.id;
      await refresh();
      closeRow("replace");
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
            if (adding) {
              closeForm("push");
            } else {
              show("new");
            }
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
            closeForm("push");
            addButton.current?.focus();
          }}
          onAdd={(provider, label) => {
            closeForm("replace");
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
                    view={viewOf(account)}
                    locked={locked}
                    pending={
                      pending?.accountId === account.id ? pending.step : null
                    }
                    failure={failureOf(account.id)}
                    onView={(view) => {
                      setFailure(null);
                      setConfirming(view === "confirm");
                      if (view === null) {
                        closeRow("push");
                      } else {
                        show(
                          String(account.id),
                          view === "rename" ? "edit" : null,
                        );
                      }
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
