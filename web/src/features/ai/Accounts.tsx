import { ExternalLink } from "lucide-react";
import {
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
  type ReactNode,
  type SubmitEvent,
} from "react";

import { Button, Input, buttonVariants, cn } from "../../ui";
import * as api from "./api";
import { PROVIDER_NAMES, STATUS_NAMES, errorCode } from "./names";

/** How often a waiting sign-in asks the engine whether it finished. */
export const POLL_MS = 2000;
/** A code from a sign-in page: no spaces, bounded. */
const PAGE_CODE = /^\S{1,512}$/u;

type Step =
  "create" | "start" | "poll" | "submit" | "cancel" | "check" | "remove";

const UNAVAILABLE: Readonly<Record<Step, string>> = {
  create: "The engine is unavailable right now. Try again.",
  start: "The sign-in tool is not available on this engine right now.",
  poll: "The engine is unavailable right now. Start the sign-in again.",
  submit: "The engine is unavailable right now. Start the sign-in again.",
  cancel: "The engine is unavailable right now. The sign-in ends by itself.",
  check: "Could not check the account right now. Try again.",
  remove:
    "Could not delete the sign-in files, so the account was kept. Try again.",
};

function message(step: Step, error: unknown): string {
  switch (errorCode(error)) {
    case "invalid":
      if (step === "create") {
        return "Use 1 to 48 letters, digits, spaces, dots, - and _.";
      }
      return step === "submit"
        ? "The code was refused. Copy it again from the sign-in page."
        : "The engine refused this. Reopen Settings and try again.";
    case "conflict":
      if (step === "remove") {
        return "This account is in use. Try again once its replies and sign-in have ended.";
      }
      return step === "start"
        ? "This account is busy with a reply, a check, or another sign-in. Try again shortly."
        : "This sign-in has ended. Start it again.";
    case "forbidden":
      return "Only the device that started this sign-in can continue it.";
    case "limited":
      return "Too many attempts. Wait a moment and try again.";
    default:
      return UNAVAILABLE[step];
  }
}

/** A sign-in this device started; the link and code live only here. */
interface Active {
  account: api.Account;
  login: api.Login;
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

/**
 * The running sign-in of one account: the official link and, for Codex, the
 * device code to enter there; for Claude Code, a masked field for the code
 * the sign-in page shows. Nothing here is stored or sent anywhere else.
 */
function LoginPanel({
  active,
  busy,
  onSubmit,
  onCancel,
}: {
  readonly active: Active;
  readonly busy: boolean;
  readonly onSubmit: (code: string) => void;
  readonly onCancel: () => void;
}) {
  const fieldId = useId();
  const [code, setCode] = useState("");
  const { url, code: deviceCode } = active.login;
  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const entered = code.trim();
    setCode("");
    onSubmit(entered);
  };
  return (
    <div className="flex flex-col gap-2 rounded-md bg-muted p-3">
      <p role="status" className="text-sm text-foreground">
        {url === null
          ? "Starting sign-in…"
          : "Waiting for sign-in. Open the page, sign in there, then come back."}
      </p>
      {url === null ? null : (
        <a
          href={url}
          target="_blank"
          rel="noreferrer noopener"
          referrerPolicy="no-referrer"
          className={cn(buttonVariants({ variant: "outline" }), "self-start")}
        >
          <ExternalLink aria-hidden="true" className="size-4" />
          Open sign-in page
        </a>
      )}
      {deviceCode === null ? null : (
        <p className="text-sm text-foreground">
          Code:{" "}
          <span className="font-mono text-base font-semibold tracking-wide">
            {deviceCode}
          </span>
        </p>
      )}
      {active.account.provider === "claude" && url !== null ? (
        <form noValidate onSubmit={submit} className="flex flex-col gap-2">
          <label htmlFor={fieldId} className="text-sm text-foreground">
            Code from the sign-in page
          </label>
          <div className="flex gap-2">
            <Input
              id={fieldId}
              type="password"
              value={code}
              autoComplete="off"
              autoCapitalize="none"
              autoCorrect="off"
              spellCheck={false}
              disabled={busy}
              onChange={(event) => {
                setCode(event.target.value);
              }}
            />
            <Button type="submit" disabled={busy}>
              Submit code
            </Button>
          </div>
        </form>
      ) : null}
      <Button
        variant="outline"
        size="sm"
        className="self-start"
        onClick={onCancel}
      >
        Cancel sign-in
      </Button>
    </div>
  );
}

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

/**
 * The engine's AI accounts: each one is its own CLI sign-in on the engine.
 * Adding one starts its sign-in at once.
 */
export function Accounts({
  engineKey,
  accounts,
  reload,
}: {
  readonly engineKey: string;
  readonly accounts: readonly api.Account[];
  readonly reload: () => Promise<void>;
}) {
  const labelId = useId();
  const [active, setActive] = useState<Active | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [confirming, setConfirming] = useState<number | null>(null);
  const [provider, setProvider] = useState<api.AccountProvider>("codex");
  const [label, setLabel] = useState("");

  const settle = useCallback(
    (account: api.Account, login: api.Login) => {
      if (login.phase === "waiting") {
        setActive({ account, login });
        return;
      }
      setActive(null);
      if (login.phase === "done") {
        setNote(`${account.label} is signed in.`);
      } else {
        setProblem("Sign-in failed. Try again.");
      }
      void reload();
    },
    [reload],
  );

  // While a sign-in waits, ask the engine again after a short pause. Each
  // answer replaces `active`, which schedules the next question.
  useEffect(() => {
    if (active === null || busy) {
      return;
    }
    const { account } = active;
    let current = true;
    const timer = window.setTimeout(() => {
      api.signIn(engineKey, account.id, "poll").then(
        (login) => {
          if (current) settle(account, login);
        },
        (error: unknown) => {
          if (current) {
            setActive(null);
            setProblem(message("poll", error));
          }
        },
      );
    }, POLL_MS);
    return () => {
      current = false;
      window.clearTimeout(timer);
    };
  }, [engineKey, active, busy, settle]);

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

  const start = (account: api.Account) => {
    setConfirming(null);
    setActive({ account, login: { phase: "waiting", url: null, code: null } });
    act(
      "start",
      api.signIn(engineKey, account.id, "start").then(
        (login) => {
          settle(account, login);
          // A started sign-in drops the account's previous identity.
          if (login.phase === "waiting") void reload();
        },
        (error: unknown) => {
          setActive(null);
          throw error;
        },
      ),
    );
  };

  const add = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const name = label.trim();
    if (!api.LABEL.test(name)) {
      setNote(null);
      setProblem(message("create", new api.RequestError(400, "invalid")));
      return;
    }
    setBusy(true);
    setProblem(null);
    setNote(null);
    api
      .createAccount(engineKey, provider, name)
      .then(async (id) => {
        setLabel("");
        await reload();
        setBusy(false);
        // The sign-in only needs these fields of the new account.
        start({
          id,
          provider,
          label: name,
          status: "unknown",
          lastCheck: null,
          accountLabel: null,
        });
      })
      .catch((error: unknown) => {
        setBusy(false);
        setProblem(message("create", error));
      });
  };

  const busyLogin = active !== null;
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
              className="
                flex flex-col gap-2 rounded-md border border-border p-3
              "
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
                    disabled={busy || busyLogin}
                    onClick={() => {
                      start(account);
                    }}
                  >
                    Sign in
                  </Button>
                  <Button
                    variant="outline"
                    size="sm"
                    aria-label={`Check ${account.label}`}
                    disabled={busy}
                    onClick={() => {
                      act(
                        "check",
                        api
                          .signIn(engineKey, account.id, "check")
                          .then(async (login) => {
                            await reload();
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
                    aria-label={`Remove ${account.label}`}
                    disabled={busy || active?.account.id === account.id}
                    onClick={() => {
                      setConfirming(account.id);
                    }}
                  >
                    Remove
                  </Button>
                </div>
              </div>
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
                          setNote(`${account.label} was removed.`);
                        }),
                    );
                  }}
                />
              ) : null}
              {active?.account.id === account.id ? (
                <LoginPanel
                  active={active}
                  busy={busy}
                  onSubmit={(code) => {
                    if (!PAGE_CODE.test(code)) {
                      setProblem(
                        message("submit", new api.RequestError(400, "invalid")),
                      );
                      return;
                    }
                    act(
                      "submit",
                      api
                        .submitCode(engineKey, account.id, code)
                        .then((login) => {
                          settle(account, login);
                        }),
                    );
                  }}
                  onCancel={() => {
                    setActive(null);
                    act(
                      "cancel",
                      api.signIn(engineKey, account.id, "cancel").then(() => {
                        setNote("Sign-in cancelled.");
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
          disabled={busy}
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
            disabled={busy || busyLogin}
            onChange={(event) => {
              setLabel(event.target.value);
            }}
          />
          <Button type="submit" disabled={busy || busyLogin}>
            Add and sign in
          </Button>
        </div>
        <p className="text-xs text-foreground">
          Each account is its own sign-in on the engine. Its sign-in files stay
          in the engine&apos;s private storage and never in the database.
        </p>
      </form>
    </div>
  );
}
