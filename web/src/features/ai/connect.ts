/**
 * Who answers a bot and how choosing an account on the chat's Connect AI
 * card changes its saved choice. Mirrors the engine's order rules
 * (docs/ai-engines.md, "Order"): the steps run in order, a step without an
 * account means every account of its provider, oldest first, and the first
 * signed-in account answers. The unbound Auto step (no provider, no
 * account) names no account at all: the bot is not connected until an
 * account is chosen for it.
 */
import type {
  Account,
  AccountProvider,
  AiState,
  AiStep,
  BotAi,
  Provider,
} from "./api";
import { SIGN_IN_NAMES } from "./names";

/** One account the engine tries for a bot, with the model it asks for. */
interface Try {
  readonly account: Account;
  readonly model: string;
}

/** The bot's own provider: its first step's, or null when not connected. */
export function botProvider(choice: BotAi): Provider | null {
  return choice.steps[0]?.provider ?? null;
}

/** The accounts of `provider`, oldest first: what a step without one tries. */
function every(state: AiState, provider: Provider): Account[] {
  return state.accounts
    .filter((account) => account.provider === provider)
    .sort((a, b) => a.id - b.id);
}

/** The accounts a step names: its own, or every one of its provider. */
function stepAccounts(state: AiState, step: AiStep): Account[] {
  if (step.accountId !== null) {
    const account = state.accounts.find((entry) => entry.id === step.accountId);
    return account === undefined ? [] : [account];
  }
  return step.provider === null ? [] : every(state, step.provider);
}

/** What the engine tries for `choice`, in order; unknown accounts drop out. */
function order(state: AiState, choice: BotAi): Try[] {
  return choice.steps.flatMap((step) =>
    stepAccounts(state, step).map((account) => ({
      account,
      model: step.model,
    })),
  );
}

/**
 * The account whose models the chat offers for `step`, the bot's first:
 * its own account, or the first signed-in one of its provider, oldest
 * first, for a step without one. Null when it names no account that could
 * answer (the unbound Auto step, or no signed-in account yet).
 */
export function modelAccount(state: AiState, step: AiStep): number | null {
  if (step.accountId !== null) {
    return step.accountId;
  }
  return (
    stepAccounts(state, step).find((account) => account.status === "signed_in")
      ?.id ?? null
  );
}

/** The accounts the engine tries for `choice`, each once, in order. */
export function orderAccounts(state: AiState, choice: BotAi): Account[] {
  return [...new Set(order(state, choice).map((entry) => entry.account))];
}

/** The signed-in account that answers first, or null (none connected). */
export function answering(state: AiState, choice: BotAi): Account | null {
  return (
    order(state, choice).find((entry) => entry.account.status === "signed_in")
      ?.account ?? null
  );
}

/**
 * The signed-in account of the bot's own provider that answers first, or
 * null: no provider, or only fallbacks of the other provider are signed in.
 */
export function primary(state: AiState, choice: BotAi): Account | null {
  const provider = botProvider(choice);
  return (
    order(state, choice).find(
      (entry) =>
        entry.account.provider === provider &&
        entry.account.status === "signed_in",
    )?.account ?? null
  );
}

/** The first free automatic name, such as "Claude 1" or "ChatGPT 2". */
export function nextLabel(
  provider: AccountProvider,
  accounts: readonly Account[],
): string {
  const taken = new Set(accounts.map((account) => account.label.toLowerCase()));
  const prefix = SIGN_IN_NAMES[provider];
  let number = 1;
  while (taken.has(`${prefix} ${String(number)}`.toLowerCase())) {
    number += 1;
  }
  return `${prefix} ${String(number)}`;
}

/**
 * The bot's steps with each named account: a step without one becomes a
 * step per account of its provider, oldest first, with the same model,
 * effort, and Fast mode. The unbound Auto step names none, so it leaves
 * nothing.
 */
export function explicit(state: AiState, choice: BotAi): AiStep[] {
  return choice.steps.flatMap((step) =>
    step.accountId === null
      ? stepAccounts(state, step).map((account) => ({
          ...step,
          provider: account.provider,
          accountId: account.id,
        }))
      : [step],
  );
}

/**
 * The choice that makes `target` answer the bot, or null when it already
 * does. Every configured step stays: the target's first step moves to the
 * front, or a new one for it is put first. A new step keeps the bot's own
 * model, effort, and Fast mode when it has the same provider and starts
 * with Auto otherwise, so nothing of one provider reaches the other. A
 * step without an account is spelled out per account first, since it may
 * only stand alone; the unbound Auto step is replaced by the chosen account.
 */
export function switchTo(
  state: AiState,
  choice: BotAi,
  target: Account,
): BotAi | null {
  if (answering(state, choice)?.id === target.id) {
    return null;
  }
  const steps = explicit(state, choice);
  const found = steps.findIndex((step) => step.accountId === target.id);
  const own = choice.steps[0];
  const first =
    steps[found] ??
    (own?.provider === target.provider
      ? { ...own, accountId: target.id }
      : // A bare Auto step: no effort or Fast of another model or provider.
        { provider: target.provider, accountId: target.id, model: "" });
  return {
    botId: choice.botId,
    steps: [first, ...steps.filter((_, index) => index !== found)],
  };
}
