import { Settings } from "lucide-react";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { t } from "../../i18n";
import type { Bot, ModelOverride } from "../connection";
import { navigate } from "../shell/navigation";
import { Button, DialogExit } from "../../ui";
import * as api from "./api";
import {
  ChatModelPicker,
  chatBase,
  chatChoice,
  chatOverride,
  type ChatModels,
} from "./ChatAiModel";
import { nextLabel } from "./connect";
import { LoginDialog } from "./LoginDialog";
import { useModels } from "./models";
import { SelectModelButton, SelectModelDialog } from "./SelectModel";

/** The engine's AI accounts and bot choices as the chat sees them. */
export interface AiView {
  /** Null until the first load succeeded. */
  readonly state: api.AiState | null;
  /** Loads again; resolves once the state is at least that fresh. */
  readonly reload: () => Promise<void>;
  /**
   * Shows the order the engine just confirmed for a bot at once, then loads
   * again in the background.
   */
  readonly applyBot: (bot: api.BotAi) => void;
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

  // A request that ends after the engine changed still holds the callbacks
  // of the one before, which must not touch what is shown now.
  const latestKey = useRef(engineKey);
  useLayoutEffect(() => {
    latestKey.current = engineKey;
  }, [engineKey]);

  const reload = useCallback(() => {
    if (latestKey.current !== engineKey) {
      return Promise.resolve();
    }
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

  const applyBot = useCallback(
    (bot: api.BotAi) => {
      if (latestKey.current !== engineKey) {
        return;
      }
      // Any load under way may have read the order from before this one.
      applied.current = started.current;
      setLoaded((now) =>
        now?.key === engineKey
          ? {
              key: engineKey,
              state: {
                ...now.state,
                bots: now.state.bots.map((entry) =>
                  entry.botId === bot.botId ? bot : entry,
                ),
              },
            }
          : now,
      );
      void reload();
    },
    [engineKey, reload],
  );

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
    applyBot,
  };
}

/** No accounts yet: one shared list, so the models hook sees no change. */
const NO_ACCOUNTS: readonly api.Account[] = [];

/** A sign-in the chat opened: a new account, or one signing in again. */
interface Login {
  provider: api.AccountProvider;
  label: string;
  accountId?: number;
}

/** The bot whose default model the chat is setting. */
interface Setup {
  readonly engineKey: string;
  readonly botId: number;
}

/**
 * What the chat offers while no account is signed in at all: the place in
 * Settings to do it, as tall as the choices that take its place.
 */
function SignInLink() {
  return (
    <div
      className="
        flex h-8 max-w-full min-w-0 items-center
        pointer-coarse:h-12
      "
    >
      <Button
        variant="ghost"
        size="sm"
        className="
          max-w-full min-w-0 shrink rounded-full px-2 text-base
          whitespace-normal
          lg:gap-2 lg:px-3 lg:text-xs lg:whitespace-nowrap lg:text-foreground
          lg:hover:bg-secondary
        "
        onClick={() => {
          navigate("settings", "ai-accounts");
        }}
      >
        <Settings aria-hidden="true" className="size-4 shrink-0" />
        <span
          className="
            min-w-0 wrap-anywhere
            lg:truncate
          "
        >
          {t("ai.chat.signIn")}
        </span>
      </Button>
    </div>
  );
}

/** What the chat shows about its bot's AI, one node per place. */
export interface ChatAiParts {
  /**
   * The sign-in and "Select model" dialogs. They portal out and have no
   * trigger of their own, so the chat mounts them anywhere outside its
   * header and message form.
   */
  readonly dialogs: ReactNode;
  /**
   * Account, model, effort, and Fast, for the pill in the chat header or, on
   * mobile, the row under the message field, once a signed-in account
   * answers the bot, else the way to set that up: "Select model", or
   * without any signed-in account the sign-in in Settings. Null
   * while the bot's AI is not loaded, and in a group whose bot has an
   * account to answer with.
   */
  readonly model: ReactNode;
  /** What this chat's messages ask for instead of the saved order. */
  readonly override: ModelOverride | undefined;
}

/**
 * The AI of one bot's chat: the per-chat account, model, effort, and Fast,
 * with sign-in through the shared login dialog.
 * What is picked or signed in there is never saved as the bot's choice: it
 * applies to this chat only. Only while no signed-in account answers the bot
 * does the same place set its default, for all its chats, and only when the
 * user says so. A group passes no `models`: its bots always answer with
 * their saved order.
 */
export function useChatAi({
  engineKey,
  bot,
  online,
  ai,
  models,
  visible,
}: {
  readonly engineKey: string;
  readonly bot: Bot;
  readonly online: boolean;
  readonly ai: AiView | undefined;
  /** This page's per-chat picks; without them none is offered or sent. */
  readonly models: ChatModels | undefined;
  /** Whether the chat is in sight, for the shortcut to choose a model. */
  readonly visible: boolean;
}): ChatAiParts {
  const [login, setLogin] = useState<Login | null>(null);
  const [setup, setSetup] = useState<Setup | null>(null);
  // Another bot's chat, or another engine, never takes over an open dialog.
  if (
    setup !== null &&
    (setup.engineKey !== engineKey || setup.botId !== bot.id)
  ) {
    setSetup(null);
  }

  const state = ai?.state ?? null;
  const choice = state?.bots.find((entry) => entry.botId === bot.id);
  // The saved account that answers first, with its step: what the chat
  // follows by default. Without one (not connected, or nothing signed in)
  // there is no picker.
  const base =
    state === null || choice === undefined ? null : chatBase(state, choice);
  const pick = base === null ? undefined : models?.get(bot);
  // The models of the account the chat answers with: the picked one, else
  // the default. Never another account's, so nothing unlisted is sent, and
  // none while there is nothing to pick.
  const answering = models === undefined ? undefined : base?.account;
  const catalog = useModels(
    engineKey,
    state?.accounts ?? NO_ACCOUNTS,
    pick?.provider ?? answering?.provider ?? null,
    pick?.accountId ?? answering?.id ?? null,
  );

  // The dialogs have no trigger of their own, so focus goes back to where it
  // was when one opened, if it got lost, or to the message field when that
  // is gone: a saved default takes the place of "Select model".
  const opener = useRef<{
    readonly element: HTMLElement;
    readonly field: HTMLElement | null;
  } | null>(null);
  const overlay = login !== null || setup !== null;
  useLayoutEffect(() => {
    const active = document.activeElement;
    if (overlay) {
      opener.current =
        active instanceof HTMLElement && active !== document.body
          ? {
              element: active,
              field:
                active
                  .closest("section")
                  ?.querySelector<HTMLElement>("[data-chat-composer]") ?? null,
            }
          : null;
      return;
    }
    const back = opener.current;
    opener.current = null;
    const lost = active === null || active === document.body;
    if (lost && back !== null) {
      (back.element.isConnected ? back.element : back.field)?.focus();
    }
  }, [overlay]);

  if (ai === undefined || state === null || choice === undefined) {
    return { dialogs: null, model: null, override: undefined };
  }
  const { reload } = ai;

  const start = (option: api.AccountProvider, accountId?: number) => {
    const again = state.accounts.find((account) => account.id === accountId);
    setLogin(
      again === undefined
        ? { provider: option, label: nextLabel(option, state.accounts) }
        : { provider: option, label: again.label, accountId: again.id },
    );
  };

  const dialogs = (
    <>
      <DialogExit>
        {setup !== null ? (
          <SelectModelDialog
            key={`${setup.engineKey} ${String(setup.botId)}`}
            engineKey={engineKey}
            bot={bot}
            ai={ai}
            onClose={() => {
              // A save that ends late closes only its own dialog.
              setSetup((now) => (now === setup ? null : now));
            }}
          />
        ) : null}
      </DialogExit>
      {setup !== null || login === null ? null : (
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
            void reload();
          }}
          onClose={() => {
            setLogin(null);
            void reload();
          }}
        />
      )}
    </>
  );

  if (base === null) {
    return {
      dialogs,
      model: state.accounts.some(
        (account) => account.status === "signed_in",
      ) ? (
        <SelectModelButton
          visible={visible}
          onOpen={() => {
            setSetup({ engineKey, botId: bot.id });
          }}
        />
      ) : (
        <SignInLink />
      ),
      override: undefined,
    };
  }
  if (models === undefined) {
    return { dialogs, model: null, override: undefined };
  }
  // Only what the picker shows is sent: checked against the models of the
  // account it answers with, never another account's.
  const sent = pick === undefined ? null : chatChoice(pick, base.step, catalog);
  return {
    dialogs,
    model: (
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
        disabled={!online || login !== null}
        visible={visible}
      />
    ),
    override: sent === null ? undefined : chatOverride(sent),
  };
}
