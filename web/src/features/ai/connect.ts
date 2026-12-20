/**
 * Who answers a bot and how a quick switch in the chat changes its choice.
 * Mirrors the engine's order rules (docs/ai-engines.md, "Order"): an empty
 * order means every account of the bot's provider, oldest first, and the
 * first signed-in account in the order answers.
 */
import type { Account, AccountProvider, AiState, BotAi } from "./api";
import { PROVIDER_NAMES, SIGN_IN_NAMES } from "./names";

/** The accounts the engine tries for `choice`, in order. */
function order(state: AiState, choice: BotAi): Account[] {
  if (choice.provider === "echo") {
    return [];
  }
  if (choice.accounts.length === 0) {
    return state.accounts
      .filter((account) => account.provider === choice.provider)
      .sort((a, b) => a.id - b.id);
  }
  const known = new Map(state.accounts.map((account) => [account.id, account]));
  return choice.accounts.flatMap((id) => known.get(id) ?? []);
}

/** The signed-in account that answers first, or null (echo or none). */
export function answering(state: AiState, choice: BotAi): Account | null {
  return (
    order(state, choice).find((account) => account.status === "signed_in") ??
    null
  );
}

/**
 * The signed-in account of the bot's own provider that answers first, or
 * null: echo, or only fallbacks of the other provider are signed in.
 */
export function primary(state: AiState, choice: BotAi): Account | null {
  return (
    order(state, choice).find(
      (account) =>
        account.provider === choice.provider && account.status === "signed_in",
    ) ?? null
  );
}

/** Short text for what answers, such as "Claude Code · Claude 1". */
export function answerText(choice: BotAi, answer: Account | null): string {
  if (answer !== null) {
    return `${PROVIDER_NAMES[answer.provider]} · ${answer.label}`;
  }
  return choice.provider === "echo"
    ? PROVIDER_NAMES.echo
    : `${PROVIDER_NAMES[choice.provider]} · not signed in`;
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
 * The choice that makes `target` answer the bot, or null when it already
 * does. Within the same provider the model stays and the pick moves to the
 * front of the order, so the other accounts stay its fallbacks; another
 * provider starts with its default model and only the picked account.
 */
export function switchTo(
  state: AiState,
  choice: BotAi,
  target: Account | "echo",
): BotAi | null {
  if (target === "echo") {
    return choice.provider === "echo"
      ? null
      : { botId: choice.botId, provider: "echo", model: "", accounts: [] };
  }
  if (answering(state, choice)?.id === target.id) {
    return null;
  }
  if (choice.provider !== target.provider) {
    return {
      botId: choice.botId,
      provider: target.provider,
      model: "",
      accounts: [target.id],
    };
  }
  const rest = order(state, choice)
    .map((account) => account.id)
    .filter((id) => id !== target.id);
  return {
    botId: choice.botId,
    provider: choice.provider,
    model: choice.model,
    accounts: [target.id, ...rest],
  };
}
