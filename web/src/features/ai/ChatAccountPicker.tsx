import {
  CheckIcon,
  ChevronDownIcon,
  ChevronLeftIcon,
  ChevronRightIcon,
  LogIn,
  PlusIcon,
} from "lucide-react";
import {
  type FocusEvent,
  type KeyboardEvent,
  type ReactNode,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from "react";

import { t } from "../../i18n";
import {
  Button,
  type ButtonProps,
  cn,
  useShortcuts,
  useWorkspaceShortcut,
} from "../../ui";
import type { Account, AccountProvider } from "./api";
import { focusPickerButton } from "./floatingList";
import { autoLabel, type ModelOption, modelLabel, useModels } from "./models";
import { PROVIDER_NAMES } from "./names";

/** Keys that move the focus through the open list. */
const MOVES = ["ArrowDown", "ArrowUp", "Home", "End"];

/** What a new account's sign-in calls its provider. */
const ADD_NAMES: Readonly<Record<AccountProvider, string>> = {
  claude: "Claude",
  codex: "ChatGPT (Codex)",
};

/** The list's step: every account, or the models of one being looked at. */
type View =
  | {
      readonly step: "accounts";
      /** Back from a step of models, so the step fades in on its own. */
      readonly returned: boolean;
    }
  | { readonly step: "models"; readonly accountId: number };

/** Where the focus goes once the step it moves to is shown. */
type Target =
  { readonly to: "model" } | { readonly to: "account"; readonly id: number };

/**
 * One choice of the list: a full-width line whose text wraps instead of
 * hiding, with a check that shows while it is the current one.
 */
function Choice({
  pressed,
  children,
  ...props
}: Omit<ButtonProps, "variant" | "size" | "className" | "children"> & {
  /** Whether it is the current choice; a plain action when absent. */
  readonly pressed?: boolean;
  readonly children: ReactNode;
}) {
  return (
    <Button
      variant="ghost"
      size="sm"
      aria-pressed={pressed}
      className={cn(`
        w-full justify-start gap-2 rounded-lg px-2 py-1 text-left text-lg
        font-normal wrap-anywhere whitespace-normal text-foreground
        aria-pressed:bg-transparent aria-pressed:text-foreground
        aria-pressed:hover:bg-muted aria-pressed:hover:text-foreground
        aria-pressed:active:bg-secondary
        lg:text-sm
      `)}
      {...props}
    >
      {pressed === undefined ? null : (
        <CheckIcon
          aria-hidden="true"
          className={cn("size-4 shrink-0", !pressed && "invisible")}
        />
      )}
      {children}
    </Button>
  );
}

/** A quiet note that names part of a choice without being its name. */
function Hint({
  id,
  children,
}: {
  readonly id?: string;
  readonly children: string;
}) {
  return (
    <span
      id={id}
      aria-hidden="true"
      className="
        min-w-0 text-base wrap-anywhere text-muted-foreground
        lg:text-xs
      "
    >
      {children}
    </span>
  );
}

/**
 * The list's first step: Default (naming the saved account and model),
 * every signed-in account (opening its models), a sign-in again for each
 * one that is not, and Add account, which shows a new sign-in per provider.
 */
function AccountsStep({
  accounts,
  account,
  active,
  model,
  returned,
  savedName,
  providers,
  onDefault,
  onOpen,
  onStart,
}: {
  readonly accounts: readonly Account[];
  readonly account: Account;
  readonly active: boolean;
  /** Current model label, including a pinned custom ID. */
  readonly model: string;
  /** Whether it takes the place of the models, in a list already open. */
  readonly returned: boolean;
  /** The saved account and model: "Work · Opus". */
  readonly savedName: string;
  /** New sign-ins' providers, in order. */
  readonly providers: readonly AccountProvider[];
  readonly onDefault: () => void;
  readonly onOpen: (account: Account) => void;
  readonly onStart: (provider: AccountProvider, accountId?: number) => void;
}) {
  const addId = useId();
  const defaultHintId = useId();
  const [adding, setAdding] = useState(false);
  return (
    <div className={cn("flex flex-col gap-0.5", returned && "animate-fade-in")}>
      <div
        aria-hidden="true"
        className="
          px-2 pt-1 pb-0.5 text-base font-medium text-muted-foreground
          lg:text-xs
        "
      >
        {t("ai.account")}
      </div>
      <Choice
        pressed={!active}
        aria-describedby={defaultHintId}
        onClick={onDefault}
      >
        <span className="flex min-w-0 flex-col">
          <span>{t("ai.default")}</span>
          <Hint id={defaultHintId}>{savedName}</Hint>
        </span>
      </Choice>
      {accounts
        .filter((entry) => entry.status === "signed_in")
        .map((entry) => (
          <Choice
            key={entry.id}
            data-account={entry.id}
            aria-label={`${entry.label} · ${PROVIDER_NAMES[entry.provider]}`}
            pressed={active && entry.id === account.id}
            onClick={() => {
              onOpen(entry);
            }}
          >
            <span className="min-w-0 grow wrap-anywhere">
              {entry.label}
              <span
                className="
                  text-muted-foreground
                  max-lg:text-base
                "
              >
                {` · ${PROVIDER_NAMES[entry.provider]}`}
              </span>
              {active && entry.id === account.id ? (
                <span
                  className="
                    block text-base text-muted-foreground
                    lg:hidden
                  "
                >
                  {model}
                </span>
              ) : null}
            </span>
            <ChevronRightIcon
              aria-hidden="true"
              className="size-4 shrink-0 text-muted-foreground"
            />
          </Choice>
        ))}
      {accounts
        .filter((entry) => entry.status !== "signed_in")
        .map((entry) => (
          <Choice
            key={entry.id}
            onClick={() => {
              onStart(entry.provider, entry.id);
            }}
          >
            <LogIn
              aria-hidden="true"
              className="size-4 shrink-0 text-muted-foreground"
            />
            <span className="flex min-w-0 flex-col">
              <span>{t("ai.chat.signInAgain", { account: entry.label })}</span>
              {active && entry.id === account.id ? (
                <>
                  <Hint>{t("ai.chat.signedOut")}</Hint>
                  <span
                    aria-hidden="true"
                    className="
                      text-base text-muted-foreground
                      lg:hidden
                    "
                  >
                    {model}
                  </span>
                </>
              ) : null}
            </span>
          </Choice>
        ))}
      <Choice
        aria-expanded={adding}
        aria-controls={adding ? addId : undefined}
        onClick={() => {
          setAdding(!adding);
        }}
      >
        <PlusIcon
          aria-hidden="true"
          className="size-4 shrink-0 text-muted-foreground"
        />
        <span className="min-w-0 grow">{t("ai.chat.addAccount")}</span>
        <ChevronDownIcon
          aria-hidden="true"
          className={cn(
            `
              size-4 shrink-0 text-muted-foreground transition-transform
              duration-150 ease-standard
            `,
            adding && "rotate-180",
          )}
        />
      </Choice>
      {adding ? (
        <div id={addId} className="flex animate-fade-in flex-col gap-0.5 pl-6">
          {providers.map((provider) => (
            <Choice
              key={provider}
              onClick={() => {
                onStart(provider);
              }}
            >
              <span className="min-w-0 wrap-break-word">
                {t("ai.chat.addProvider", { provider: ADD_NAMES[provider] })}
              </span>
            </Choice>
          ))}
        </div>
      ) : null}
    </div>
  );
}

/**
 * The list's second step, for `account`: Back to accounts, Auto, the
 * models `catalog` lists (null while loading, empty when unavailable), and
 * `current` and `saved` when they are named models it does not list. Each
 * is checked while it is `current`; `saved` is marked as saved.
 */
function ModelsStep({
  account,
  catalog,
  current,
  saved,
  onBack,
  onPick,
}: {
  readonly account: Account;
  readonly catalog: readonly ModelOption[] | null;
  /** The chat's model when it answers with `account`. */
  readonly current: string | undefined;
  /** The saved model when the saved order answers with `account`. */
  readonly saved: string | undefined;
  readonly onBack: () => void;
  readonly onPick: (model: string) => void;
}) {
  const choices = [
    { id: "", label: autoLabel() },
    ...(catalog ?? []).map((option) => ({
      id: option.id,
      label: option.label,
    })),
  ];
  for (const id of [current, saved]) {
    if (id !== undefined && !choices.some((choice) => choice.id === id)) {
      choices.push({ id, label: id });
    }
  }
  let status: string | null = null;
  if (catalog === null) status = t("ai.models.loading");
  else if (catalog.length === 0) status = t("ai.chat.noModels");
  return (
    <div className="flex animate-fade-in flex-col gap-0.5">
      <div className="flex min-w-0 items-center gap-1">
        <Button
          variant="ghost"
          size="sm"
          aria-label={t("ai.chat.backToAccounts")}
          className="
            shrink-0 rounded-lg px-2 text-base
            lg:text-sm
          "
          onClick={onBack}
        >
          <ChevronLeftIcon aria-hidden="true" className="size-4 shrink-0" />
          {t("ai.chat.back")}
        </Button>
        <span
          aria-hidden="true"
          className="
            min-w-0 pr-2 text-base font-medium wrap-anywhere
            text-muted-foreground
            lg:text-xs
          "
        >
          {`${account.label} · ${PROVIDER_NAMES[account.provider]}`}
        </span>
      </div>
      {choices.map((choice) => (
        <Choice
          key={choice.id === "" ? "auto" : `model-${choice.id}`}
          data-model={choice.id}
          pressed={current === choice.id}
          onClick={() => {
            onPick(choice.id);
          }}
        >
          <span
            className="
              flex min-w-0 grow flex-col
              lg:flex-row lg:items-center lg:gap-2
            "
          >
            <span className="min-w-0 grow wrap-anywhere">{choice.label}</span>
            {saved === choice.id ? <Hint>{t("ai.chat.saved")}</Hint> : null}
          </span>
        </Choice>
      ))}
      {status === null ? null : (
        <p
          role="status"
          className="
            px-2 py-1 text-base text-muted-foreground
            lg:text-sm
          "
        >
          {status}
        </p>
      )}
    </div>
  );
}

/**
 * The model one chat answers with: a quiet button in the pill of the chat
 * header, or under the message field on mobile, filled while the chat has
 * its own. Its name and tooltip say the account too, and opening it shows
 * both together. The list hangs from the pill, or floats above the button
 * on mobile (`composer-menu`).
 *
 * The list starts with the accounts: Default (the bot's saved account and
 * model from Settings, clearing the chat's whole pick), every signed-in
 * account, a sign-in again for each one that is not, and Add account,
 * which shows a new sign-in per provider. An account opens its models in
 * the same list: Back to accounts, Auto, the models its CLI reports (its
 * own catalog loads only while looked at), and the saved or current model
 * when the CLI does not list it. Only a model, or Default, changes the
 * chat, and nothing here is ever saved.
 *
 * Picking, or Escape from either step, closes the list and returns the
 * focus to the button. A step that opens moves the focus into it; the
 * arrow keys, Home, and End walk the list; a press outside or the focus
 * leaving closes it without moving the focus. An account that signs out or
 * goes away while its models show takes the list back to the accounts.
 */
export function ChatAccountPicker({
  engineKey,
  accounts,
  account,
  model,
  models,
  savedAccount,
  savedModel,
  active,
  onPick,
  onReset,
  onStart,
  disabled,
  visible,
}: {
  readonly engineKey: string;
  /** Every account, oldest first. */
  readonly accounts: readonly Account[];
  /** The signed-in account the chat answers with now. */
  readonly account: Account;
  /** The model the chat answers with now; empty for Auto. */
  readonly model: string;
  /** `account`'s models: null while loading, empty when unavailable. */
  readonly models: readonly ModelOption[] | null;
  /** The account and model the bot's saved order answers with. */
  readonly savedAccount: Account;
  readonly savedModel: string;
  /** Whether the chat picked its own account and model. */
  readonly active: boolean;
  readonly onPick: (account: Account, model: string) => void;
  readonly onReset: () => void;
  readonly onStart: (provider: AccountProvider, accountId?: number) => void;
  readonly disabled: boolean;
  /** Whether the shortcut to choose a model may open the list. */
  readonly visible: boolean;
}) {
  const listId = useId();
  const root = useRef<HTMLSpanElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const [view, setView] = useState<View | null>(null);
  /** The list closed on the user's request: the focus returns to the button. */
  const refocus = useRef(false);
  /** A step the user moved to: the focus follows once it shows. */
  const target = useRef<Target | null>(null);

  // The account whose models show, while it is still signed in.
  const looking =
    view?.step === "models"
      ? accounts.find(
          (entry) =>
            entry.id === view.accountId && entry.status === "signed_in",
        )
      : undefined;
  if (view?.step === "models" && looking === undefined) {
    // Gone or signed out: back to the accounts, for good.
    setView({ step: "accounts", returned: true });
  }
  const other = looking !== undefined && looking.id !== account.id;
  // Only another account's catalog loads here; the chat's own stays as is.
  const preview = useModels(
    engineKey,
    accounts,
    other ? looking.provider : null,
    other ? looking.id : null,
  );
  const catalog = other ? preview : models;

  const shown = view !== null && !disabled;
  const step = shown ? (looking === undefined ? "accounts" : "models") : null;
  // Default names the saved model as its account's CLI does: that catalog
  // loads only while the accounts show and the chat answers elsewhere.
  const savedElsewhere = step === "accounts" && savedAccount.id !== account.id;
  const savedCatalog = useModels(
    engineKey,
    accounts,
    savedElsewhere ? savedAccount.provider : null,
    savedElsewhere ? savedAccount.id : null,
  );

  useLayoutEffect(() => {
    if (!shown && refocus.current) {
      refocus.current = false;
      trigger.current?.focus();
    }
  }, [shown]);

  // Once a step shows: the focus moves to where the user went, or into the
  // list when the choice that held it went away; else the current choice
  // scrolls into view.
  useLayoutEffect(() => {
    const element = list.current;
    if (step === null || element === null) {
      return;
    }
    const wanted = target.current;
    target.current = null;
    const pressed = element.querySelector<HTMLElement>('[aria-pressed="true"]');
    let focus: HTMLElement | null = null;
    if (wanted?.to === "account") {
      focus = element.querySelector<HTMLElement>(
        `[data-account="${String(wanted.id)}"]`,
      );
    } else if (wanted?.to === "model") {
      focus = pressed ?? element.querySelector<HTMLElement>("[data-model]");
    }
    if (focus !== null) {
      focus.focus();
      return;
    }
    const current = document.activeElement;
    if (current === null || current === document.body) {
      element.focus();
    }
    if (pressed !== null) {
      element.scrollTop =
        pressed.offsetTop - (element.clientHeight - pressed.offsetHeight) / 2;
    }
  }, [step]);

  useEffect(() => {
    if (!shown) {
      return;
    }
    const outside = (event: PointerEvent) => {
      if (!(
        event.target instanceof Node && root.current?.contains(event.target)
      )) {
        setView(null);
      }
    };
    document.addEventListener("pointerdown", outside, true);
    return () => {
      document.removeEventListener("pointerdown", outside, true);
    };
  }, [shown]);

  const close = () => {
    refocus.current = true;
    setView(null);
  };
  const toggle = () => {
    if (shown) {
      close();
    } else {
      setView({ step: "accounts", returned: false });
    }
  };
  const shortcuts = useShortcuts();
  useWorkspaceShortcut(
    "chooseModel",
    visible && !disabled
      ? () => {
          // As a press on the button: the list closes once the focus leaves.
          trigger.current?.focus({ preventScroll: true });
          toggle();
        }
      : null,
  );

  const onKeyDown = (event: KeyboardEvent) => {
    if (!shown) {
      return;
    }
    if (event.key === "Escape") {
      event.preventDefault();
      close();
      return;
    }
    if (!MOVES.includes(event.key)) {
      return;
    }
    const items = Array.from(
      list.current?.querySelectorAll<HTMLElement>("button") ?? [],
    );
    const index = items.findIndex((item) => item === document.activeElement);
    const last = items.length - 1;
    const moves: Record<string, number> = {
      ArrowDown: index === last ? 0 : index + 1,
      ArrowUp: index <= 0 ? last : index - 1,
      Home: 0,
      End: last,
    };
    event.preventDefault();
    items[moves[event.key] ?? 0]?.focus();
  };

  // The focus leaving the button and its list closes the list where it is.
  const onBlur = (event: FocusEvent) => {
    if (shown && !event.currentTarget.contains(event.relatedTarget)) {
      setView(null);
    }
  };

  const modelText = modelLabel(models, model);
  const name = `${account.label} · ${modelText}`;
  // A chat's own account that signed out keeps its pick, never answering
  // elsewhere: the button and the list say so until it signs in again or
  // the chat goes back to Default.
  const signedOut = account.status !== "signed_in";
  const provider = PROVIDER_NAMES[account.provider];
  const who = signedOut
    ? t("ai.chat.whoSignedOut", { account: account.label, provider })
    : `${account.label} (${provider})`;
  const tip = `${who} · ${modelText}${active ? ` — ${t("ai.chat.only")}` : ""}`;
  const savedText = modelLabel(
    savedElsewhere ? savedCatalog : models,
    savedModel,
  );
  // The bot's provider first: another account most often means one more of it.
  const providers: AccountProvider[] =
    savedAccount.provider === "codex"
      ? ["codex", "claude"]
      : ["claude", "codex"];

  return (
    <span
      ref={root}
      className="
        flex max-w-full min-w-0 composer-account-anchor
        max-lg:self-stretch
      "
      onKeyDown={onKeyDown}
      onBlur={onBlur}
      onMouseDown={focusPickerButton}
    >
      <Button
        ref={trigger}
        variant="ghost"
        size="sm"
        disabled={disabled}
        aria-label={t("ai.chat.picker", { choice: name })}
        title={tip}
        aria-expanded={shown}
        aria-controls={shown ? listId : undefined}
        aria-keyshortcuts={shortcuts.aria("chooseModel")}
        onClick={toggle}
        className={cn(
          `
            max-w-full min-w-0 shrink rounded-xl px-1 text-base
            lg:rounded-full lg:pr-2 lg:pl-3 lg:text-xs lg:text-foreground
            lg:hover:bg-secondary
          `,
          active &&
            `
              bg-surface text-foreground
              lg:bg-secondary
            `,
        )}
      >
        <span
          className={cn(
            `
              min-w-0
              max-lg:composer-label
              lg:header-label lg:truncate
            `,
            signedOut && "text-destructive line-through",
          )}
        >
          {modelText}
        </span>
        <ChevronDownIcon
          aria-hidden="true"
          className={cn(
            `
              size-4 shrink-0 text-muted-foreground transition-transform
              duration-150 ease-standard
              composer-tight:hidden
            `,
            shown && "rotate-180",
          )}
        />
      </Button>
      {shown ? (
        <div
          ref={list}
          id={listId}
          role="group"
          aria-label={
            looking === undefined
              ? t("ai.chat.accounts")
              : t("ai.chat.models", { account: looking.label })
          }
          // Focusable, so a press on its padding keeps the focus inside.
          tabIndex={-1}
          className="
            composer-menu composer-account-popover z-overlay flex origin-bottom
            animate-pop-in flex-col overflow-y-auto overscroll-contain
            rounded-xl bg-surface-raised p-1 text-foreground shadow-md
            focus-visible:outline-none
            lg:origin-top-right
          "
        >
          {looking === undefined ? (
            <AccountsStep
              accounts={accounts}
              account={account}
              active={active}
              model={modelText}
              returned={view.step === "accounts" && view.returned}
              savedName={`${savedAccount.label} · ${savedText}`}
              providers={providers}
              onDefault={() => {
                close();
                onReset();
              }}
              onOpen={(entry) => {
                target.current = { to: "model" };
                setView({ step: "models", accountId: entry.id });
              }}
              onStart={(provider, accountId) => {
                close();
                onStart(provider, accountId);
              }}
            />
          ) : (
            <ModelsStep
              account={looking}
              catalog={catalog}
              current={looking.id === account.id ? model : undefined}
              saved={looking.id === savedAccount.id ? savedModel : undefined}
              onBack={() => {
                target.current = { to: "account", id: looking.id };
                setView({ step: "accounts", returned: true });
              }}
              onPick={(next) => {
                close();
                onPick(looking, next);
              }}
            />
          )}
        </div>
      ) : null}
    </span>
  );
}
