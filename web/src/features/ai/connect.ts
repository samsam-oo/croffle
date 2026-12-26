/**
 * Which accounts a bot's saved steps stand for. Mirrors the engine's order
 * rules (docs/ai-engines.md, "Order"): a step without an account means every
 * account of its provider, oldest first. The unbound Auto step (no provider,
 * no account) names no account at all: the bot is not connected until an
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
