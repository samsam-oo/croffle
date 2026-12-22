import { Plus } from "lucide-react";
import {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { BotAvatar } from "../bots/BotAvatar";
import type { Bot, ModelOverride } from "../connection";
import { Button, cn, Dialog } from "../../ui";
import * as api from "./api";
import {
  ChatModelPicker,
  chatBase,
  chatChoice,
  chatOverride,
  type ChatModels,
} from "./ChatAiModel";
import { ChatAiPicker } from "./ChatAiPicker";
import {
  answering,
  botProvider,
  nextLabel,
  orderAccounts,
  primary,
  switchTo,
} from "./connect";
import { LoginDialog } from "./LoginDialog";
import { useModels } from "./models";
import { PROVIDER_NAMES, SIGN_IN_ACTIONS, errorCode } from "./names";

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

/** No accounts yet: one shared list, so the models hook sees no change. */
const NO_ACCOUNTS: readonly api.Account[] = [];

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
    ? "This account can't answer right now. Check it in Settings → AI Accounts."
    : "Could not change the AI right now. Try again.";
}

/** An account as the card names it: "Work · Codex". */
function accountName(account: api.Account): string {
  return `${account.label} · ${PROVIDER_NAMES[account.provider]}`;
}

/** One button of the Connect AI card. */
interface CardAction {
  readonly key: string;
  /** The full action, also the accessible name. */
  readonly text: string;
  /** What a quiet "New account" button shows instead of `text`. */
  readonly short?: string;
  readonly run: () => void;
}

/** A new account's provider under the card's "New account". */
const NEW_ACCOUNT_NAMES: Readonly<Record<api.AccountProvider, string>> = {
  claude: "Claude",
  codex: "ChatGPT (Codex)",
};

/**
 * The Connect AI card: one prompt, then its actions by weight, so the next
 * step reads at a glance. `main` is the one task (filled), `others` the
 * remaining signed-in accounts (tonal), `add` new sign-ins that are not the
 * task (quiet, last, one short row marked "New account" with a plus, so they
 * read as adding an account rather than reconnecting one). Long names wrap
 * instead of hiding the provider at their end. An empty chat centers it
 * with room to spare; with messages it stays a compact block above the log.
 */
function ConnectCard({
  id,
  bot,
  empty,
  prompt,
  main,
  others,
  add,
  more,
  disabled,
  problem,
}: {
  readonly id: string;
  readonly bot: string;
  readonly empty: boolean;
  readonly prompt: string;
  readonly main: readonly CardAction[];
  readonly others: readonly CardAction[];
  readonly add: readonly CardAction[];
  /** Opens the full list of accounts, when the card shows only some. */
  readonly more: (() => void) | null;
  readonly disabled: boolean;
  readonly problem: string | null;
}) {
  const button = (
    action: CardAction,
    variant: "default" | "secondary",
    size: "md" | "sm",
    wide: string,
  ) => (
    <Button
      key={action.key}
      variant={variant}
      size={size}
      disabled={disabled}
      className={cn("max-w-full min-w-0 py-1", wide)}
      onClick={action.run}
    >
      <span className="min-w-0 text-center wrap-break-word whitespace-normal">
        {action.text}
      </span>
    </Button>
  );
  // Stacked full width in an empty chat; filling their row on a phone.
  const wide = empty ? "w-full" : "max-sm:grow";
  // Wrapped choices fill their row on a phone instead of ragged widths.
  const fill = "max-sm:grow";
  // It ends the account buttons it extends: the task's, or the others'.
  const inMain = others.length === 0;
  const moreButton =
    more === null ? null : (
      <Button
        variant="ghost"
        size={inMain ? "md" : "sm"}
        disabled={disabled}
        className={cn(inMain ? wide : fill)}
        onClick={more}
      >
        More accounts
      </Button>
    );
  const newId = `${id}-new`;
  const actions = (
    <>
      <div
        role="group"
        aria-label="Next step"
        className={cn(
          empty
            ? "flex w-full flex-col gap-2"
            : "flex max-w-full flex-wrap gap-2",
        )}
      >
        {main.map((action) => button(action, "default", "md", wide))}
        {inMain ? moreButton : null}
      </div>
      {inMain ? null : (
        <div
          role="group"
          aria-label="Other accounts"
          className={cn(
            "flex max-w-full flex-wrap gap-2",
            empty && "justify-center",
          )}
        >
          {others.map((action) => button(action, "secondary", "sm", fill))}
          {moreButton}
        </div>
      )}
      {add.length === 0 ? null : (
        <div
          role="group"
          aria-labelledby={newId}
          className={cn(
            "flex max-w-full flex-wrap items-center gap-x-1",
            empty && "justify-center",
          )}
        >
          <span id={newId} className="mr-1 text-xs text-muted-foreground">
            New account
          </span>
          {/* The pair wraps as a unit under the label on a narrow screen. */}
          <div
            className={cn(
              "flex max-w-full min-w-0 flex-wrap gap-1",
              empty && "justify-center",
            )}
          >
            {add.map((action) => (
              <Button
                key={action.key}
                variant="ghost"
                size="sm"
                disabled={disabled}
                aria-label={action.text}
                className="max-w-full min-w-0 px-2 py-1"
                onClick={action.run}
              >
                <Plus aria-hidden="true" className="size-4 shrink-0" />
                <span className="min-w-0 wrap-break-word whitespace-normal">
                  {action.short ?? action.text}
                </span>
              </Button>
            ))}
          </div>
        </div>
      )}
    </>
  );
  return empty ? (
    <section
      aria-labelledby={id}
      className="
        mx-auto flex w-full pairing-width flex-col items-center gap-4
        text-center
      "
    >
      <div className="mb-2 flex max-w-full flex-col items-center gap-3">
        <BotAvatar name={bot} size="lg" />
        <div className="flex max-w-full flex-col gap-1">
          <h3 id={id} className="text-xl font-semibold text-foreground">
            Connect AI
          </h3>
          <p className="text-sm wrap-break-word text-muted-foreground">
            {prompt}
          </p>
        </div>
      </div>
      {actions}
      <Problem>{problem}</Problem>
    </section>
  ) : (
    <section
      aria-labelledby={id}
      className="flex flex-col gap-2 rounded-2xl bg-surface px-4 py-3"
    >
      <div className="flex flex-col gap-0.5">
        <h3 id={id} className="text-sm font-semibold text-foreground">
          Connect AI
        </h3>
        <p className="text-sm wrap-break-word text-muted-foreground">
          {prompt}
        </p>
      </div>
      {actions}
      <Problem>{problem}</Problem>
    </section>
  );
}

/** A sign-in the chat opened: a new account, or one signing in again. */
interface Login {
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

/** What the chat shows about its bot's AI, one node per place. */
export interface ChatAiParts {
  /**
   * The full account list the card's "More accounts" opens and the sign-in
   * dialog. Both portal out and have no trigger of their own, so the chat
   * mounts them anywhere outside its header.
   */
  readonly dialogs: ReactNode;
  /** The Connect AI card, while no signed-in account answers the bot. */
  readonly card: ReactNode;
  /**
   * Account, model, effort, and Fast under the message field, once a
   * signed-in account answers the bot.
   */
  readonly model: ReactNode;
  /** What this chat's messages ask for instead of the saved order. */
  readonly override: ModelOverride | undefined;
}

/**
 * The AI of one bot's chat: the Connect AI card with its full account list,
 * one-tap sign-in through the shared login dialog, and the per-chat
 * account, model, effort, and Fast under the message field. Only the card's
 * (and its list's) "Use" changes the bot's saved choice; a first sign-in may
 * set the provider on the engine, which the reload then shows. What is
 * picked under the message field, or signed in from there, is never saved:
 * it applies to this chat only.
 */
export function useChatAi({
  engineKey,
  bot,
  online,
  ai,
  models,
  empty,
}: {
  readonly engineKey: string;
  readonly bot: Bot;
  readonly online: boolean;
  readonly ai: AiView | undefined;
  /** This page's per-chat picks; without them the chat shows no picker. */
  readonly models: ChatModels | undefined;
  /** The conversation has no messages: the card takes the empty log's place. */
  readonly empty: boolean;
}): ChatAiParts {
  const cardId = useId();
  const [login, setLogin] = useState<Login | null>(null);
  // The last sign-in this chat finished, so the card offers its account
  // first.
  const [connected, setConnected] = useState<Login | null>(null);
  const [picking, setPicking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  const state = ai?.state ?? null;
  const choice = state?.bots.find((entry) => entry.botId === bot.id);
  // The saved account that answers first, with its step: what the chat
  // follows by default. Without one (not connected, or nothing signed in)
  // the card shows and there is no picker.
  const base =
    state === null || choice === undefined ? null : chatBase(state, choice);
  const pick = base === null ? undefined : models?.get(bot);
  // The models of the account the chat answers with: the picked one, else
  // the default. Never another account's, so nothing unlisted is sent.
  const catalog = useModels(
    engineKey,
    state?.accounts ?? NO_ACCOUNTS,
    pick?.provider ?? base?.account.provider ?? null,
    pick?.accountId ?? base?.account.id ?? null,
  );

  // Neither the full list nor a sign-in has a trigger of its own, so focus
  // goes back to where it was when the first of them opened, if it got lost.
  const opener = useRef<HTMLElement | null>(null);
  const overlay = picking || login !== null;
  useLayoutEffect(() => {
    const active = document.activeElement;
    if (overlay) {
      opener.current =
        active instanceof HTMLElement && active !== document.body
          ? active
          : null;
      return;
    }
    const back = opener.current;
    opener.current = null;
    const lost = active === null || active === document.body;
    if (lost && back?.isConnected === true) {
      back.focus();
    }
  }, [overlay]);

  if (ai === undefined || state === null || choice === undefined) {
    return {
      dialogs: null,
      card: null,
      model: null,
      override: undefined,
    };
  }
  const { reload } = ai;
  const provider = botProvider(choice);
  const answer = answering(state, choice);
  const signedIn = state.accounts.filter(
    (account) => account.status === "signed_in",
  );
  const disabled = !online || busy || login !== null;
  // Accounts of the bot's own provider in its order that only need to sign
  // in again.
  const again = orderAccounts(state, choice).filter(
    (account) =>
      account.provider === provider && account.status !== "signed_in",
  );

  const start = (option: api.AccountProvider, accountId?: number) => {
    setPicking(false);
    setProblem(null);
    setConnected(null);
    const again = state.accounts.find((account) => account.id === accountId);
    setLogin(
      again === undefined
        ? { provider: option, label: nextLabel(option, state.accounts) }
        : { provider: option, label: again.label, accountId: again.id },
    );
  };

  const choose = (target: api.Account) => {
    const next = switchTo(state, choice, target);
    if (next === null) {
      setPicking(false);
      return;
    }
    // Every configured step stays, so a full order cannot take one more.
    if (next.steps.length > api.MAX_STEPS) {
      setProblem(
        `${bot.name}'s model order is full (${String(api.MAX_STEPS)} models). Remove one in Settings → Model order first.`,
      );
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
    provider === "codex" ? ["codex", "claude"] : ["claude", "codex"];

  const signInDialog =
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
          setConnected(login);
          void reload();
        }}
        onClose={() => {
          setLogin(null);
          void reload();
        }}
      />
    );

  const own = primary(state, choice);

  // Opened only from the card's "More accounts"; choosing there saves.
  const dialogs = (
    <>
      <Dialog
        open={picking}
        onOpenChange={(open) => {
          setPicking(open);
          if (open) setProblem(null);
        }}
      >
        <ChatAiPicker
          botName={bot.name}
          signedIn={signedIn}
          again={again}
          currentId={answer?.id}
          providers={providers}
          disabled={disabled}
          problem={problem}
          onChoose={choose}
          onStart={start}
        />
      </Dialog>
      {signInDialog}
    </>
  );

  // The account a finished sign-in from this chat added or signed in again.
  const fresh =
    connected === null
      ? undefined
      : state.accounts.findLast((entry) =>
          connected.accountId === undefined
            ? entry.provider === connected.provider &&
              entry.label === connected.label
            : entry.id === connected.accountId,
        );

  // One task leads, chosen in this order: sign the bot's own account in
  // again, pick a signed-in account while nothing answers, or sign in. The
  // card stays short on a phone; the rest is in its "More accounts" list.
  // It never picks for the user.
  let card: ReactNode = null;
  if (provider === null || own === null) {
    // Using the account that answers already would change nothing. One
    // just signed in from here leads, so the card offers it first.
    const ready = signedIn
      .filter((account) => account.id !== answer?.id)
      .sort((a, b) => Number(b.id === fresh?.id) - Number(a.id === fresh?.id));
    const use: CardAction[] = ready.slice(0, CARD_SHORTCUTS).map((account) => ({
      key: `use-${String(account.id)}`,
      text: `Use ${accountName(account)}`,
      run: () => {
        choose(account);
      },
    }));
    const signIn = (option: api.AccountProvider): CardAction => ({
      key: option,
      text: SIGN_IN_ACTIONS[option],
      short: NEW_ACCOUNT_NAMES[option],
      run: () => {
        start(option);
      },
    });
    const fallback =
      answer === null ? "" : ` ${accountName(answer)} answers for now.`;
    const reauth = again.at(0);
    let prompt: string;
    let main: CardAction[];
    let others = use;
    let add: CardAction[];
    if (reauth !== undefined) {
      prompt =
        answer === null
          ? `${reauth.label} is signed out, so ${bot.name} can't answer.`
          : `${reauth.label} is signed out.${fallback}`;
      main = [
        {
          key: `again-${String(reauth.id)}`,
          text: `Sign in ${reauth.label} again`,
          run: () => {
            start(reauth.provider, reauth.id);
          },
        },
      ];
      add = providers.map(signIn);
    } else if (answer === null && use.length > 0) {
      prompt = `Choose an account to answer as ${bot.name}.`;
      main = use;
      others = [];
      add = providers.map(signIn);
    } else if (provider === null) {
      prompt = `Sign in so ${bot.name} can answer.`;
      main = providers.map(signIn);
      add = [];
    } else {
      // Only the bot's own provider fixes it; the other is an extra account.
      prompt = `Sign in so ${bot.name} can answer with ${PROVIDER_NAMES[provider]}.${fallback}`;
      main = [signIn(provider)];
      add = providers.filter((option) => option !== provider).map(signIn);
    }
    card = (
      <ConnectCard
        id={cardId}
        bot={bot.name}
        empty={empty}
        prompt={prompt}
        main={main}
        others={others}
        add={add}
        more={
          again.length > CARD_AGAIN || ready.length > CARD_SHORTCUTS
            ? () => {
                setProblem(null);
                setPicking(true);
              }
            : null
        }
        disabled={disabled}
        problem={picking ? null : problem}
      />
    );
  }

  let model: ReactNode = null;
  let override: ModelOverride | undefined;
  if (models !== undefined && base !== null) {
    // Only what the picker shows is sent: checked against the models of
    // the account it answers with, never another account's.
    const sent =
      pick === undefined ? null : chatChoice(pick, base.step, catalog);
    override = sent === null ? undefined : chatOverride(sent);
    model = (
      <ChatModelPicker
        engineKey={engineKey}
        accounts={state.accounts}
        step={base.step}
        account={base.account}
        models={catalog}
        pick={pick}
        onChange={(next) => {
          models.set(bot, next);
        }}
        onStart={start}
        disabled={disabled}
      />
    );
  }

  return { dialogs, card, model, override };
}
