import { ChevronDown, Sparkles } from "lucide-react";
import {
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
  type ReactNode,
} from "react";

import type { Bot } from "../connection";
import {
  Button,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "../../ui";
import * as api from "./api";
import { answerText, answering, nextLabel, primary, switchTo } from "./connect";
import { LoginDialog } from "./LoginDialog";
import {
  PROVIDER_NAMES,
  SIGN_IN_ACTIONS,
  SIGN_IN_NAMES,
  errorCode,
} from "./names";

/** The engine's AI accounts and bot choices as the chat sees them. */
export interface AiView {
  /** Null until the first load succeeded. */
  readonly state: api.AiState | null;
  /** Loads again; resolves once the state is at least that fresh. */
  readonly reload: () => Promise<void>;
}

/**
 * Loads the AI state while `enabled`, and again when a setting or an AI run
 * changes (the cursors), the bots change, the page becomes visible again, or
 * `reload` is called. Never per streamed event: the cursors only move on
 * settings, fallback, and failure events.
 */
export function useAiState(
  engineKey: string,
  enabled: boolean,
  revision: bigint,
  runs: bigint,
  bots: readonly Bot[],
): AiView {
  // Tagged with the key it was loaded with: another engine starts empty.
  const [loaded, setLoaded] = useState<{
    key: string;
    state: api.AiState;
  } | null>(null);
  const started = useRef(0);
  /** The newest load whose answer is shown; older answers are dropped. */
  const applied = useRef(0);
  const botIds = bots.map((bot) => bot.id).join(",");

  const reload = useCallback(() => {
    started.current += 1;
    const mine = started.current;
    return api.getAi(engineKey).then(
      (fresh) => {
        if (mine > applied.current) {
          applied.current = mine;
          setLoaded({ key: engineKey, state: fresh });
        }
      },
      () => {
        // The last loaded state stays; the next trigger tries again.
      },
    );
  }, [engineKey]);

  useEffect(() => {
    if (enabled) void reload();
  }, [reload, enabled, revision, runs, botIds]);

  // Accounts change without an event (another device signs one in), so
  // look again whenever the user comes back to the page.
  useEffect(() => {
    if (!enabled) {
      return;
    }
    const visible = () => {
      if (document.visibilityState === "visible") void reload();
    };
    document.addEventListener("visibilitychange", visible);
    return () => {
      document.removeEventListener("visibilitychange", visible);
    };
  }, [reload, enabled]);

  return {
    state: loaded?.key === engineKey ? loaded.state : null,
    reload,
  };
}

/** Re-sign-in and connected-account buttons the card shows at most. */
const CARD_AGAIN = 1;
const CARD_SHORTCUTS = 2;

/** True once the engine has at least one signed-in account. */
export function hasSignedIn(state: api.AiState | null): boolean {
  return (
    state?.accounts.some((account) => account.status === "signed_in") ?? false
  );
}

function switchMessage(error: unknown): string {
  return errorCode(error) === "invalid"
    ? "The engine refused this choice. Check the accounts in Settings → AI engines."
    : "Could not change the AI right now. Try again.";
}

/** A sign-in the chat opened: a new account, or one signing in again. */
interface Login {
  provider: api.AccountProvider;
  label: string;
  accountId?: number;
}

/** A sign-in that finished; `ready` once the state after it is loaded. */
interface Connected extends Login {
  ready: boolean;
}

function Problem({ children }: { readonly children: string | null }) {
  return children === null ? null : (
    <p role="alert" className="text-sm text-destructive">
      {children}
    </p>
  );
}

/** What the chat shows about its bot's AI, one node per place. */
export interface ChatAiParts {
  /** Header control: who answers, quick switch, add another account. */
  readonly status: ReactNode;
  /** The Connect AI card, while no signed-in account answers the bot. */
  readonly card: ReactNode;
  /** The success message after a sign-in, inside the conversation log. */
  readonly notice: ReactNode;
}

/**
 * The AI of one bot's chat: the always-visible status with a quick switch,
 * the Connect AI card, one-tap sign-in through the shared login dialog, and
 * the message after a sign-in. Changes the bot's choice only when the user
 * picks one; a first sign-in may switch the default on the engine, which
 * the reload then shows.
 */
export function useChatAi({
  engineKey,
  bot,
  online,
  ai,
}: {
  readonly engineKey: string;
  readonly bot: Bot;
  readonly online: boolean;
  readonly ai: AiView | undefined;
}): ChatAiParts {
  const cardId = useId();
  const addId = useId();
  const againId = useId();
  const [login, setLogin] = useState<Login | null>(null);
  const [connected, setConnected] = useState<Connected | null>(null);
  const [picking, setPicking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  const state = ai?.state ?? null;
  const choice = state?.bots.find((entry) => entry.botId === bot.id);
  if (ai === undefined || state === null || choice === undefined) {
    return { status: null, card: null, notice: null };
  }
  const { reload } = ai;
  const answer = answering(state, choice);
  const current = answerText(choice, answer);
  const signedIn = state.accounts.filter(
    (account) => account.status === "signed_in",
  );
  const disabled = !online || busy || login !== null;
  // Accounts of the bot's own order that only need to sign in again.
  const again =
    choice.provider === "echo"
      ? []
      : state.accounts.filter(
          (account) =>
            account.provider === choice.provider &&
            account.status !== "signed_in" &&
            (choice.accounts.length === 0 ||
              choice.accounts.includes(account.id)),
        );

  const start = (provider: api.AccountProvider, accountId?: number) => {
    setPicking(false);
    setProblem(null);
    setConnected(null);
    const again = state.accounts.find((account) => account.id === accountId);
    setLogin(
      again === undefined
        ? { provider, label: nextLabel(provider, state.accounts) }
        : { provider, label: again.label, accountId: again.id },
    );
  };

  const choose = (target: api.Account | "echo") => {
    const next = switchTo(state, choice, target);
    if (next === null) {
      setPicking(false);
      return;
    }
    setBusy(true);
    setProblem(null);
    api
      .saveBotAi(engineKey, next)
      .then(reload)
      .then(
        () => {
          setBusy(false);
          setPicking(false);
        },
        (error: unknown) => {
          setBusy(false);
          setProblem(switchMessage(error));
        },
      );
  };

  // The bot's provider first: "add another" most often means one more of it.
  const providers: api.AccountProvider[] =
    choice.provider === "codex" ? ["codex", "claude"] : ["claude", "codex"];

  const dialog =
    login === null ? null : (
      <LoginDialog
        engineKey={engineKey}
        botId={bot.id}
        provider={login.provider}
        label={login.label}
        accountId={login.accountId}
        onChanged={() => {
          void reload();
        }}
        onConnected={() => {
          const done: Connected = { ...login, ready: false };
          setConnected(done);
          void reload().then(() => {
            setConnected((shown) =>
              shown === done ? { ...done, ready: true } : shown,
            );
          });
        }}
        onClose={() => {
          setLogin(null);
          void reload();
        }}
      />
    );

  const status = (
    <>
      <Dialog
        open={picking}
        onOpenChange={(open) => {
          setPicking(open);
          if (open) setProblem(null);
        }}
      >
        <DialogTrigger asChild>
          <Button
            variant="ghost"
            size="sm"
            aria-label={`AI for ${bot.name}: ${current}`}
            className="ml-auto max-w-1/2 min-w-0"
          >
            <Sparkles aria-hidden="true" className="size-4 shrink-0" />
            <span className="truncate">{current}</span>
            <ChevronDown aria-hidden="true" className="size-4 shrink-0" />
          </Button>
        </DialogTrigger>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>AI for {bot.name}</DialogTitle>
            <DialogDescription>
              Choose who answers {bot.name}. Settings → AI engines has models,
              the fallback order, and every account.
            </DialogDescription>
          </DialogHeader>
          <div
            role="group"
            aria-label="Answer with"
            className="flex flex-col gap-2"
          >
            {signedIn.map((account) => (
              <Button
                key={account.id}
                variant="outline"
                aria-pressed={answer?.id === account.id}
                disabled={disabled}
                className="justify-start"
                onClick={() => {
                  choose(account);
                }}
              >
                <span className="truncate">
                  {account.label} · {PROVIDER_NAMES[account.provider]}
                </span>
              </Button>
            ))}
            <Button
              variant="outline"
              aria-pressed={choice.provider === "echo"}
              disabled={disabled}
              className="justify-start"
              onClick={() => {
                choose("echo");
              }}
            >
              {PROVIDER_NAMES.echo}
            </Button>
          </div>
          {again.length === 0 ? null : (
            <section aria-labelledby={againId} className="flex flex-col gap-2">
              <h3 id={againId} className="text-sm font-medium text-foreground">
                Signed out
              </h3>
              <div className="flex flex-wrap gap-2">
                {again.map((account) => (
                  <Button
                    key={account.id}
                    variant="secondary"
                    disabled={disabled}
                    onClick={() => {
                      start(account.provider, account.id);
                    }}
                  >
                    Sign in {account.label} again
                  </Button>
                ))}
              </div>
            </section>
          )}
          <section aria-labelledby={addId} className="flex flex-col gap-2">
            <h3 id={addId} className="text-sm font-medium text-foreground">
              Add another account
            </h3>
            <div className="flex flex-wrap gap-2">
              {providers.map((provider) => (
                <Button
                  key={provider}
                  variant="secondary"
                  disabled={disabled}
                  onClick={() => {
                    start(provider);
                  }}
                >
                  {provider === "claude"
                    ? "Add Claude account"
                    : "Add ChatGPT (Codex) account"}
                </Button>
              ))}
            </div>
          </section>
          <Problem>{problem}</Problem>
        </DialogContent>
      </Dialog>
      {dialog}
    </>
  );

  // The card stays short on a phone: the first few choices, the rest in the
  // header's menu.
  const reauth = again.slice(0, CARD_AGAIN);
  const shortcuts = signedIn.slice(0, CARD_SHORTCUTS);
  const more =
    again.length > reauth.length || signedIn.length > shortcuts.length;
  const card =
    choice.provider !== "echo" && primary(state, choice) !== null ? null : (
      <section
        aria-labelledby={cardId}
        className="flex flex-col gap-3 rounded-2xl bg-surface p-4"
      >
        <div className="flex flex-col gap-1">
          <h3 id={cardId} className="text-base font-semibold text-foreground">
            Connect AI
          </h3>
          <p className="text-sm text-muted-foreground">
            {choice.provider === "echo"
              ? `${bot.name} only echoes your messages until an AI is connected. Sign in with Claude or ChatGPT; the sign-in runs on the engine.`
              : `No signed-in ${PROVIDER_NAMES[choice.provider]} account answers ${bot.name} yet.${
                  answer === null
                    ? ""
                    : ` For now ${answer.label} answers as a fallback.`
                }`}
          </p>
        </div>
        <div className="flex flex-wrap gap-2">
          {providers.map((provider) => (
            <Button
              key={provider}
              disabled={disabled}
              onClick={() => {
                start(provider);
              }}
            >
              {SIGN_IN_ACTIONS[provider]}
            </Button>
          ))}
          {reauth.map((account) => (
            <Button
              key={account.id}
              variant="secondary"
              disabled={disabled}
              onClick={() => {
                start(account.provider, account.id);
              }}
            >
              Sign in {account.label} again
            </Button>
          ))}
        </div>
        {shortcuts.length === 0 && !more ? null : (
          <div className="flex flex-col gap-2">
            {shortcuts.length === 0 ? null : (
              <p className="text-sm text-muted-foreground">
                Or use a connected account:
              </p>
            )}
            <div className="flex flex-wrap gap-2">
              {shortcuts.map((account) => (
                <Button
                  key={account.id}
                  variant="secondary"
                  disabled={disabled}
                  onClick={() => {
                    choose(account);
                  }}
                >
                  Use {account.label}
                </Button>
              ))}
              {more ? (
                <Button
                  variant="ghost"
                  disabled={disabled}
                  onClick={() => {
                    setProblem(null);
                    setPicking(true);
                  }}
                >
                  More accounts
                </Button>
              ) : null}
            </div>
          </div>
        )}
        {picking ? null : <Problem>{problem}</Problem>}
      </section>
    );

  let notice: ReactNode = null;
  if (connected !== null) {
    const account = state.accounts.findLast((entry) =>
      connected.accountId === undefined
        ? entry.provider === connected.provider &&
          entry.label === connected.label
        : entry.id === connected.accountId,
    );
    let detail: ReactNode = null;
    if (connected.ready && account !== undefined) {
      detail =
        answer?.id === account.id ? (
          <p className="text-sm text-muted-foreground">
            {bot.name} now answers with {account.label}.
          </p>
        ) : (
          <>
            <p className="text-sm text-muted-foreground">
              {bot.name} keeps its saved AI: {current}.
            </p>
            <Button
              variant="secondary"
              size="sm"
              className="self-start"
              disabled={disabled}
              onClick={() => {
                choose(account);
              }}
            >
              Use {account.label} for {bot.name}
            </Button>
          </>
        );
    }
    notice = (
      <div
        role="status"
        className="
          mt-5 flex flex-col gap-2 self-center rounded-2xl bg-surface px-4 py-3
        "
      >
        <p className="text-sm font-medium text-foreground">
          {SIGN_IN_NAMES[connected.provider]} is connected.
        </p>
        {detail}
        {card === null && !picking ? <Problem>{problem}</Problem> : null}
        <Button
          variant="ghost"
          size="sm"
          className="self-start"
          onClick={() => {
            setConnected(null);
          }}
        >
          Dismiss
        </Button>
      </div>
    );
  }

  return { status, card, notice };
}
